// SPDX-License-Identifier: GPL-2.0-only
//! Single-page virtio-gpu stream. Each file retains its own page.
//! Resource and page numbers are fixed by the driver, never by userspace.
use super::{EOVERFLOW, EPROTO, Op, Result, Ring, Transport};
use crate::upload::{PAGE_BYTES, REQUEST_BYTES};
use Op::{Attach, Create, Detach, Disable, Flush, Release, Scanout, Transfer};
const PUT: u64 = u64::from_le_bytes(*b"GCL2PUT\0");
const END: u64 = u64::from_le_bytes(*b"GCL2END\0");
const ACK: u64 = u64::from_le_bytes(*b"GCL2ACK\0");
const RESOURCE: u32 = 33;

// The authoritative generation is the first fence issued for this lease.
// A stale request cannot acquire a page by naming a previous generation.
pub(super) struct Plan {
    pub id: u64,
    pub next: [u64; 2],
    pub upload: bool,
    token: u64,
    first: u64,
    last: u64,
    ops: &'static [Op],
}

impl Plan {
    pub fn parse(
        header: [u64; 4],
        len: usize,
        previous: u64,
        fence: u64,
        state: [u64; 2],
    ) -> Result<Self> {
        let [tag, id, token, flags] = header.map(u64::from_le);
        if id <= previous || flags > 1 || token != state[0] || (token != 0 && state[1] != flags) {
            return Err(-22);
        }
        let ops: &'static [Op] = match (tag, token == 0, flags) {
            (PUT, true, 0) => &[Create, Attach, Transfer],
            (PUT, true, 1) => &[Create, Attach, Transfer, Scanout, Flush],
            (PUT, false, 0) => &[Transfer],
            (PUT, false, 1) => &[Transfer, Flush],
            (END, false, 0) => &[Detach, Release],
            (END, false, 1) => &[Disable, Detach, Release],
            _ => return Err(-22),
        };
        let upload = tag == PUT;
        if len != REQUEST_BYTES + if upload { PAGE_BYTES } else { 0 } {
            return Err(-22);
        }
        let last = fence.checked_add(ops.len() as u64).ok_or(EOVERFLOW)?;
        let first = fence + 1;
        let token = if token == 0 { first } else { token };
        let next = if upload { [token, flags] } else { [0; 2] };
        Ok(Self {
            id,
            next,
            upload,
            token,
            first,
            last,
            ops,
        })
    }

    pub fn execute(&self, port: &mut impl Transport, inject: bool) -> Result<()> {
        self.execute_on(port, inject, 0)
    }

    pub fn execute_on(&self, port: &mut impl Transport, inject: bool, page: u32) -> Result<()> {
        let fault = (inject && self.first != self.token).then_some(Transfer);
        self.run(port, page, fault)
    }

    fn run(&self, port: &mut impl Transport, page: u32, fault: Option<Op>) -> Result<()> {
        if page >= super::DEPTH as u32
            || (page != 0
                && self
                    .ops
                    .iter()
                    .any(|op| matches!(op, Scanout | Flush | Disable)))
        {
            return Err(-22);
        }
        let mut ring = Ring::new();
        ring.last = self.first - 1;
        for &op in self.ops {
            let ticket = ring.reserve()?;
            port.submit(ticket, op, RESOURCE + page, page)?;
            port.kick()?;
            // Leave the descriptor and backing owned until device reset.
            if fault == Some(op) {
                return Err(-110);
            }
            ring.retire(port.receive()?)?;
        }
        if !ring.idle() || ring.last != self.last {
            return Err(EPROTO);
        }
        Ok(())
    }

    pub fn receipt(&self, checksum: u64) -> [u64; 8] {
        let n = self.ops.len() as u64;
        [
            ACK, self.id, self.token, self.first, self.last, checksum, n, n,
        ]
        .map(u64::to_le)
    }
}

/// A shared client may cancel even after the maximum sequence number.
pub(super) fn cancel(
    port: &mut impl Transport,
    fence: u64,
    token: u64,
    page: u32,
    inject: bool,
) -> Result<()> {
    let header = [END, 1, token, 0].map(u64::to_le);
    Plan::parse(header, REQUEST_BYTES, 0, fence, [token, 0])?.run(
        port,
        page,
        inject.then_some(Detach),
    )
}

pub(super) fn close(
    port: &mut impl Transport,
    fence: u64,
    state: [u64; 2],
    page: u32,
) -> Result<()> {
    // An implicit close must work even when the final user id was u64::MAX.
    let header = [END, 1, state[0], state[1]].map(u64::to_le);
    Plan::parse(header, REQUEST_BYTES, 0, fence, state)?.execute_on(port, false, page)
}

#[cfg(test)]
mod tests {
    use super::super::Ticket;
    use super::*;
    #[derive(Default)]
    struct Device {
        page: u32,
        log: Vec<Op>,
        pending: Option<Ticket>,
        last: u64,
        kicks: u64,
        bad: bool,
    }
    impl Transport for Device {
        fn submit(&mut self, t: Ticket, op: Op, id: u32, page: u32) -> Result<()> {
            assert!(self.pending.replace(t).is_none());
            assert_eq!(self.last + 1, t.fence);
            assert_eq!((id, page), (33 + self.page, self.page));
            self.last = t.fence;
            self.log.push(op);
            Ok(())
        }
        fn kick(&mut self) -> Result<()> {
            self.kicks += 1;
            Ok(())
        }
        fn receive(&mut self) -> Result<Ticket> {
            let mut t = self.pending.take().unwrap();
            if self.bad {
                t.fence -= 1;
            }
            Ok(t)
        }
    }

    #[test]
    fn cancellation_waits_for_detach_before_unref() {
        for inject in [false, true] {
            let mut d = Device {
                page: 7,
                last: 166,
                ..Default::default()
            };
            let result = cancel(&mut d, 166, 161, 7, inject);
            if inject {
                assert_eq!(result, Err(-110));
                assert_eq!(d.log, [Detach]);
                assert_eq!(d.pending.unwrap().fence, 167);
            } else {
                result.unwrap();
                assert_eq!(d.log, [Detach, Release]);
                assert_eq!(d.last, 168);
                assert!(d.pending.is_none());
            }
        }
    }

    #[test]
    fn retained_slots_follow_the_same_backing_through_close() {
        for page in 0..=super::super::DEPTH as u32 {
            let mut d = Device {
                page,
                ..Default::default()
            };
            let job = Plan::parse([PUT, 1, 0, 0].map(u64::to_le), 4128, 0, 0, [0; 2]).unwrap();
            let result = job.execute_on(&mut d, false, page);
            if page == super::super::DEPTH as u32 {
                assert_eq!(result, Err(-22));
                assert!(d.log.is_empty());
            } else {
                result.unwrap();
                close(&mut d, 3, job.next, page).unwrap();
                assert_eq!(d.log, [Create, Attach, Transfer, Detach, Release]);
            }
        }
    }

    #[test]
    fn retained_page_only_attaches_once_and_display_is_explicit() {
        for display in [0, 1] {
            let mut d = Device {
                last: 160,
                ..Default::default()
            };
            let mut state = [0; 2];
            for i in 1..=17 {
                let tag = if i == 17 { END } else { PUT };
                let len = if i == 17 { 32 } else { 4128 };
                let job = Plan::parse(
                    [tag, i, state[0], display].map(u64::to_le),
                    len,
                    i - 1,
                    d.last,
                    state,
                )
                .unwrap();
                let start = d.last;
                assert_eq!(job.id, i);
                assert_eq!(job.upload, i != 17);
                job.execute(&mut d, i == 1).unwrap();
                let n = d.last - start;
                assert_eq!(
                    job.receipt(91).map(u64::from_le),
                    [ACK, i, 161, start + 1, d.last, 91, n, n]
                );
                state = job.next;
            }
            assert_eq!(state, [0; 2]);
            assert_eq!(d.kicks, if display == 0 { 20 } else { 38 });
            assert_eq!(d.log[..3], [Create, Attach, Transfer]);
            assert_eq!(d.log[d.log.len() - 2..], [Detach, Release]);
            for (op, count) in [
                (Create, 1),
                (Attach, 1),
                (Release, 1),
                (Detach, 1),
                (Transfer, 16),
                (Scanout, display),
                (Disable, display),
                (Flush, 16 * display),
            ] {
                assert_eq!(d.log.iter().filter(|v| **v == op).count() as u64, count);
            }
        }
    }
    #[test]
    fn reject_stale_token_replay_wrong_mode_and_bad_length_before_submit() {
        for h in [
            [0, 4, 161, 0],
            [PUT, 3, 161, 0],
            [PUT, 4, 0, 0],
            [PUT, 4, 162, 0],
            [PUT, 4, 161, 1],
            [PUT, 4, 161, 2],
        ] {
            assert!(Plan::parse(h.map(u64::to_le), 4128, 3, 165, [161, 0]).is_err());
        }
        for (tag, len) in [(PUT, 32), (PUT, 4127), (PUT, 4129), (END, 4128)] {
            assert!(Plan::parse([tag, 4, 161, 0].map(u64::to_le), len, 3, 165, [161, 0]).is_err());
        }
        assert!(Plan::parse([END, 1, 0, 0].map(u64::to_le), 32, 0, 0, [0; 2]).is_err());
        assert!(
            Plan::parse(
                [PUT, 1, 0, 0].map(u64::to_le),
                4128,
                0,
                u64::MAX - 2,
                [0; 2]
            )
            .is_err()
        );
    }
    #[test]
    fn release_on_close_and_quarantine_on_uncertain_completion() {
        let mut d = Device {
            last: 165,
            ..Default::default()
        };
        close(&mut d, 165, [161, 1], 0).unwrap();
        assert_eq!(d.log, [Disable, Detach, Release]);
        for fault in [true, false] {
            let mut d = Device {
                last: 163,
                bad: !fault,
                ..Default::default()
            };
            let job =
                Plan::parse([PUT, 2, 161, 0].map(u64::to_le), 4128, 1, 163, [161, 0]).unwrap();
            assert_eq!(
                job.execute(&mut d, fault),
                Err(if fault { -110 } else { EPROTO })
            );
            assert_eq!(d.log, [Transfer]);
            assert_eq!(d.pending.is_some(), fault);
        }
    }
}
