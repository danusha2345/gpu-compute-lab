//! GA10x MMU v2, 4 KiB pages. The live path installs validated leaves via direct/memory.c.
//! NVIDIA open-gpu-kernel-modules: kernel-open/nvidia-uvm/uvm_ampere_mmu.c
//! inherits uvm_turing_mmu.c's 4 KiB path and GENERIC_MEMORY PTE layout.
//! No native GPU peer-aperture, ATS, sparse, encrypted, privileged or compressed entries.
//! A PCIe peer BAR mapped by the Linux DMA API uses the SYS aperture.
//! Physical addresses here describe bit fields, not accessible system memory.

pub const PAGE: u64 = 4096;
const GENERIC_MEMORY: u64 = 6 << 56;
const VOL: u64 = 1 << 3;
const SYS_MASK: u64 = ((1 << 46) - 1) << 8;
const VID_MASK: u64 = ((1 << 25) - 1) << 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aperture {
    Vram,
    /// Coherent system memory.
    Sys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
    /// Read/write including atomic operations.
    Atomic,
}

/// Qword indices, not byte offsets, from PDE3 to the PTE. For PDE0 select
/// the second qword of each dual entry. The unused big half must stay zero.
pub fn path(va: u64) -> Option<[usize; 5]> {
    if va >= (1 << 49) {
        return None;
    }
    Some([
        (va >> 47) as usize,
        ((va >> 38) & 511) as usize,
        ((va >> 29) & 511) as usize,
        ((va >> 21) & 255) as usize * 2 + 1,
        ((va >> 12) & 511) as usize,
    ])
}

/// Single directory entry or the small-page half of a dual PDE.
pub fn pde(pa: u64, ap: Aperture) -> Option<u64> {
    if pa & (PAGE - 1) != 0 {
        return None;
    }
    let aperture = match ap {
        Aperture::Vram if pa < 1 << 37 => 2,
        Aperture::Sys if pa < 1 << 58 => 4,
        _ => return None,
    };
    Some((pa >> 4) | VOL | aperture)
}

pub fn decode_pde(raw: u64) -> Option<(u64, Aperture)> {
    let ap = match raw & 6 {
        2 => Aperture::Vram,
        4 => Aperture::Sys,
        _ => return None,
    };
    let pa = (raw & SYS_MASK) << 4;
    (pde(pa, ap)? == raw).then_some((pa, ap))
}

/// The UVM leaf encoder supports extended video addresses via COMPTAGLINE.
/// That representation does not imply a GA10x has >37 bits of local VRAM.
pub fn pte(pa: u64, ap: Aperture, access: Access, cached: bool) -> Option<u64> {
    if pa & (PAGE - 1) != 0 {
        return None;
    }
    let location = match ap {
        Aperture::Vram if pa < 1 << 47 => ((pa >> 4) & VID_MASK) | ((pa >> 37) << 36),
        Aperture::Sys if pa < 1 << 58 => (pa >> 4) | 4,
        _ => return None,
    };
    let protection = match access {
        Access::ReadOnly => 0xc0,
        Access::ReadWrite => 0x80,
        Access::Atomic => 0,
    };
    Some(GENERIC_MEMORY | location | protection | if cached { 0 } else { VOL } | 1)
}

/// Match only canonical entries. The round trip also rejects reserved bits,
/// the peer ID field in local video memory, and invalid permission pairs.
pub fn decode_pte(raw: u64) -> Option<(u64, Aperture, Access, bool)> {
    let (pa, ap) = match raw & 6 {
        0 => (
            ((raw & VID_MASK) << 4) | (((raw >> 36) & 1023) << 37),
            Aperture::Vram,
        ),
        4 => ((raw & SYS_MASK) << 4, Aperture::Sys),
        _ => return None,
    };
    let access = match raw & 0xc0 {
        0 => Access::Atomic,
        0x80 => Access::ReadWrite,
        0xc0 => Access::ReadOnly,
        _ => return None,
    };
    let cached = raw & VOL == 0;
    (pte(pa, ap, access, cached)? == raw).then_some((pa, ap, access, cached))
}
