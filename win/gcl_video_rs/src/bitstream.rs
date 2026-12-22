//! Annex-B BitWriter (RBSP -> EBSP emulation prevention), BitReader, and EBSP->RBSP decoder.

pub struct BitWriter<'a> {
    buf: &'a mut [u8],
    pub pos: usize,
    acc: u32,
    bits: i32,
    zeros: i32,
}

impl<'a> BitWriter<'a> {
    #[inline]
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self {
            buf,
            pos: 0,
            acc: 0,
            bits: 0,
            zeros: 0,
        }
    }

    #[inline]
    fn emit_byte(&mut self, b: u8) {
        if self.zeros >= 2 && b <= 3 {
            if let Some(slot) = self.buf.get_mut(self.pos) {
                *slot = 0x03;
            }
            self.pos += 1;
            self.zeros = 0;
        }
        if let Some(slot) = self.buf.get_mut(self.pos) {
            *slot = b;
        }
        self.pos += 1;
        self.zeros = if b == 0 { self.zeros + 1 } else { 0 };
    }

    #[inline]
    pub fn put(&mut self, val: u32, mut n: i32) {
        while n > 0 {
            let room = 32 - self.bits;
            let take = if n > room { room } else { n };
            let shift = n - take;
            let mask = if take == 32 {
                u32::MAX
            } else {
                (1u32 << take) - 1
            };
            let hi = if take == 32 { 0 } else { self.acc << take };
            self.acc = hi | ((val >> shift) & mask);
            self.bits += take;
            n -= take;
            while self.bits >= 8 {
                self.bits -= 8;
                let byte = (self.acc >> self.bits) as u8;
                self.emit_byte(byte);
            }
        }
    }

    #[inline]
    pub fn ue(&mut self, v: u32) {
        let code = v.wrapping_add(1);
        let mut n = 0i32;
        let mut t = code;
        loop {
            t >>= 1;
            if t == 0 {
                break;
            }
            n += 1;
        }
        if n > 0 {
            self.put(0, n);
        }
        self.put(code, n + 1);
    }

    #[inline]
    pub fn se(&mut self, v: i32) {
        let ue = if v > 0 {
            (2i32.wrapping_mul(v).wrapping_sub(1)) as u32
        } else {
            ((-2i32).wrapping_mul(v)) as u32
        };
        self.ue(ue);
    }

    #[inline]
    pub fn rbsp_trailing(&mut self) {
        self.put(1, 1);
        let rem = (8 - (self.bits & 7)) & 7;
        if rem > 0 {
            self.put(0, rem);
        }
        while self.bits >= 8 {
            self.bits -= 8;
            let byte = (self.acc >> self.bits) as u8;
            self.emit_byte(byte);
        }
    }

    #[inline]
    pub fn startcode(&mut self, nal_hdr: u8) {
        if self.pos.saturating_add(5) <= self.buf.len() {
            self.buf[self.pos] = 0;
            self.buf[self.pos + 1] = 0;
            self.buf[self.pos + 2] = 0;
            self.buf[self.pos + 3] = 1;
            self.buf[self.pos + 4] = nal_hdr;
        }
        self.pos += 5;
        self.acc = 0;
        self.bits = 0;
        self.zeros = 0;
    }
}

pub struct BitReader<'a> {
    buf: &'a [u8],
    pub byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    #[inline]
    pub fn new(buf: &'a [u8]) -> Self {
        Self {
            buf,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    #[inline]
    pub fn at_end(&self) -> bool {
        self.byte_pos >= self.buf.len()
    }

    #[inline]
    pub fn get1(&mut self) -> u32 {
        let Some(&cur) = self.buf.get(self.byte_pos) else {
            return 0;
        };
        let b = ((cur >> (7 - self.bit_pos)) & 1) as u32;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        b
    }

    #[inline]
    pub fn get(&mut self, n: i32) -> u32 {
        let mut v = 0u32;
        let mut i = 0;
        while i < n {
            v = (v << 1) | self.get1();
            i += 1;
        }
        v
    }

    #[inline]
    pub fn ue(&mut self) -> u32 {
        let mut z = 0i32;
        while !self.at_end() && self.get1() == 0 && z < 31 {
            z += 1;
        }
        if z == 0 {
            return 0;
        }
        ((1u32 << z) - 1) + self.get(z)
    }

    #[inline]
    pub fn se(&mut self) -> i32 {
        let u = self.ue();
        if (u & 1) != 0 {
            ((u + 1) >> 1) as i32
        } else {
            -((u >> 1) as i32)
        }
    }
}

/// Removes H.264 `0x00 0x00 0x03` emulation prevention bytes from `src` into `dst`.
pub fn ebsp_to_rbsp(src: &[u8], dst: &mut [u8]) -> usize {
    let mut d = 0usize;
    let mut zeros = 0i32;
    for &b in src {
        if zeros >= 2 && b == 0x03 {
            zeros = 0;
            continue;
        }
        if let Some(slot) = dst.get_mut(d) {
            *slot = b;
        } else {
            break;
        }
        d += 1;
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    d
}
