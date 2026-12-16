// SPDX-License-Identifier: GPL-2.0-only
//! Run the freestanding driver's tests in the normal Cargo test suite.
#[path = "../kernel/peer.rs"]
mod peer;
use peer::{Endpoint::*, Error, Pair};

#[test]
fn reuse_under_all_close_and_retirement_orders() {
    let mut pair = Pair::new();
    let mut previous = None;
    for step in 0..4096 {
        let src = pair.allocate(7, A, 33, 4096).unwrap();
        let dst = pair.allocate(7, B, 33, 4096).unwrap();
        let (src, dst) = if step & 1 == 0 {
            (src, dst)
        } else {
            (dst, src)
        };
        let grant = pair.grant(7, src, dst, step, 4096 - step).unwrap();
        let ticket = pair.submit(7, grant, src, dst, step, 1).unwrap();
        if let Some(old) = previous {
            for end in [A, B] {
                assert_eq!(pair.complete(7, old, end), Err(Error::Stale));
            }
        }
        previous = Some(ticket);
        let sides = if step & 2 == 0 { [A, B] } else { [B, A] };
        let close_at = (step / 16) % 3;
        for (i, side) in sides.into_iter().enumerate() {
            if i == close_at {
                pair.close(7);
            }
            assert!(!pair.idle());
            assert_eq!(pair.allocate(7, side, 33, 4096), Err(Error::Busy));
            if step & (4 << i) != 0 {
                pair.reset(side).unwrap();
            } else {
                assert_eq!(pair.complete(7, ticket, side), Ok(i == 1));
            }
            assert_eq!(pair.complete(7, ticket, side), Err(Error::Stale));
        }
        if close_at == 2 {
            pair.close(7);
        }
        assert!(pair.idle());
    }
}
