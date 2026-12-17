// SPDX-License-Identifier: GPL-2.0-only
//! GA102 VBIOS host parser. All firmware pointers are byte offsets, never
//! host addresses. A successful parse authorizes neither a launch nor a patch.
const BAD: i32 = -74;
type Report = [u32; 14];
fn u16at(b: &[u8], p: usize) -> Option<usize> {
    Some(u16::from_le_bytes(*b.get(p..)?.first_chunk::<2>()?) as usize)
}
fn u32at(b: &[u8], p: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*b.get(p..)?.first_chunk::<4>()?) as usize)
}
fn unique(buf: &[u8], h: usize, n: usize, s: usize, id: u8) -> Option<&[u8]> {
    if s == 0 || n == 0 {
        return None;
    }
    let entries = buf.get(h..)?.get(..n.checked_mul(s)?)?;
    let mut found = entries.chunks_exact(s).filter(|e| e.first() == Some(&id));
    let first = found.next()?;
    found.next().is_none().then_some(first)
}
fn parse(rom: &[u8], expected: u32, out: &mut Report) -> Option<()> {
    out[0] = 1;
    if crate::ga10x::gcl_ga10x_chip(expected as u16, (expected >> 16) as u16, 0x030000) != 102 {
        return None;
    }
    let rom = if rom.starts_with(b"NVGI") {
        let w = u32at(rom, 4)?;
        let p = match (w >> 8) & 255 {
            1 | 2 => u32at(rom, ((w >> 16) & 0x7fff) + 4)?,
            3 => {
                let d = u32at(rom, u32at(rom, 8)? & 0x000f_ffff)? + 4096;
                if rom.get(d..d + 4)? != b"RFRD" {
                    return None;
                }
                u32at(rom, d + 8)?
            }
            _ => return None,
        };
        rom.get(p..)?
    } else {
        rom
    };
    let mut base = 0;
    let mut first = 0;
    let mut ext = None;
    // PCI chains may mark the EFI image as final, while NVIDIA NPDE
    // continues into private images. Never use a length from another ROM.
    for i in 0..16 {
        out[0] = 10;
        out[10] = base as _;
        let b = rom.get(base..)?;
        out[11] = u16at(b, 0)? as _;
        if !matches!(u16at(b, 0)?, 0xaa55 | 0xbb77 | 0x4e56) {
            return None;
        }
        out[0] = 11;
        let p = u16at(b, 24)?;
        out[11] = p as _;
        let pc = b.get(p..)?;
        if p < 26 || !matches!(pc.get(..4)?, b"PCIR" | b"NPDS" | b"RGIS") {
            return None;
        }
        let hdr = u16at(pc, 10)?;
        out[0] = 12;
        out[11] = hdr as _;
        if hdr < 22 {
            return None;
        }
        let ty = *pc.get(20)?;
        let np = (p + hdr + 15) & !15;
        let (blocks, last) = if ty != 0x70 && b.get(np..np + 4) == Some(b"NPDE") {
            (u16at(b, np + 8)?, *b.get(np + 10)? & 128 != 0)
        } else {
            (u16at(pc, 16)?, ty == 0x70 || *pc.get(21)? & 128 != 0)
        };
        let size = blocks * 512;
        out[0] = 13;
        out[11] = size as _;
        if size < p + hdr || size > b.len() {
            return None;
        }
        if i == 0 {
            if ty != 0 || u32at(pc, 4)? != expected as usize {
                return None;
            }
            first = size;
        }
        out[0] = 14;
        out[1] = i + 1;
        if i < 4 {
            out[9] = (out[9] << 8) | u32::from(ty);
        }
        // A logical extension starts at the FIRST E0 image. Subsequent
        // E0 records extend the same address range on both GA102 boards.
        if ty == 0xe0 && ext.is_none() {
            ext = Some((base, size));
        }
        base += size;
        if last {
            break;
        }
        if i == 15 {
            return None;
        }
    }
    out[0] = 2;
    let root = rom.get(..first)?;
    let mut bits = root
        .windows(5)
        .enumerate()
        .filter(|(_, b)| *b == b"\xff\xb8BIT");
    let offset = bits.next()?.0;
    if bits.next().is_some() {
        return None;
    }
    let bit = root.get(offset..)?;
    let table = bit.get(..12)?;
    if *table.get(8)? != 12
        || *table.get(9)? < 6
        || table.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0
    {
        return None;
    }
    let p = unique(bit, 12, *table.get(10)? as _, *table.get(9)? as _, b'p')?;
    if *p.get(1)? != 2 || u16at(p, 2)? < 4 {
        return None;
    }
    let at = u32at(root, u16at(p, 4)?)?;
    let view = |v: usize| -> Option<&[u8]> {
        if v == 0 {
            return None;
        }
        if v < first {
            return root.get(v..);
        }
        if let Some((pos, _)) = ext {
            rom.get(pos..base)?.get(v - first..)
        } else {
            rom.get(..base)?.get(v..)
        }
    };
    out[0] = 3;
    out[10] = at as _;
    out[11] = ext.map_or(0, |(base, _)| base as u32);
    let pm = view(at)?;
    if *pm.get(1)? < 4 || *pm.get(2)? < 6 {
        return None;
    }
    let e = unique(
        pm,
        *pm.get(1)? as _,
        *pm.get(3)? as _,
        *pm.get(2)? as _,
        0x85,
    )?;
    out[0] = 4;
    out[10] = u32at(e, 2)? as _;
    let fw = view(u32at(e, 2)?)?;
    let header = u32at(fw, 0)?;
    let version = (header >> 8) & 255;
    let hdr = header >> 16;
    out[2] = version as _;
    out[3] = hdr as _;
    if header & 1 == 0 || version != 3 || hdr < 44 {
        return None;
    }
    let meta = fw.get(..hdr)?;
    let imem = u32at(meta, 20)?;
    let dmem = u32at(meta, 32)?;
    let pkc = u32at(meta, 8)?;
    let signatures = *meta.get(39)? as usize;
    out[4] = imem as _;
    out[5] = dmem as _;
    out[6] = signatures as _;
    out[0] = 5;
    if signatures == 0 || 44 + 384 * signatures > hdr || imem == 0 || pkc + 384 > dmem {
        return None;
    }
    let blob = fw.get(hdr..)?.get(..imem + dmem)?;
    let data = blob.get(imem..)?;
    let app = data.get(u32at(meta, 12)?..)?;
    out[0] = 6;
    if *app.first()? != 1 || *app.get(1)? < 4 || *app.get(2)? < 8 {
        return None;
    }
    let item = unique(
        app,
        *app.get(1)? as _,
        *app.get(3)? as _,
        *app.get(2)? as _,
        4,
    )?;
    if u32at(item, 0)? != 4 {
        return None;
    }
    let mapper = u32at(item, 4)?;
    let m = data.get(mapper..)?;
    let sz = u16at(m, 6)?;
    let cmd = u32at(m, 8)?;
    let room = u32at(m, 12)?;
    out[0] = 7;
    out[7] = u16at(m, 4)? as _;
    out[8] = sz as _;
    out[9] = room as _;
    if out[7] != 3
        || sz < 64
        || sz > m.len()
        || room < 48
        || cmd + room > dmem
        || !(cmd + room <= mapper || mapper + sz <= cmd)
    {
        return None;
    }
    out[12] = mapper as u32;
    out[13] = cmd as u32;
    out[10] = first as _;
    out[11] = base as _;
    out[0] = 0;
    Some(())
}

/// # Safety
/// Caller provides a bounded CPU snapshot and a disjoint 14-word report.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga102_rom(
    ptr: *const u8,
    len: usize,
    expected: u32,
    out: *mut u32,
) -> i32 {
    if ptr.is_null()
        || out.is_null()
        || !out.is_aligned()
        || !(512..=2 * 1024 * 1024).contains(&len)
    {
        return -22;
    }
    let mut report = [0; 14];
    let ok = parse(
        unsafe { core::slice::from_raw_parts(ptr, len) },
        expected,
        &mut report,
    )
    .is_some();
    unsafe {
        out.cast::<Report>().write(report);
    }
    if ok { 0 } else { BAD }
}

// Two independent plans: command selector location/value and 48-byte
// request payload for read_vbios + frts_region. All offsets are relative
// to the CPU-side DMEM image. No device addresses are followed.
fn plan(r: &Report, w: &[u64; 512]) -> Option<[u32; 32]> {
    let [base, size, end, fb, vga] = [w[19], w[20], w[21], w[22], w[23]];
    let (mapper, cmd) = (r[12], r[13]);
    if r[0] != 0
        || r[2] != 3
        || r[7] != 3
        || r[8] < 64
        || r[9] < 48
        || mapper.checked_add(r[8])? > r[5]
        || cmd.checked_add(r[9])? > r[5]
        || !(mapper + r[8] <= cmd || cmd + r[9] <= mapper)
        || size != 1 << 20
        || base == 0
        || base.checked_add(size)? != end
        || end != vga & !((128 << 10) - 1)
        || vga >= fb
        || fb - vga > 1 << 20
        || w[11] == 0
        || w[11] >= w[18]
        || w[18].checked_add(5 * 4096)? > base
    {
        return None;
    }
    let read = [1, 24, 0, 0, 0, 2];
    let region = [
        1,
        20,
        u32::try_from(base >> 12).ok()?,
        (size >> 12) as u32,
        2,
    ];
    let mut out = [0u32; 32];
    for (slot, op) in out.chunks_exact_mut(16).zip([0x15, 0x19]) {
        slot.get_mut(..4)?
            .copy_from_slice(&[mapper + 44, op, cmd, 48]);
        slot.get_mut(4..10)?.copy_from_slice(&read);
        if op == 0x15 {
            slot.get_mut(10..15)?.copy_from_slice(&region);
        }
    }
    Some(out)
}

/// # Safety
/// Caller holds private aligned buffers of 14 u32, 512 little-endian u64
/// and 32 u32. The report comes from the same board as the WPR snapshot.
/// Linux x86_64 only. No firmware upload, authentication or MMIO here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_fwsec_plan(
    rom: &Report,
    wpr: &[u64; 512],
    out: &mut [u32; 32],
    build: u32,
) -> i32 {
    let Some(expected) = plan(rom, wpr) else {
        return BAD;
    };
    match build {
        1 if out.iter().all(|v| *v == 0) => {
            *out = expected;
            0
        }
        0 if *out == expected => 0,
        _ => BAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(b: &mut [u8], p: usize, v: u32) {
        b[p..p + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn image(b: &mut [u8], start: usize, kind: u8, pages: u8, last: bool) {
        let t = &mut b[start..];
        t[..2].copy_from_slice(&[0x55, 0xaa]);
        t[24] = 32;
        t[32..36].copy_from_slice(b"PCIR");
        put(t, 36, 0x220410de);
        t[42] = 24;
        t[48] = pages;
        t[52] = kind;
        t[53] = if last { 128 } else { 0 };
    }
    fn rom() -> Vec<u8> {
        let mut b = vec![0; 7 * 512];
        image(&mut b, 0, 0, 1, false);
        image(&mut b, 512, 3, 1, true);
        b[576..580].copy_from_slice(b"NPDE");
        b[584] = 1;
        image(&mut b, 1024, 0xe0, 1, false);
        image(&mut b, 1536, 0xe0, 4, true);
        b[128..140].copy_from_slice(b"\xff\xb8BIT\x00\x00\x01\x0c\x06\x01\x56");
        b[140..146].copy_from_slice(&[b'p', 2, 4, 0, 160, 0]);
        put(&mut b, 160, 1024 + 64);
        b[1600..1606].copy_from_slice(&[1, 4, 6, 1, 0x85, 0]);
        put(&mut b, 1606, 1024 + 128);
        let desc = &mut b[1664..];
        put(desc, 0, (428 << 16) | 0x301);
        put(desc, 8, 128);
        put(desc, 20, 256);
        put(desc, 32, 512);
        desc[39] = 1;
        let dm = &mut desc[428 + 256..];
        dm[..8].copy_from_slice(&[1, 4, 8, 1, 4, 0, 0, 0]);
        put(dm, 8, 32);
        put(dm, 36, 3 | (64 << 16));
        put(dm, 40, 96);
        put(dm, 44, 48);
        b
    }
    fn parse_ok(b: &[u8]) -> Option<Report> {
        let mut r = [0; 14];
        parse(b, 0x220410de, &mut r)?;
        Some(r)
    }
    #[test]
    fn pci_efi_then_two_private_images() {
        let b = rom();
        let r = parse_ok(&b).unwrap();
        assert_eq!(&r[1..7], &[4, 3, 428, 256, 512, 1]);
        assert_eq!(&r[12..], &[32, 96]);
        for n in 0..b.len() {
            assert!(parse_ok(&b[..n]).is_none());
        }
        for at in [0, 36, 128, 141, 160, 576, 1024, 1536, 1604, 1664, 1664 + 39] {
            let mut bad = b.clone();
            bad[at] ^= if at == 1664 { 1 } else { 128 };
            assert!(parse_ok(&bad).is_none(), "offset {at}");
        }
    }
    #[test]
    fn use_the_bound_device_identity() {
        let mut b = rom();
        for device in [0x2203u32, 0x2204, 0x2206, 0x2230, 0x2238] {
            let expected = (device << 16) | 0x10de;
            put(&mut b, 36, expected);
            let mut r = [0; 14];
            assert_eq!(parse(&b, expected, &mut r), Some(()));
            assert_eq!(parse(&b, expected ^ 0x10000, &mut r), None);
        }
        for other in [0x22048086, 0x22041002, 0x248410de, 0xffff10de] {
            put(&mut b, 36, other);
            assert_eq!(parse(&b, other, &mut [0; 14]), None);
        }
    }

    #[test]
    fn directory_is_bounded() {
        for ver in 1..=3 {
            let mut b = vec![0; 8192];
            b[..4].copy_from_slice(b"NVGI");
            put(&mut b, 4, (ver << 8) | (16 << 16));
            if ver == 3 {
                put(&mut b, 8, 16);
                put(&mut b, 16, 128);
                b[4224..4228].copy_from_slice(b"RFRD");
                put(&mut b, 4232, 8192);
            } else {
                put(&mut b, 20, 8192);
            }
            b.extend(rom());
            assert!(parse_ok(&b).is_some());
            put(&mut b, if ver == 3 { 4232 } else { 20 }, u32::MAX);
            assert!(parse_ok(&b).is_none());
        }
    }
    #[test]
    fn rejects_bad_mapper_and_reservation() {
        let r = parse_ok(&rom()).unwrap();
        let mut w = [0u64; 512];
        w[11] = 1 << 20;
        w[18] = 2 << 20;
        w[19] = 3 << 20;
        w[20] = 1 << 20;
        w[21] = 4 << 20;
        w[22] = 5 << 20;
        w[23] = 4 << 20;
        let mut dst = [0; 32];
        assert_eq!(unsafe { gcl_fwsec_plan(&r, &w, &mut dst, 1) }, 0);
        assert_eq!(&dst[..4], &[76, 0x15, 96, 48]);
        assert_eq!(&dst[10..16], &[1, 20, 768, 256, 2, 0]);
        assert_eq!(&dst[16..20], &[76, 0x19, 96, 48]);
        assert_eq!(&dst[26..32], &[0; 6]);
        for i in 0..32 {
            dst[i] ^= 1;
            assert_ne!(unsafe { gcl_fwsec_plan(&r, &w, &mut dst, 0) }, 0);
            dst[i] ^= 1;
        }
        for i in [11, 18, 19, 20, 21, 22, 23] {
            let mut f = w;
            f[i] = u64::MAX;
            assert!(plan(&r, &f).is_none());
        }
        for i in [8, 9, 12, 13] {
            let mut f = r;
            f[i] = u32::MAX;
            assert!(plan(&f, &w).is_none());
        }
    }
}
