//! One owner thread per Vulkan pipeline. The coordinator decides when to
//! consume tickets, so it can withhold a response without sleeping or timing
//! a race between fast and slow GPUs.
use super::{PACK, Result, base, mining};
use gpu_compute_lab::{
    driver::Adapter,
    scheduler::ranges::Claim,
    vulkan::{Pipeline, Queue, Ticket},
};
use std::{sync::mpsc, thread, time::Duration};

pub(super) struct Answer {
    pub claim: Claim,
    pub bits: Vec<u32>,
}

enum Command {
    Install([u8; 76], bool),
    Submit([u8; 76], Vec<Claim>),
    Read { lose_last: bool },
}

fn open(adapter: Option<&Adapter>) -> Result<Pipeline> {
    let words = mining::COUNT / PACK;
    let mut q = match adapter {
        Some(a) => mining::queue(a, words)?,
        // SAFETY: pow.spv guards i<n and accesses only src[i], dst[i]
        // and the read-only table. One step, one mask per invocation.
        None => unsafe { Queue::software_with_spirv(words, include_bytes!("../shaders/pow.spv"))? },
    };
    q.set_group(128)?;
    q.into_pipeline(2, 1)
}

fn submit(p: &mut Pipeline, worker: usize, claims: Vec<Claim>) -> Result<Vec<(Claim, Ticket)>> {
    if p.outstanding() != 0 || !(1..=p.depth()).contains(&claims.len()) {
        return Err("expected a free recovery pipeline".into());
    }
    let before = p.submissions();
    let mut pending = Vec::new();
    for claim in claims {
        if claim.worker() != worker {
            return Err("foreign recovery assignment".into());
        }
        let input = mining::bases(base(claim.index()), PACK, mining::COUNT);
        let t = p.submit(&[input], 1)?.ok_or("unexpected backpressure")?;
        pending.push((claim, t));
    }
    if p.outstanding() != pending.len() || p.submissions() - before != pending.len() as u64 {
        return Err("missing physical submission".into());
    }
    Ok(pending)
}

fn read(
    p: &mut Pipeline,
    mut pending: Vec<(Claim, Ticket)>,
    lose_last: bool,
) -> Result<Vec<Answer>> {
    if pending.is_empty() || (lose_last && pending.len() != 2) || p.outstanding() != pending.len() {
        return Err("unexpected recovery ticket count".into());
    }
    let lost = if lose_last { pending.pop() } else { None };
    let mut answers = Vec::new();
    let mut raw = vec![0; mining::COUNT / PACK];
    for (claim, ticket) in pending {
        p.wait(ticket, std::slice::from_mut(&mut raw))?;
        let mut bits = vec![0; mining::WORDS];
        mining::merge_masks(&raw, PACK, &mut bits, |x| x)?;
        answers.push(Answer { claim, bits });
    }
    if let Some((_, ticket)) = lost {
        p.drain_discard()?;
        if p.is_ready(ticket).is_ok() {
            return Err("discarded ticket remained live".into());
        }
    }
    if p.outstanding() != 0 {
        return Err("unreleased recovery ticket".into());
    }
    Ok(answers)
}

type Reply = Result<Vec<Answer>>;

fn serve(
    id: usize,
    adapter: Option<&Adapter>,
    requests: mpsc::Receiver<Command>,
    responses: &mpsc::Sender<Reply>,
) -> Result<()> {
    let mut pipe = None;
    let mut loaded = None;
    let mut pending = Vec::new();
    while let Ok(request) = requests.recv() {
        let mut answers = Vec::new();
        match request {
            Command::Install(header, reopen) => {
                if !pending.is_empty() {
                    return Err("replace header only after drain".into());
                }
                if reopen || pipe.is_none() {
                    drop(pipe.take());
                    pipe = Some(open(adapter)?);
                }
                pipe.as_mut()
                    .ok_or("no pipeline")?
                    .set_table(&mining::job(&header, PACK, false))?;
                loaded = Some(header);
            }
            Command::Submit(header, claims) => {
                let p = pipe.as_mut().ok_or("install a job first")?;
                if loaded != Some(header) {
                    p.set_table(&mining::job(&header, PACK, false))?;
                    loaded = Some(header);
                }
                pending = submit(p, id, claims)?;
            }
            Command::Read { lose_last } => {
                answers = read(
                    pipe.as_mut().ok_or("missing job")?,
                    std::mem::take(&mut pending),
                    lose_last,
                )?;
            }
        }
        responses
            .send(Ok(answers))
            .map_err(|_| "coordinator disconnected")?;
    }
    if !pending.is_empty() {
        return Err("worker closed with outstanding tickets".into());
    }
    Ok(())
}

fn receive(replies: &mpsc::Receiver<Reply>, timeout: Duration) -> Reply {
    replies
        .recv_timeout(timeout)
        .map_err(|e| format!("recovery worker: {e}"))?
}

// Only one outstanding request per endpoint. Each response, including
// shutdown after Vulkan teardown, has a deadline. On a fatal error the
// channels disconnect and the standalone client need not join a stuck ICD.
const TIMEOUT: Duration = Duration::from_secs(30);
pub(super) struct Worker {
    commands: mpsc::Sender<Command>,
    replies: mpsc::Receiver<Reply>,
    thread: thread::JoinHandle<()>,
}

impl Worker {
    pub fn start(id: usize, adapter: Option<Adapter>) -> Result<Self> {
        let (commands, requests) = mpsc::channel();
        let (responses, replies) = mpsc::channel();
        let thread = thread::Builder::new()
            .name(format!("recovery-{id}"))
            .spawn(move || {
                let result = serve(id, adapter.as_ref(), requests, &responses);
                let _ = responses.send(result.map(|()| Vec::new()));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            commands,
            replies,
            thread,
        })
    }
    fn ask(&self, cmd: Command) -> Reply {
        self.commands.send(cmd).map_err(|_| "worker disconnected")?;
        receive(&self.replies, TIMEOUT)
    }
    pub fn install(&self, header: [u8; 76], reopen: bool) -> Result<()> {
        self.ask(Command::Install(header, reopen)).map(|_| ())
    }
    pub fn issue(&self, header: [u8; 76], claims: &[Claim]) -> Result<()> {
        self.ask(Command::Submit(header, claims.to_vec()))
            .map(|_| ())
    }
    pub fn collect(&self, lose_last: bool) -> Reply {
        self.ask(Command::Read { lose_last })
    }
    pub fn close(self) -> Result<()> {
        drop(self.commands);
        receive(&self.replies, TIMEOUT)?;
        self.thread.join().map_err(|_| "worker panicked".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_or_missing_reply_does_not_wait_forever() {
        let (tx, rx) = mpsc::channel();
        assert!(receive(&rx, Duration::ZERO).is_err());
        tx.send(Err("device unavailable".into())).unwrap();
        assert_eq!(receive(&rx, TIMEOUT).err().unwrap(), "device unavailable");
        drop(tx);
        assert!(receive(&rx, TIMEOUT).is_err());
    }

    #[test]
    fn premature_read_propagates_worker_error_without_opening_gpu() {
        let w = Worker::start(0, None).unwrap();
        assert_eq!(w.collect(false).err().unwrap(), "missing job");
    }
}
