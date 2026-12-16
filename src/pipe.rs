//! One preselected ComputeQueue over existing binary pipes. The caller
//! authenticates the peer, manages process lifetime and sets any deadline.
//! No device selection, kernel code, commands or filenames travel in jobs.
use crate::{ComputeQueue, driver::Backend, identity};
use std::io::{ErrorKind, Read, Write};

type Result<T> = std::result::Result<T, String>;
const MAX_WORDS: usize = 65_537;
const MAX_STEPS: u32 = 64;
const MAX_JOBS: u32 = 64;

// Versioned greeting, followed by a sequence of strictly ordered binary
// request/reply pairs. Integer fields and payload words are little endian.
fn greeting(pci: &str, backend: Backend, words: usize) -> Result<[u8; 24]> {
    if !(1..=MAX_WORDS).contains(&words) {
        return Err(format!("pipe words outside 1..={MAX_WORDS}"));
    }
    let mut hello = [0; 24];
    hello[..4].copy_from_slice(b"GCL1");
    hello[4..16].copy_from_slice(identity::canonical_pci(pci)?.as_bytes());
    hello[16] = match backend {
        Backend::OpenCl => 1,
        Backend::Cuda => 2,
        Backend::Vulkan => 3,
    };
    hello[20..].copy_from_slice(&(words as u32).to_le_bytes());
    Ok(hello)
}

fn header(tag: &[u8; 4], job: u32, words: usize, steps: u32) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..4].copy_from_slice(tag);
    bytes[4..8].copy_from_slice(&job.to_le_bytes());
    bytes[8..12].copy_from_slice(&(words as u32).to_le_bytes());
    bytes[12..].copy_from_slice(&steps.to_le_bytes());
    bytes
}

fn send(output: &mut impl Write, prefix: &[u8], data: &[u32]) -> Result<()> {
    let mut bytes = Vec::with_capacity(prefix.len() + size_of_val(data));
    bytes.extend_from_slice(prefix);
    for word in data {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    output
        .write_all(&bytes)
        .and_then(|()| output.flush())
        .map_err(|e| format!("pipe send: {e}"))
}

fn read(input: &mut impl Read, bytes: &mut [u8]) -> Result<()> {
    input
        .read_exact(bytes)
        .map_err(|e| format!("pipe read of {} bytes: {e}", bytes.len()))
}

fn receive(input: &mut impl Read, data: &mut [u32]) -> Result<()> {
    // Commit to caller storage only after a complete readback.
    let mut bytes = vec![0; size_of_val(data)];
    read(input, &mut bytes)?;
    for (dst, src) in data.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(*src);
    }
    Ok(())
}

/// Lockstep queue. Dropping the owned writer closes the request pipe.
/// A failed transaction permanently closes this session to new requests.
pub struct PipeQueue<R, W> {
    input: R,
    output: W,
    words: usize,
    next: Option<u32>,
}

impl<R: Read, W: Write> PipeQueue<R, W> {
    /// Read the server greeting and compare all fields before sending any data.
    pub fn connect(
        mut input: R,
        output: W,
        pci: &str,
        backend: Backend,
        words: usize,
    ) -> Result<Self> {
        let expected = greeting(pci, backend, words)?;
        let mut hello = [0; 24];
        read(&mut input, &mut hello)?;
        if hello != expected {
            return Err(format!(
                "pipe greeting mismatch: expected GCL1 PCI={pci} backend={} words={words}",
                backend.name()
            ));
        }
        Ok(Self {
            input,
            output,
            words,
            next: Some(1),
        })
    }
}

impl<R: Read, W: Write> ComputeQueue for PipeQueue<R, W> {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        // Consume before the first write. A short reply is ambiguous, so
        // this transaction is never retried even after a transport error.
        let job = self.next.take().ok_or("pipe session failed or exhausted")?;
        if data.len() != self.words || !(1..=MAX_STEPS).contains(&steps) {
            return Err(format!(
                "pipe requires {} words and 1..={MAX_STEPS} steps",
                self.words
            ));
        }
        send(
            &mut self.output,
            &header(b"STEP", job, self.words, steps),
            data,
        )?;
        let mut reply = [0; 16];
        read(&mut self.input, &mut reply)?;
        if reply == header(b"FAIL", job, self.words, steps) {
            return Err(format!("remote queue failed at job {job}"));
        }
        if reply != header(b"DONE", job, self.words, steps) {
            return Err(format!("invalid pipe response for job {job}"));
        }
        receive(&mut self.input, data)?;
        self.next = (job < MAX_JOBS).then_some(job + 1);
        Ok(())
    }
}

/// Serve an already opened queue. Pass its verified PCI and backend. EOF is
/// clean only at a job boundary. Return diagnostic errors to the caller,
/// which can log them on stderr without contaminating the binary pipe.
pub fn serve(
    mut input: impl Read,
    mut output: impl Write,
    pci: &str,
    backend: Backend,
    words: usize,
    queue: &mut dyn ComputeQueue,
) -> Result<()> {
    send(&mut output, &greeting(pci, backend, words)?, &[])?;
    let mut data = vec![0u32; words];
    for job in 1..=MAX_JOBS + 1 {
        let mut request = [0; 16];
        loop {
            match input.read(&mut request[..1]) {
                Ok(0) => return Ok(()),
                Ok(_) => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("pipe job {job}: {e}")),
            }
        }
        if job > MAX_JOBS {
            return Err("pipe request limit exceeded".into());
        }
        read(&mut input, &mut request[1..])?;
        let steps = u32::from_le_bytes(request[12..].try_into().unwrap());
        if !(1..=MAX_STEPS).contains(&steps) || request != header(b"STEP", job, words, steps) {
            return Err(format!("invalid pipe request for job {job}"));
        }
        receive(&mut input, &mut data)?;
        if let Err(e) = queue.execute(&mut data, steps) {
            let _ = send(&mut output, &header(b"FAIL", job, words, steps), &[]);
            return Err(format!("pipe queue job {job}: {e}"));
        }
        send(&mut output, &header(b"DONE", job, words, steps), &data)?;
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Backend::{Cuda, OpenCl};

    const PCI: &str = "0000:2a:00.0";
    const DATA: [u32; 2] = [0x1234_abcd, u32::MAX];
    #[derive(Default)]
    struct Mock {
        jobs: u32,
        fail: bool,
    }
    impl ComputeQueue for Mock {
        fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
            self.jobs += 1;
            if self.fail {
                return Err("test error".into());
            }
            crate::reference(data, steps);
            Ok(())
        }
    }

    fn request(job: u32, steps: u32) -> Vec<u8> {
        let mut out = Vec::new();
        send(&mut out, &header(b"STEP", job, 2, steps), &DATA).unwrap();
        out
    }

    #[test]
    fn transcript_roundtrip_and_request_cap() {
        let frames: Vec<_> = (1..=MAX_JOBS).flat_map(|n| request(n, n)).collect();
        let mut response = Vec::new();
        let mut mock = Mock::default();
        serve(frames.as_slice(), &mut response, PCI, Cuda, 2, &mut mock).unwrap();
        assert_eq!(mock.jobs, MAX_JOBS);
        let mut sent = Vec::new();
        let mut q = PipeQueue::connect(response.as_slice(), &mut sent, PCI, Cuda, 2).unwrap();
        for n in 1..=MAX_JOBS {
            let mut actual = DATA;
            let mut expected = DATA;
            q.execute(&mut actual, n).unwrap();
            crate::reference(&mut expected, n);
            assert_eq!(actual, expected);
        }
        assert!(q.execute(&mut [0; 2], 1).is_err());
        assert_eq!(sent, frames);
        let mut too_many = frames;
        too_many.push(1);
        let mut mock = Mock::default();
        assert!(serve(too_many.as_slice(), Vec::new(), PCI, Cuda, 2, &mut mock).is_err());
        assert_eq!(mock.jobs, MAX_JOBS);
    }

    #[test]
    fn wrong_or_truncated_greeting() {
        let h = greeting(PCI, OpenCl, 2).unwrap();
        for (pci, backend, words) in [
            (PCI, Cuda, 2),
            (PCI, OpenCl, 3),
            ("0000:2b:00.0", OpenCl, 2),
        ] {
            assert!(PipeQueue::connect(&h[..], Vec::new(), pci, backend, words).is_err());
        }
        assert!(PipeQueue::connect(&h[..23], Vec::new(), PCI, OpenCl, 2).is_err());
        assert!(greeting(PCI, Cuda, 0).is_err());
        assert!(greeting(PCI, Cuda, MAX_WORDS + 1).is_err());
        assert!(greeting(PCI, Cuda, MAX_WORDS).is_ok());
    }

    #[test]
    fn invalid_requests_never_reach_queue() {
        let mut invalid = vec![request(2, 1), request(1, 0), request(1, MAX_STEPS + 1)];
        let frame = request(1, 1);
        invalid.extend((1..frame.len()).map(|len| frame[..len].to_vec()));
        for bytes in invalid {
            let mut mock = Mock::default();
            assert!(serve(bytes.as_slice(), Vec::new(), PCI, Cuda, 2, &mut mock).is_err());
            assert_eq!(mock.jobs, 0);
        }
        let mut mock = Mock::default();
        assert!(
            serve(
                frame.repeat(2).as_slice(),
                Vec::new(),
                PCI,
                Cuda,
                2,
                &mut mock
            )
            .is_err()
        );
        assert_eq!(mock.jobs, 1);
    }

    #[test]
    fn failed_job_or_short_reply_never_replayed() {
        for fail in [false, true] {
            let frame = request(1, 2);
            let mut mock = Mock { jobs: 0, fail };
            let mut response = Vec::new();
            let result = serve(frame.as_slice(), &mut response, PCI, Cuda, 2, &mut mock);
            if fail {
                assert!(result.unwrap_err().contains("test error"));
            } else {
                result.unwrap();
                response.pop();
            }
            let mut sent = Vec::new();
            let mut q = PipeQueue::connect(response.as_slice(), &mut sent, PCI, Cuda, 2).unwrap();
            let mut data = DATA;
            assert!(q.execute(&mut data, 2).is_err());
            assert!(q.execute(&mut data, 2).is_err());
            assert_eq!(data, DATA);
            assert_eq!(sent, frame);
        }
    }
}
