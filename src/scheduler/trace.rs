//! A claim can outlive its worker. Match a device receipt to the exact
//! request first, then check the ledger again at publication. A trace proves
//! transport completion only, never the validity of a mining solution.
use super::{
    Result,
    ranges::{Claim, Ranges},
};

#[path = "../../kernel/trace.rs"]
pub mod wire;
use wire::{Header, PAGE};

/// The only live request on a V5 file. No reuse until a matching completion.
/// On a failed write or ambiguous I/O, discard the session and close its fd.
pub struct Session {
    cursor: wire::Cursor,
    shared: bool,
    // A client-local publication gate, independent of the application's job.
    publication: Option<super::JobEpoch>,
    fence: u64,
    pending: Option<(Header, Claim)>,
    last: Option<Header>,
}

/// The claim cannot be replaced by an unrelated numeric range identifier.
pub struct Completion {
    claim: Claim,
    header: Header,
    publication: Option<super::JobEpoch>,
}

/// Terminal cancellation of one shared fd, including its duplicate handles.
/// A successful write replaces any unread part of the previous receipt.
pub struct Reset {
    request: Header,
    fence: u64,
    token: u64,
    unread: bool,
}

impl Reset {
    pub fn request(&self) -> &Header {
        &self.request
    }

    pub fn confirm(self, reply: Header) -> Result<()> {
        let mut minimum = self.fence;
        let mut token = self.token;
        if self.unread {
            if token == 0 {
                // The first PUT was accepted without reading its token.
                token = reply[13];
                if token <= self.fence {
                    return Err("stale creating PUT".into());
                }
                minimum = token.checked_add(2).ok_or("creating PUT overflow")?;
            } else {
                minimum = minimum.checked_add(1).ok_or("PUT overflow")?;
            }
        }
        let before = if token == 0 {
            reply[12]
        } else {
            reply[11].checked_sub(1).ok_or("missing reset fences")?
        };
        if before < minimum || wire::reset_receipt(self.request, token, before) != Ok(reply) {
            return Err("reset identity, token or fence mismatch".into());
        }
        Ok(())
    }
}

pub struct Release {
    request: Header,
    expected: Header,
    shared: bool,
}

impl Release {
    pub fn request(&self) -> &Header {
        &self.request
    }

    pub fn confirm(mut self, receipt: Header) -> Result<()> {
        if self.shared {
            // Other files may use the queue before detach, never between
            // detach and unref in the same submission.
            if receipt[11] < self.expected[11] {
                return Err("stale release fence".into());
            }
            self.expected = wire::end_receipt(self.request, receipt[11] - 1)
                .map_err(|_| "release fence exhausted")?;
        }
        if receipt != self.expected {
            return Err("release identity or fence mismatch".into());
        }
        Ok(())
    }
}

impl Completion {
    pub fn receipt(&self) -> &Header {
        &self.header
    }

    /// Caller has verified the application result independently. The callback
    /// must be short and cannot reenter this session or its job epoch.
    pub fn publish_verified(self, ledger: &mut Ranges, send: impl FnOnce()) -> bool {
        let publish = || ledger.publish_verified(&self.claim, send);
        match self.publication {
            Some(gate) => gate.publish_if_current(publish).unwrap_or(false),
            None => publish(),
        }
    }
}

impl Session {
    pub fn from_welcome(reply: Header, slot: u64) -> Result<Self> {
        Self::bind(reply, slot, false)
    }

    /// Requires the reply to a shared_hello. No implicit mode changes.
    pub fn from_shared_welcome(reply: Header, slot: u64) -> Result<Self> {
        Self::bind(reply, slot, true)
    }

    fn bind(reply: Header, slot: u64, shared: bool) -> Result<Self> {
        let identity = [reply[2], reply[3], slot];
        let expected = if shared {
            wire::shared_welcome(identity, reply[12])
        } else {
            wire::welcome(identity, reply[12])
        };
        if identity.contains(&0) || reply != expected {
            return Err("bad V5 device identity".into());
        }
        Ok(Self {
            shared,
            publication: shared.then(super::JobEpoch::default),
            cursor: wire::Cursor {
                identity,
                previous: 0,
                token: 0,
                job: 0,
                generation: 0,
                attempt: 0,
            },
            fence: reply[12],
            pending: None,
            last: None,
        })
    }

    /// Stop publication for this shared client immediately, including held
    /// completions. A pending PUT must already have been accepted by write().
    /// Close the fd on any error and retire outstanding claims in the ledger.
    pub fn into_reset(self) -> Result<Reset> {
        let gate = self.publication.ok_or("reset requires a shared session")?;
        gate.cancel();
        let reference = self
            .pending
            .as_ref()
            .map(|(h, _)| *h)
            .or(self.last)
            .unwrap_or_else(|| wire::shared_welcome(self.cursor.identity, self.fence));
        Ok(Reset {
            request: wire::reset(reference).map_err(|_| "invalid reset reference")?,
            fence: self.fence,
            token: self.cursor.token,
            unread: self.pending.is_some(),
        })
    }

    /// Consume the lease before issuing the final command. Close the file on
    /// any error. The caller must validate the reply before reporting release.
    pub fn into_release(self) -> Result<Release> {
        if self.pending.is_some() {
            return Err("receipt outstanding".into());
        }
        let ack = self.last.ok_or("no retained page")?;
        let request = wire::release(ack).map_err(|_| "invalid final sequence")?;
        let expected = wire::end_receipt(request, self.fence).map_err(|_| "fence exhausted")?;
        Ok(Release {
            request,
            expected,
            shared: self.shared,
        })
    }

    pub fn prepare(
        &mut self,
        ledger: &Ranges,
        claim: &Claim,
        job: u64,
        generation: u64,
        page: &[u8; PAGE],
    ) -> Result<Header> {
        if self.pending.is_some() {
            return Err("receipt outstanding".into());
        }
        if !ledger.current_attempt(claim) {
            return Err("claim expired or foreign".into());
        }
        let seq = self
            .cursor
            .previous
            .checked_add(1)
            .ok_or("sequence exhausted")?;
        let [session, device, queue] = self.cursor.identity;
        let request = [
            wire::PUT,
            seq,
            session,
            device,
            queue,
            job,
            generation,
            claim.index() as u64,
            claim.attempt(),
            claim.worker() as u64,
            wire::digest(page),
            0,
            0,
            self.cursor.token,
            0,
            0,
        ];
        self.cursor
            .check(request, wire::BYTES + PAGE)
            .map_err(|e| format!("invalid trace sequence ({e})"))?;
        self.pending = Some((request, claim.clone()));
        Ok(request)
    }

    /// A mismatch never consumes the real pending request. The first transfer
    /// creates/attaches a resource. Later transfers reuse the same page.
    pub fn complete(&mut self, received: Header) -> Result<Completion> {
        let &(request, _) = self.pending.as_ref().ok_or("no outstanding request")?;
        let minimum = self.fence.checked_add(1).ok_or("fence exhausted")?;
        let first = if self.shared && received[11] >= minimum {
            received[11]
        } else {
            minimum
        };
        let (last, token) = if self.cursor.token == 0 {
            (first.checked_add(2).ok_or("fence exhausted")?, first)
        } else {
            (first, self.cursor.token)
        };
        if received != wire::acknowledged(request, first, last, token) {
            return Err("receipt identity, digest or fence mismatch".into());
        }
        let (_, claim) = self.pending.take().ok_or("claim missing")?;
        self.fence = last;
        self.last = Some(received);
        self.cursor.previous = request[1];
        self.cursor.token = token;
        self.cursor.job = request[5];
        self.cursor.generation = request[6];
        self.cursor.attempt = request[8];
        Ok(Completion {
            claim,
            header: received,
            publication: self.publication.clone(),
        })
    }
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[path = "trace_guest.rs"]
mod guest;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::JobEpoch;

    #[test]
    fn reset_revokes_held_results_without_cancelling_the_job() {
        let id = [7, 4, 3];
        assert!(
            Session::from_welcome(wire::welcome(id, 160), 3)
                .unwrap()
                .into_reset()
                .is_err()
        );
        let mut ledger = Ranges::new(2, JobEpoch::default()).unwrap();
        let open = |id| Session::from_shared_welcome(wire::shared_welcome(id, 160), 3).unwrap();
        let mut a = open(id);
        let mut b = open([8, 4, 3]);
        let ca = ledger.claim(0).unwrap().unwrap();
        let cb = ledger.claim(1).unwrap().unwrap();
        let ha = a.prepare(&ledger, &ca, 1, 1, &[1; PAGE]).unwrap();
        let hb = b.prepare(&ledger, &cb, 1, 1, &[2; PAGE]).unwrap();
        let late = a.complete(wire::acknowledged(ha, 161, 163, 161)).unwrap();
        let live = b.complete(wire::acknowledged(hb, 164, 166, 164)).unwrap();
        let reset = a.into_reset().unwrap();
        let receipt = wire::reset_receipt(*reset.request(), 161, 166).unwrap();
        reset.confirm(receipt).unwrap();
        assert!(!late.publish_verified(&mut ledger, || panic!()));
        assert!(live.publish_verified(&mut ledger, || {}));
        assert_eq!(ledger.retire(0), 1);
        let retry = ledger.claim(1).unwrap().unwrap();
        assert_eq!(retry.index(), ca.index());
        let h = b.prepare(&ledger, &retry, 1, 1, &[3; PAGE]).unwrap();
        let ok = b.complete(wire::acknowledged(h, 169, 169, 164)).unwrap();
        assert!(ok.publish_verified(&mut ledger, || {}));
        assert!(ledger.complete());
    }

    #[test]
    fn reset_checks_empty_unread_and_reused_pages() {
        for state in 0..4 {
            for failure in 0..=16 {
                let mut s =
                    Session::from_shared_welcome(wire::shared_welcome([7, 4, 3], 160), 3).unwrap();
                let mut ledger = Ranges::new(2, JobEpoch::default()).unwrap();
                if state > 0 {
                    let c = ledger.claim(0).unwrap().unwrap();
                    let h = s.prepare(&ledger, &c, 1, 1, &[9; PAGE]).unwrap();
                    if state >= 2 {
                        s.complete(wire::acknowledged(h, 161, 163, 161)).unwrap();
                    }
                    if state == 3 {
                        let c = ledger.claim(0).unwrap().unwrap();
                        s.prepare(&ledger, &c, 1, 1, &[8; PAGE]).unwrap();
                    }
                }
                let reset = s.into_reset().unwrap();
                let mut reply =
                    wire::reset_receipt(*reset.request(), if state == 0 { 0 } else { 161 }, 164)
                        .unwrap();
                if failure < 16 {
                    if state == 0 && failure == 12 {
                        reply[12] = 159;
                    } else {
                        reply[failure] ^= 1;
                    }
                }
                assert_eq!(
                    reset.confirm(reply).is_ok(),
                    failure == 16,
                    "state {state} field {failure}"
                );
            }
        }
    }

    #[test]
    fn shared_fences_allow_interleaving_only_between_operations() {
        let id = [7, 4, 3];
        let ready = wire::shared_welcome(id, 160);
        assert_ne!(wire::hello(), wire::shared_hello());
        assert!(Session::from_welcome(ready, 3).is_err());
        assert!(Session::from_shared_welcome(wire::welcome(id, 160), 3).is_err());
        for fault in 0..=5 {
            let mut ledger = Ranges::new(2, JobEpoch::default()).unwrap();
            let mut s = Session::from_shared_welcome(ready, 3).unwrap();
            let c = ledger.claim(0).unwrap().unwrap();
            let req = s.prepare(&ledger, &c, 1, 1, &[7; PAGE]).unwrap();
            for (first, last, token) in [
                (160, 162, 160),
                (165, 168, 165),
                (165, 167, 161),
                (u64::MAX, 1, 1),
            ] {
                assert!(
                    s.complete(wire::acknowledged(req, first, last, token))
                        .is_err()
                );
            }
            let ack = s.complete(wire::acknowledged(req, 165, 167, 165)).unwrap();
            assert!(ack.publish_verified(&mut ledger, || {}));
            let c = ledger.claim(0).unwrap().unwrap();
            let req = s.prepare(&ledger, &c, 1, 1, &[9; PAGE]).unwrap();
            for (first, last, token) in [(167, 167, 165), (173, 174, 165), (173, 173, 173)] {
                assert!(
                    s.complete(wire::acknowledged(req, first, last, token))
                        .is_err()
                );
            }
            s.complete(wire::acknowledged(req, 173, 173, 165)).unwrap();
            let release = s.into_release().unwrap();
            let mut end = wire::end_receipt(*release.request(), 182).unwrap();
            match fault {
                1 => end[2] += 1,
                2 => end[11..13].copy_from_slice(&[173, 174]),
                3 => end[12] += 1,
                4 => end[11] = u64::MAX,
                5 => end[13] += 1,
                _ => {}
            }
            assert_eq!(release.confirm(end).is_ok(), fault == 0);
        }
    }

    #[test]
    fn queue_identity_is_opaque_and_must_match_the_requested_endpoint() {
        for key in [1, 3, 4, 7, 31, 0x1_0003_1121, u64::MAX] {
            let ready = wire::welcome([1, 9, key], 160);
            assert!(Session::from_welcome(ready, key).is_ok());
            assert!(Session::from_welcome(ready, key ^ 1).is_err());
        }
        assert!(Session::from_welcome(wire::welcome([1, 9, 0], 160), 0).is_err());
    }

    #[test]
    fn equal_fences_are_not_a_global_completion_id() {
        let mut ledger = Ranges::new(1, JobEpoch::default()).unwrap();
        let mut other = Ranges::new(1, JobEpoch::default()).unwrap();
        let claim = ledger.claim(1).unwrap().unwrap();
        let second = other.claim(1).unwrap().unwrap();
        let id = [9, 40, 3];
        let hello = wire::welcome(id, 160);
        assert!(Session::from_welcome(hello, 4).is_err());
        let mut a = Session::from_welcome(hello, 3).unwrap();
        let mut b = Session::from_welcome(wire::welcome([10, 40, 3], 160), 3).unwrap();
        let page = [37; PAGE];
        assert!(a.prepare(&other, &claim, 2, 3, &page).is_err());
        let h = a.prepare(&ledger, &claim, 2, 3, &page).unwrap();
        let k = b.prepare(&other, &second, 2, 3, &page).unwrap();
        let ack = wire::acknowledged(h, 161, 163, 161);
        assert!(a.prepare(&ledger, &claim, 2, 3, &page).is_err());
        assert!(b.complete(ack).is_err());
        for i in 0..16 {
            let mut wrong = ack;
            wrong[i] ^= 1;
            assert!(a.complete(wrong).is_err());
        }
        assert_eq!(ledger.retire(1), 1);
        let replacement = ledger.claim(1).unwrap().unwrap();
        assert!(
            !a.complete(ack)
                .unwrap()
                .publish_verified(&mut ledger, || panic!())
        );
        assert!(a.complete(ack).is_err());
        let h = a.prepare(&ledger, &replacement, 2, 3, &page).unwrap();
        assert!(a.complete(ack).is_err());
        assert!(
            a.complete(wire::acknowledged(h, 164, 164, 161))
                .unwrap()
                .publish_verified(&mut ledger, || {})
        );
        assert!(
            b.complete(wire::acknowledged(k, 161, 163, 161))
                .unwrap()
                .publish_verified(&mut other, || {})
        );
        assert!(ledger.complete() && other.complete());
    }

    #[test]
    fn release_requires_an_idle_lease_and_both_fences() {
        let open = || Session::from_welcome(wire::welcome([8, 9, 4], 160), 4).unwrap();
        assert!(open().into_release().is_err());
        let mut ledger = Ranges::new(1, JobEpoch::default()).unwrap();
        let claim = ledger.claim(1).unwrap().unwrap();
        for trial in 0..=17 {
            let mut s = open();
            let h = s.prepare(&ledger, &claim, 12, 1, &[7; PAGE]).unwrap();
            if trial == 0 {
                assert!(s.into_release().is_err());
                continue;
            }
            s.complete(wire::acknowledged(h, 161, 163, 161)).unwrap();
            let release = s.into_release().unwrap();
            let mut reply = *release.request();
            reply[0] = wire::ENDED;
            reply[11] = 164;
            reply[12] = 165;
            if trial <= 16 {
                reply[trial - 1] ^= 1;
            }
            assert_eq!(release.confirm(reply).is_ok(), trial == 17);
        }
    }

    #[test]
    fn cancellation_after_receipt_still_reaches_publication_gate() {
        let epoch = JobEpoch::default();
        let mut ledger = Ranges::new(2, epoch.clone()).unwrap();
        let mut s = Session::from_welcome(wire::welcome([2, 3, 4], 160), 4).unwrap();
        let first = ledger.claim(0).unwrap().unwrap();
        let h = s.prepare(&ledger, &first, 9, 1, &[16; PAGE]).unwrap();
        let done = s.complete(wire::acknowledged(h, 161, 163, 161)).unwrap();
        let second = ledger.claim(0).unwrap().unwrap();
        assert!(s.prepare(&ledger, &second, 10, 1, &[16; PAGE]).is_err());
        epoch.cancel();
        assert!(!done.publish_verified(&mut ledger, || panic!()));
        assert!(s.prepare(&ledger, &second, 9, 1, &[16; PAGE]).is_err());
        assert_eq!(ledger.published(), 0);
    }
}
