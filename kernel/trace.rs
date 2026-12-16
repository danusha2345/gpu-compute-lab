//! Lab V5. Both sides use a fixed-width little endian header. The driver
//! owns the endpoint identity, all fence numbers and the retained page.
pub const GET: u64 = u64::from_le_bytes(*b"GCL5GET\0");
pub const READY: u64 = u64::from_le_bytes(*b"GCL5RDY\0");
pub const PUT: u64 = u64::from_le_bytes(*b"GCL5PUT\0");
pub const ACK: u64 = u64::from_le_bytes(*b"GCL5ACK\0");
pub const PAGE: usize = 4096;
pub type Header = [u64; 16];
pub const BYTES: usize = size_of::<Header>();
pub const INVALID: i32 = -22;
pub const STALE: i32 = -116;

pub fn hello() -> Header {
    let mut h = [0; 16];
    h[0] = GET;
    h
}

pub fn welcome(identity: [u64; 3], fence: u64) -> Header {
    let mut h = [0; 16];
    h[0] = READY;
    [h[2], h[3], h[4]] = identity;
    h[12] = fence;
    h
}

/// Indices 2..5 identify the file, device incarnation and queue. Positions
/// 5..10 identify the job, generation, range, attempt and worker. A job can
/// span multiple files. Attempt order is strict only within one V5 stream.
pub struct Cursor {
    pub identity: [u64; 3],
    pub previous: u64,
    pub token: u64,
    pub job: u64,
    pub generation: u64,
    pub attempt: u64,
}

impl Cursor {
    pub fn check(&self, h: Header, len: usize) -> Result<(), i32> {
        let [
            tag,
            seq,
            session,
            device,
            queue,
            job,
            generation,
            _,
            attempt,
            _,
            _,
            first,
            last,
            token,
            x,
            y,
        ] = h;
        if len != BYTES + PAGE
            || tag != PUT
            || seq <= self.previous
            || job == 0
            || generation == 0
            || attempt == 0
            || first | last | x | y != 0
        {
            return Err(INVALID);
        }
        if [session, device, queue] != self.identity
            || token != self.token
            || generation < self.generation
            || (generation == self.generation && (job != self.job || attempt <= self.attempt))
        {
            return Err(STALE);
        }
        Ok(())
    }
}

pub fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    })
}

pub fn acknowledged(mut h: Header, first: u64, last: u64, token: u64) -> Header {
    h[0] = ACK;
    h[11] = first;
    h[12] = last;
    h[13] = token;
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_every_identity_and_cursor_before_reuse() {
        let c = Cursor {
            identity: [9, 10, 3],
            previous: 5,
            token: 161,
            job: 7,
            generation: 11,
            attempt: 12,
        };
        let h = [PUT, 6, 9, 10, 3, 7, 11, 0, 13, 0, 17, 0, 0, 161, 0, 0];
        let check = |req| c.check(req, BYTES + PAGE);
        assert_eq!(check(h), Ok(()));
        for i in [0, 1, 2, 3, 4, 5, 6, 8, 11, 12, 13, 14, 15] {
            let mut bad = h;
            bad[i] = if h[i] == 0 { 1 } else { h[i] - 1 };
            assert!(check(bad).is_err(), "slot {i}");
        }
        assert_eq!(c.check(h, BYTES + PAGE - 1), Err(INVALID));
        assert_eq!(c.check(h, BYTES + PAGE + 1), Err(INVALID));
        let mut next = h;
        next[5] = 8;
        next[6] = 12;
        next[8] = 1;
        assert_eq!(check(next), Ok(()));
        assert_ne!(hello(), welcome(c.identity, 165));
        assert_eq!(acknowledged(h, 166, 166, 161)[11..14], [166, 166, 161]);
        assert_eq!(digest(b"hello"), 0xa430d84680aabd0b);
    }
}
