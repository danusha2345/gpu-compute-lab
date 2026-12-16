//! Parent-side protocol. Only the parent writes the benchmark log.
use super::Result;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Background {
    child: Child,
    rx: mpsc::Receiver<String>,
    last: u64,
}

impl Drop for Background {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.reap(Duration::from_secs(2));
        }
    }
}

impl Background {
    pub(super) fn prepare(device: &str, chunk: usize, depth: usize) -> Result<Self> {
        let child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .args([
                "--coexist-worker",
                device,
                &chunk.to_string(),
                &depth.to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel();
        let mut bg = Self { child, rx, last: 0 };
        let output = bg.child.stdout.take().ok_or("missing child stdout")?;
        thread::Builder::new()
            .spawn(move || {
                for line in BufReader::new(output).lines() {
                    let Ok(s) = line else { break };
                    if tx.send(s).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        bg.expect("READY")?;
        Ok(bg)
    }

    pub(super) fn id(&self) -> u32 {
        self.child.id()
    }

    pub(super) fn send(&mut self, msg: &str) -> Result<()> {
        let input = self.child.stdin.as_mut().ok_or("child pipe closed")?;
        writeln!(input, "{msg}")
            .and_then(|_| input.flush())
            .map_err(|e| e.to_string())
    }

    pub(super) fn expect(&self, msg: &str) -> Result<()> {
        let line = self
            .rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|e| format!("SHA {msg}: {e}"))?;
        if line != msg {
            return Err(format!("expected SHA {msg}, got {line}"));
        }
        Ok(())
    }

    fn reap(&mut self, timeout: Duration) -> Result<()> {
        let until = Instant::now() + timeout;
        while Instant::now() < until {
            if let Some(s) = self.child.try_wait().map_err(|e| e.to_string())? {
                return if s.success() {
                    Ok(())
                } else {
                    Err(format!("SHA worker exited with {s}"))
                };
            }
            thread::sleep(Duration::from_millis(2));
        }
        Err("SHA worker failed to exit".into())
    }

    fn progress(&mut self, msg: &str) -> Result<()> {
        let n = msg
            .strip_prefix("P ")
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&n| n > self.last)
            .ok_or("invalid SHA progress update")?;
        self.last = n;
        Ok(())
    }

    pub(super) fn snapshot(&mut self) -> Result<u64> {
        loop {
            match self.rx.try_recv() {
                Ok(msg) => self.progress(&msg)?,
                Err(mpsc::TryRecvError::Empty) => return Ok(self.last),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("SHA worker exited early".into());
                }
            }
        }
    }

    pub(super) fn finish(&mut self) -> Result<(u64, u64, Instant)> {
        self.send("STOP")?;
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let msg = self
                .rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .map_err(|e| format!("SHA drain failed: {e}"))?;
            if let Some(rest) = msg.strip_prefix("END ") {
                let done = Instant::now();
                let (a, b) = rest.split_once(' ').ok_or("missing SHA results")?;
                let chunks = a.parse::<u64>().map_err(|_| "invalid SHA count")?;
                let hits = b.parse::<u64>().map_err(|_| "invalid SHA hit count")?;
                if self.last > chunks {
                    return Err("SHA progress exceeded confirmed count".into());
                }
                self.reap(Duration::from_secs(5))?;
                return Ok((chunks, hits, done));
            }
            self.progress(&msg)?;
        }
    }
}
