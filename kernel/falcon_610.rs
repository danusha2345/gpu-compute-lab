// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` NVIDIA 610.43.03 Falcon / RISC-V / SEC2 register,
//! IMEM/DMEM transfer-command, DMA base/offset & bounds, HS launch planning,
//! and TU102/GA100 generic loader descriptor logic.
//!
//! Shared between the Windows KMDF driver (`win/gcl_kmdf/gpu_unlock/falcon.c`,
//! compiled via `kernel/policy.rs` into `gcl_policy.obj`) and host
//! `cargo test --test pci_policy`.

use crate::fw_prep_610::dma_cmd as fw_dma_cmd;

pub const GCL_RS_FALCON_OK: u32 = 0;
pub const GCL_RS_FALCON_ERR_EINVAL: u32 = 1;
pub const GCL_RS_FALCON_ERR_ERANGE: u32 = 2;

pub const GCL_RS_FALCON_POLL_MATCH: u32 = 0;
pub const GCL_RS_FALCON_POLL_PENDING: u32 = 1;
pub const GCL_RS_FALCON_POLL_INACCESSIBLE: u32 = 2;

/* Falcon / RISC-V register offsets used by Rust logic */
pub const GCL_RS_FALCON_REG_CPUCTL: u32 = 0x0000_0100;
pub const GCL_RS_FALCON_REG_CPUCTL_ALIAS: u32 = 0x0000_0130;

#[cfg(test)]
const GCL_RS_FALCON_REG_HWCFG2: u32 = 0x0000_00f4;
#[cfg(test)]
const GCL_RS_FALCON_REG_ENGINE: u32 = 0x0000_03c0;

/* Status & control bits */
pub const GCL_RS_FALCON_ENGINE_RESET_BIT: u32 = 1u32 << 0;
pub const GCL_RS_FALCON_HWCFG2_RISCV_BIT: u32 = 1u32 << 10;
pub const GCL_RS_RISCV_BCR_CTRL_CORE_RISCV_BIT: u32 = 1u32 << 4;
pub const GCL_RS_FALCON_CPUCTL_HALTED_BIT: u32 = 1u32 << 4;
pub const GCL_RS_FALCON_CPUCTL_ALIAS_EN_BIT: u32 = 1u32 << 6;
pub const GCL_RS_FALCON_FBIF_CTL_ALLOW_PHYS_BIT: u32 = 1u32 << 7;
pub const GCL_RS_FALCON_DMACTL_REQUIRE_CTX_BIT: u32 = 1u32 << 0;
pub const GCL_RS_FALCON_IMEMC_AINCW_BIT: u32 = 1u32 << 24;
pub const GCL_RS_FALCON_IMEMC_SECURE_BIT: u32 = 1u32 << 28;
pub const GCL_RS_FALCON_DMEMC_AINCW_BIT: u32 = 1u32 << 24;

pub const GCL_RS_FALCON_LOADER_SIZE: u64 = 768;
pub const GCL_RS_FALCON_LOADER_DESC_WORDS: u32 = 21;
pub const GCL_RS_FALCON_LOADER_DMA_IDX: u32 = 4;
pub const GCL_RS_FALCON_LOADER_IMEM_TAG_BASE: u32 = 0xfd;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsFalconDmaPlan {
    pub base_lo: u32,
    pub base_hi: u32,
    pub chunks: u32,
    pub rounded_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsFalconHsIn {
    pub dma: u64,
    pub code_off: u32,
    pub code_size: u32,
    pub code_va: u32,
    pub code_pa: u32,
    pub os_code_off: u32,
    pub os_code_size: u32,
    pub data_off: u32,
    pub data_size: u32,
    pub data_pa: u32,
    pub sig_dmem: u32,
    pub engine_mask: u32,
    pub ucode_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsFalconHsPlan {
    pub code_src: u64,
    pub os_code_src: u64,
    pub data_src: u64,
    pub os_dma_cmd: u32,
    pub code_dma_cmd: u32,
    pub data_dma_cmd: u32,
    pub brom_paraaddr: u32,
    pub brom_engidmask: u32,
    pub brom_curr_ucode_id: u32,
    pub brom_mod_sel: u32,
    pub bootvec: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsFalconLoaderIn {
    pub dma: u64,
    pub loader_size: u64,
    pub has_loader: u32,
    pub data_off: u32,
    pub imem_pa: u32,
    pub imem_ns_size: u32,
    pub imem_sec_pa: u32,
    pub imem_sec_size: u32,
    pub dmem_size: u32,
    pub _pad0: u32,
}

#[inline]
pub const fn is_inaccessible(value: u32) -> bool {
    value == u32::MAX || (value & 0xffff_0000) == 0xbadf_0000
}

#[inline]
pub const fn poll_eval(read_err: bool, value: u32, mask: u32, expect: u32) -> u32 {
    if read_err || is_inaccessible(value) {
        GCL_RS_FALCON_POLL_INACCESSIBLE
    } else if (value & mask) == expect {
        GCL_RS_FALCON_POLL_MATCH
    } else {
        GCL_RS_FALCON_POLL_PENDING
    }
}

#[inline]
pub const fn reg_addr(base: u32, reg_offset: u32) -> u32 {
    base.wrapping_add(reg_offset)
}

#[inline]
pub const fn fbif_transcfg_addr(fbif_base: u32, index: u32) -> u32 {
    fbif_base.wrapping_add(index.wrapping_mul(4))
}

#[inline]
pub const fn engine_reset_val(engine: u32, assert_reset: bool) -> u32 {
    if assert_reset {
        engine | GCL_RS_FALCON_ENGINE_RESET_BIT
    } else {
        engine & !GCL_RS_FALCON_ENGINE_RESET_BIT
    }
}

#[inline]
pub const fn has_riscv(hwcfg2: u32) -> bool {
    (hwcfg2 & GCL_RS_FALCON_HWCFG2_RISCV_BIT) != 0
}

#[inline]
pub const fn riscv_needs_switch(bcr_ctrl: u32) -> bool {
    (bcr_ctrl & GCL_RS_RISCV_BCR_CTRL_CORE_RISCV_BIT) != 0
}

#[inline]
pub const fn cpuctl_is_halted(cpuctl: u32) -> bool {
    (cpuctl & GCL_RS_FALCON_CPUCTL_HALTED_BIT) != 0
}

#[inline]
pub const fn cpuctl_start_addr(base: u32, cpuctl: u32) -> u32 {
    let off = if (cpuctl & GCL_RS_FALCON_CPUCTL_ALIAS_EN_BIT) != 0 {
        GCL_RS_FALCON_REG_CPUCTL_ALIAS
    } else {
        GCL_RS_FALCON_REG_CPUCTL
    };
    base.wrapping_add(off)
}

#[inline]
pub const fn fbif_ctl_enable_phys(ctl: u32) -> u32 {
    ctl | GCL_RS_FALCON_FBIF_CTL_ALLOW_PHYS_BIT
}

#[inline]
pub const fn fbif_transcfg_phys_coh(transcfg: u32) -> u32 {
    (transcfg & !7u32) | 5u32
}

#[inline]
pub const fn dmactl_disable_ctx_req(dmactl: u32) -> u32 {
    dmactl & !GCL_RS_FALCON_DMACTL_REQUIRE_CTX_BIT
}

/// DMATRFMOFFS is 24 bits, FBOFFS is 32 bits, and BASE is 49 bits.
/// Reject truncation/wrap before submitting any part of a transfer.
#[inline]
pub const fn dma_valid(dest: u32, mem_off: u32, src: u64, size: u32) -> bool {
    let rounded = (size as u64 + 255) & !255u64;
    size != 0
        && (((dest as u64) | (mem_off as u64) | src) & 255) == 0
        && (dest as u64) + rounded <= (1u64 << 24)
        && (mem_off as u64) + rounded <= (1u64 << 32)
        && src < (1u64 << 49)
        && (mem_off as u64) + rounded <= (1u64 << 49) - src
}

/// Validate a Falcon DMA transfer and compute `DMATRFBASE`, `DMATRFBASE1`, and chunk count.
pub const fn dma_plan(
    dest: u32,
    mem_off: u32,
    src: u64,
    size: u32,
) -> Result<GclRsFalconDmaPlan, u32> {
    if !dma_valid(dest, mem_off, src, size) {
        return Err(GCL_RS_FALCON_ERR_EINVAL);
    }
    let rounded = (size as u64 + 255) & !255u64;
    let shifted = src >> 8;
    Ok(GclRsFalconDmaPlan {
        base_lo: shifted as u32,
        base_hi: ((shifted >> 32) as u32) & 0x1ff,
        chunks: (rounded >> 8) as u32,
        rounded_size: rounded as u32,
    })
}

/// Validate HS image DMA geometry and compute DMA sources, commands, and BROM register values.
pub fn hs_plan(input: &GclRsFalconHsIn) -> Result<GclRsFalconHsPlan, u32> {
    let code_off = u64::from(input.code_off);
    let code_va = u64::from(input.code_va);
    let data_off = u64::from(input.data_off);

    let code_base = match input.dma.checked_add(code_off) {
        Some(v) => v,
        None => return Err(GCL_RS_FALCON_ERR_ERANGE),
    };
    let code_src = match code_base.checked_sub(code_va) {
        Some(v) => v,
        None => return Err(GCL_RS_FALCON_ERR_ERANGE),
    };
    let data_src = match input.dma.checked_add(data_off) {
        Some(v) => v,
        None => return Err(GCL_RS_FALCON_ERR_ERANGE),
    };

    if !dma_valid(input.code_pa, input.code_va, code_src, input.code_size) {
        return Err(GCL_RS_FALCON_ERR_EINVAL);
    }
    if input.data_size != 0 && !dma_valid(input.data_pa, 0, data_src, input.data_size) {
        return Err(GCL_RS_FALCON_ERR_EINVAL);
    }

    Ok(GclRsFalconHsPlan {
        code_src,
        os_code_src: input.dma.wrapping_add(u64::from(input.os_code_off)),
        data_src,
        os_dma_cmd: fw_dma_cmd(true, false),
        code_dma_cmd: fw_dma_cmd(true, true),
        data_dma_cmd: fw_dma_cmd(false, false),
        brom_paraaddr: input.sig_dmem,
        brom_engidmask: input.engine_mask,
        brom_curr_ucode_id: input.ucode_id & 0xff,
        brom_mod_sel: 1,
        bootvec: input.code_va,
    })
}

/// Validate TU102/GA100 generic loader image parameters.
pub const fn loader_validate(input: &GclRsFalconLoaderIn) -> Result<(), u32> {
    if input.has_loader == 0
        || input.loader_size != GCL_RS_FALCON_LOADER_SIZE
        || (input.dma & 255) != 0
        || input.dma > u64::MAX - (input.data_off as u64)
        || (input.data_off & 255) != 0
    {
        return Err(GCL_RS_FALCON_ERR_EINVAL);
    }
    Ok(())
}

/// Compute IMEM destination byte offset for the 2-block generic loader from `FALCON_HWCFG`.
pub const fn loader_imem_dst(hwcfg: u32) -> Result<u32, u32> {
    let blocks = hwcfg & 0x1ff;
    if blocks < 2 {
        return Err(GCL_RS_FALCON_ERR_ERANGE);
    }
    Ok((blocks - 2) << 8)
}

/// Pack the 21-word `RM_FLCN_BL_DMEM_DESC` (84 bytes) for TU102/GA100 generic loader.
pub fn loader_pack_desc(input: &GclRsFalconLoaderIn, out_desc: &mut [u32]) -> Result<(), u32> {
    if out_desc.len() < GCL_RS_FALCON_LOADER_DESC_WORDS as usize {
        return Err(GCL_RS_FALCON_ERR_EINVAL);
    }
    loader_validate(input)?;
    let data_dma = match input.dma.checked_add(u64::from(input.data_off)) {
        Some(v) => v,
        None => return Err(GCL_RS_FALCON_ERR_EINVAL),
    };
    for slot in out_desc.iter_mut().take(GCL_RS_FALCON_LOADER_DESC_WORDS as usize) {
        *slot = 0;
    }
    out_desc[8] = GCL_RS_FALCON_LOADER_DMA_IDX;
    out_desc[9] = input.dma as u32;
    out_desc[10] = (input.dma >> 32) as u32;
    out_desc[11] = input.imem_pa;
    out_desc[12] = input.imem_ns_size;
    out_desc[13] = input.imem_sec_pa;
    out_desc[14] = input.imem_sec_size;
    out_desc[16] = data_dma as u32;
    out_desc[17] = (data_dma >> 32) as u32;
    out_desc[18] = input.dmem_size;
    Ok(())
}

#[inline]
pub const fn dmemc_cmd(offset: u32, auto_inc_write: bool) -> u32 {
    offset | if auto_inc_write { GCL_RS_FALCON_DMEMC_AINCW_BIT } else { 0 }
}

#[inline]
pub const fn imemc_cmd(offset: u32, auto_inc_write: bool, secure: bool) -> u32 {
    offset
        | if auto_inc_write { GCL_RS_FALCON_IMEMC_AINCW_BIT } else { 0 }
        | if secure { GCL_RS_FALCON_IMEMC_SECURE_BIT } else { 0 }
}

#[inline]
pub const fn imem_tag(addr: u32) -> u32 {
    addr >> 8
}

#[inline]
pub const fn loader_imem_tag(byte_off: u32) -> u32 {
    GCL_RS_FALCON_LOADER_IMEM_TAG_BASE.wrapping_add(byte_off >> 8)
}

/* ================================ C FFI Exports ================================ */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_inaccessible(value: u32) -> u32 {
    u32::from(is_inaccessible(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_poll_eval(
    read_err: u32,
    value: u32,
    mask: u32,
    expect: u32,
) -> u32 {
    poll_eval(read_err != 0, value, mask, expect)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_reg_addr(base: u32, reg_offset: u32) -> u32 {
    reg_addr(base, reg_offset)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_fbif_transcfg_addr(fbif_base: u32, index: u32) -> u32 {
    fbif_transcfg_addr(fbif_base, index)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_engine_reset_val(engine: u32, assert_reset: u32) -> u32 {
    engine_reset_val(engine, assert_reset != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_has_riscv(hwcfg2: u32) -> u32 {
    u32::from(has_riscv(hwcfg2))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_riscv_needs_switch(bcr_ctrl: u32) -> u32 {
    u32::from(riscv_needs_switch(bcr_ctrl))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_cpuctl_is_halted(cpuctl: u32) -> u32 {
    u32::from(cpuctl_is_halted(cpuctl))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_cpuctl_start_addr(base: u32, cpuctl: u32) -> u32 {
    cpuctl_start_addr(base, cpuctl)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_fbif_ctl_enable_phys(ctl: u32) -> u32 {
    fbif_ctl_enable_phys(ctl)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_fbif_transcfg_phys_coh(transcfg: u32) -> u32 {
    fbif_transcfg_phys_coh(transcfg)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_dmactl_disable_ctx_req(dmactl: u32) -> u32 {
    dmactl_disable_ctx_req(dmactl)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_dma_valid(
    dest: u32,
    mem_off: u32,
    src: u64,
    size: u32,
) -> u32 {
    u32::from(dma_valid(dest, mem_off, src, size))
}

/// # Safety
/// `out` must be null or a valid writable pointer to `GclRsFalconDmaPlan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_falcon_dma_plan(
    dest: u32,
    mem_off: u32,
    src: u64,
    size: u32,
    out: *mut GclRsFalconDmaPlan,
) -> u32 {
    if out.is_null() {
        return GCL_RS_FALCON_ERR_EINVAL;
    }
    match dma_plan(dest, mem_off, src, size) {
        Ok(plan) => {
            unsafe {
                *out = plan;
            }
            GCL_RS_FALCON_OK
        }
        Err(rc) => rc,
    }
}

/// # Safety
/// `input` and `out` must be null or valid pointers to their respective structs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_falcon_hs_plan(
    input: *const GclRsFalconHsIn,
    out: *mut GclRsFalconHsPlan,
) -> u32 {
    if input.is_null() || out.is_null() {
        return GCL_RS_FALCON_ERR_EINVAL;
    }
    let inp = unsafe { &*input };
    match hs_plan(inp) {
        Ok(plan) => {
            unsafe {
                *out = plan;
            }
            GCL_RS_FALCON_OK
        }
        Err(rc) => rc,
    }
}

/// # Safety
/// `input` must be null or a valid readable pointer to `GclRsFalconLoaderIn`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_falcon_loader_validate(input: *const GclRsFalconLoaderIn) -> u32 {
    if input.is_null() {
        return GCL_RS_FALCON_ERR_EINVAL;
    }
    let inp = unsafe { &*input };
    match loader_validate(inp) {
        Ok(()) => GCL_RS_FALCON_OK,
        Err(rc) => rc,
    }
}

/// # Safety
/// `out_dst` must be null or a valid writable pointer to `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_falcon_loader_imem_dst(hwcfg: u32, out_dst: *mut u32) -> u32 {
    if out_dst.is_null() {
        return GCL_RS_FALCON_ERR_EINVAL;
    }
    match loader_imem_dst(hwcfg) {
        Ok(dst) => {
            unsafe {
                *out_dst = dst;
            }
            GCL_RS_FALCON_OK
        }
        Err(rc) => rc,
    }
}

/// # Safety
/// `input` must be valid if non-null; `out_desc` must point to at least `desc_words` writable `u32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_falcon_loader_pack_desc(
    input: *const GclRsFalconLoaderIn,
    out_desc: *mut u32,
    desc_words: u32,
) -> u32 {
    if input.is_null() || out_desc.is_null() || desc_words < GCL_RS_FALCON_LOADER_DESC_WORDS {
        return GCL_RS_FALCON_ERR_EINVAL;
    }
    let inp = unsafe { &*input };
    let slice = unsafe { core::slice::from_raw_parts_mut(out_desc, desc_words as usize) };
    match loader_pack_desc(inp, slice) {
        Ok(()) => GCL_RS_FALCON_OK,
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_dmemc_cmd(offset: u32, auto_inc_write: u32) -> u32 {
    dmemc_cmd(offset, auto_inc_write != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_imemc_cmd(
    offset: u32,
    auto_inc_write: u32,
    secure: u32,
) -> u32 {
    imemc_cmd(offset, auto_inc_write != 0, secure != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_imem_tag(addr: u32) -> u32 {
    imem_tag(addr)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_loader_imem_tag(byte_off: u32) -> u32 {
    loader_imem_tag(byte_off)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_falcon_dma_cmd(imem: u32, secure: u32) -> u32 {
    fw_dma_cmd(imem != 0, secure != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inaccessible_and_poll_eval() {
        assert_eq!(gcl_rs_falcon_inaccessible(0xffff_ffff), 1);
        assert_eq!(gcl_rs_falcon_inaccessible(0xbadf_0000), 1);
        assert_eq!(gcl_rs_falcon_inaccessible(0xbadf_5678), 1);
        assert_eq!(gcl_rs_falcon_inaccessible(0xbad0_0000), 0);
        assert_eq!(gcl_rs_falcon_inaccessible(0x0000_0000), 0);
        assert_eq!(gcl_rs_falcon_inaccessible(0xffff_fffe), 0);

        assert_eq!(
            gcl_rs_falcon_poll_eval(1, 0, 1, 0),
            GCL_RS_FALCON_POLL_INACCESSIBLE
        );
        assert_eq!(
            gcl_rs_falcon_poll_eval(0, 0xbadf_1234, 0, 0),
            GCL_RS_FALCON_POLL_INACCESSIBLE
        );
        assert_eq!(
            gcl_rs_falcon_poll_eval(0, 0xffff_ffff, 1, 1),
            GCL_RS_FALCON_POLL_INACCESSIBLE
        );
        assert_eq!(
            gcl_rs_falcon_poll_eval(0, 0x0010, 0x10, 0x10),
            GCL_RS_FALCON_POLL_MATCH
        );
        assert_eq!(
            gcl_rs_falcon_poll_eval(0, 0x0000, 0x10, 0x10),
            GCL_RS_FALCON_POLL_PENDING
        );
    }

    #[test]
    fn register_addresses_and_bit_ops() {
        assert_eq!(
            gcl_rs_falcon_reg_addr(0x0084_0000, GCL_RS_FALCON_REG_ENGINE),
            0x0084_03c0
        );
        assert_eq!(
            gcl_rs_falcon_reg_addr(0x0011_0000, GCL_RS_FALCON_REG_HWCFG2),
            0x0011_00f4
        );
        assert_eq!(gcl_rs_falcon_fbif_transcfg_addr(0x0084_0600, 0), 0x0084_0600);
        assert_eq!(gcl_rs_falcon_fbif_transcfg_addr(0x0084_0600, 4), 0x0084_0610);

        assert_eq!(gcl_rs_falcon_engine_reset_val(0x10, 1), 0x11);
        assert_eq!(gcl_rs_falcon_engine_reset_val(0x11, 0), 0x10);

        assert_eq!(gcl_rs_falcon_has_riscv(1 << 10), 1);
        assert_eq!(gcl_rs_falcon_has_riscv(!(1 << 10)), 0);
        assert_eq!(gcl_rs_falcon_riscv_needs_switch(1 << 4), 1);
        assert_eq!(gcl_rs_falcon_riscv_needs_switch(0x01), 0);

        assert_eq!(gcl_rs_falcon_cpuctl_is_halted(0x10), 1);
        assert_eq!(gcl_rs_falcon_cpuctl_is_halted(0x00), 0);
        assert_eq!(
            gcl_rs_falcon_cpuctl_start_addr(0x0084_0000, 0x40),
            0x0084_0130
        );
        assert_eq!(
            gcl_rs_falcon_cpuctl_start_addr(0x0084_0000, 0x00),
            0x0084_0100
        );

        assert_eq!(gcl_rs_falcon_fbif_ctl_enable_phys(0x0), 0x80);
        assert_eq!(gcl_rs_falcon_fbif_transcfg_phys_coh(0xffff_fffa), 0xffff_fffd);
        assert_eq!(gcl_rs_falcon_dmactl_disable_ctx_req(0x03), 0x02);
    }

    #[test]
    fn dma_valid_and_plan_bounds() {
        // Basic valid 256-byte aligned transfer
        let mut plan = GclRsFalconDmaPlan::default();
        assert_eq!(
            unsafe { gcl_rs_falcon_dma_plan(0x100, 0x200, 0x1_2345_6700, 0x101, &mut plan) },
            GCL_RS_FALCON_OK
        );
        assert_eq!(plan.base_lo, 0x0123_4567);
        assert_eq!(plan.base_hi, 0);
        assert_eq!(plan.chunks, 2);
        assert_eq!(plan.rounded_size, 512);

        // High 49-bit DMA address (bit 48 set)
        let high_src = (0x1ffu64 << 40) | 0x0000_abcd_ef00u64;
        assert_eq!(
            unsafe { gcl_rs_falcon_dma_plan(0, 0, high_src, 256, &mut plan) },
            GCL_RS_FALCON_OK
        );
        assert_eq!(plan.base_hi, 0x1ff);
        assert_eq!(plan.base_lo, 0x00ab_cdef);
        assert_eq!(plan.chunks, 1);

        // Zero size rejected
        assert_eq!(gcl_rs_falcon_dma_valid(0, 0, 0x1000, 0), 0);
        // Misaligned dest, mem_off, src rejected
        assert_eq!(gcl_rs_falcon_dma_valid(1, 0, 0x1000, 256), 0);
        assert_eq!(gcl_rs_falcon_dma_valid(0, 4, 0x1000, 256), 0);
        assert_eq!(gcl_rs_falcon_dma_valid(0, 0, 0x1080, 256), 0);
        // Exceeds 24-bit DMATRFMOFFS
        assert_eq!(gcl_rs_falcon_dma_valid(0x00ff_ff00, 0, 0x1000, 256), 1);
        assert_eq!(gcl_rs_falcon_dma_valid(0x00ff_ff00, 0, 0x1000, 257), 0);
        // Exceeds 32-bit FBOFFS
        assert_eq!(gcl_rs_falcon_dma_valid(0, 0xffff_ff00, 0x1000, 256), 1);
        assert_eq!(gcl_rs_falcon_dma_valid(0, 0xffff_ff00, 0x1000, 257), 0);
        // Exceeds 49-bit BASE
        assert_eq!(gcl_rs_falcon_dma_valid(0, 0, 1u64 << 49, 256), 0);
        assert_eq!(
            gcl_rs_falcon_dma_valid(0, 0, (1u64 << 49) - 256, 256),
            1
        );
        assert_eq!(
            gcl_rs_falcon_dma_valid(0, 0, (1u64 << 49) - 256, 257),
            0
        );
        // Null out pointer rejected
        assert_eq!(
            unsafe { gcl_rs_falcon_dma_plan(0, 0, 0x1000, 256, core::ptr::null_mut()) },
            GCL_RS_FALCON_ERR_EINVAL
        );
    }

    #[test]
    fn hs_plan_success_and_errors() {
        let valid = GclRsFalconHsIn {
            dma: 0x1000_0000,
            code_off: 0x400,
            code_size: 0x800,
            code_va: 0x200,
            code_pa: 0x200,
            os_code_off: 0x0,
            os_code_size: 0x200,
            data_off: 0x1000,
            data_size: 0x400,
            data_pa: 0x0,
            sig_dmem: 0x180,
            engine_mask: 0x400,
            ucode_id: 0x123,
        };
        let mut plan = GclRsFalconHsPlan::default();
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&valid, &mut plan) },
            GCL_RS_FALCON_OK
        );
        assert_eq!(plan.code_src, 0x1000_0200);
        assert_eq!(plan.os_code_src, 0x1000_0000);
        assert_eq!(plan.data_src, 0x1000_1000);
        assert_eq!(plan.os_dma_cmd, gcl_rs_falcon_dma_cmd(1, 0));
        assert_eq!(plan.code_dma_cmd, gcl_rs_falcon_dma_cmd(1, 1));
        assert_eq!(plan.data_dma_cmd, gcl_rs_falcon_dma_cmd(0, 0));
        assert_eq!(plan.brom_paraaddr, 0x180);
        assert_eq!(plan.brom_engidmask, 0x400);
        assert_eq!(plan.brom_curr_ucode_id, 0x23);
        assert_eq!(plan.brom_mod_sel, 1);
        assert_eq!(plan.bootvec, 0x200);

        // Underflow: dma + code_off < code_va -> ERANGE
        let mut bad_underflow = valid;
        bad_underflow.dma = 0x100;
        bad_underflow.code_off = 0x100;
        bad_underflow.code_va = 0x300;
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&bad_underflow, &mut plan) },
            GCL_RS_FALCON_ERR_ERANGE
        );

        // Overflow: dma + data_off wraps u64 -> ERANGE
        let mut bad_overflow = valid;
        bad_overflow.dma = u64::MAX - 0x100;
        bad_overflow.code_off = 0;
        bad_overflow.data_off = 0x200;
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&bad_overflow, &mut plan) },
            GCL_RS_FALCON_ERR_ERANGE
        );

        // Invalid code_size == 0 -> EINVAL
        let mut bad_size = valid;
        bad_size.code_size = 0;
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&bad_size, &mut plan) },
            GCL_RS_FALCON_ERR_EINVAL
        );

        // Invalid data_pa alignment when data_size != 0 -> EINVAL
        let mut bad_data = valid;
        bad_data.data_pa = 0x10;
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&bad_data, &mut plan) },
            GCL_RS_FALCON_ERR_EINVAL
        );

        // data_size == 0 ignores data_pa alignment
        let mut no_data = valid;
        no_data.data_size = 0;
        no_data.data_pa = 0x10;
        assert_eq!(
            unsafe { gcl_rs_falcon_hs_plan(&no_data, &mut plan) },
            GCL_RS_FALCON_OK
        );
    }

    #[test]
    fn loader_validation_imem_dst_and_desc_packing() {
        let inp = GclRsFalconLoaderIn {
            dma: 0x0000_0002_1234_5600,
            loader_size: 768,
            has_loader: 1,
            data_off: 0x2000,
            imem_pa: 0x100,
            imem_ns_size: 0x400,
            imem_sec_pa: 0x500,
            imem_sec_size: 0x800,
            dmem_size: 0x1000,
            _pad0: 0,
        };
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_validate(&inp) },
            GCL_RS_FALCON_OK
        );

        let mut bad = inp;
        bad.loader_size = 512;
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_validate(&bad) },
            GCL_RS_FALCON_ERR_EINVAL
        );
        bad = inp;
        bad.has_loader = 0;
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_validate(&bad) },
            GCL_RS_FALCON_ERR_EINVAL
        );
        bad = inp;
        bad.dma |= 0x80;
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_validate(&bad) },
            GCL_RS_FALCON_ERR_EINVAL
        );

        // HWCFG IMEM destination calculation
        let mut dst = 0u32;
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_imem_dst(0x100, &mut dst) },
            GCL_RS_FALCON_OK
        );
        assert_eq!(dst, 0xfe00);
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_imem_dst(1, &mut dst) },
            GCL_RS_FALCON_ERR_ERANGE
        );

        // Pack 21-word RM_FLCN_BL_DMEM_DESC
        let mut desc = [0xdead_beefu32; 21];
        assert_eq!(
            unsafe { gcl_rs_falcon_loader_pack_desc(&inp, desc.as_mut_ptr(), 21) },
            GCL_RS_FALCON_OK
        );
        assert_eq!(desc[0], 0);
        assert_eq!(desc[7], 0);
        assert_eq!(desc[8], 4);
        assert_eq!(desc[9], 0x1234_5600);
        assert_eq!(desc[10], 0x0000_0002);
        assert_eq!(desc[11], 0x100);
        assert_eq!(desc[12], 0x400);
        assert_eq!(desc[13], 0x500);
        assert_eq!(desc[14], 0x800);
        assert_eq!(desc[15], 0);
        assert_eq!(desc[16], 0x1234_7600);
        assert_eq!(desc[17], 0x0000_0002);
        assert_eq!(desc[18], 0x1000);
        assert_eq!(desc[19], 0);
        assert_eq!(desc[20], 0);
    }

    #[test]
    fn imem_dmem_commands_and_tags() {
        assert_eq!(gcl_rs_falcon_dmemc_cmd(0, 1), 1 << 24);
        assert_eq!(gcl_rs_falcon_dmemc_cmd(0x40, 0), 0x40);
        assert_eq!(gcl_rs_falcon_imemc_cmd(0xfe00, 1, 0), 0xfe00 | (1 << 24));
        assert_eq!(
            gcl_rs_falcon_imemc_cmd(0x200, 1, 1),
            0x200 | (1 << 24) | (1 << 28)
        );
        assert_eq!(gcl_rs_falcon_imem_tag(0x300), 3);
        assert_eq!(gcl_rs_falcon_loader_imem_tag(0), 0xfd);
        assert_eq!(gcl_rs_falcon_loader_imem_tag(256), 0xfe);
        assert_eq!(gcl_rs_falcon_dma_cmd(0, 0), 0x600);
        assert_eq!(gcl_rs_falcon_dma_cmd(0, 1), 0x600);
        assert_eq!(gcl_rs_falcon_dma_cmd(1, 0), 0x610);
        assert_eq!(gcl_rs_falcon_dma_cmd(1, 1), 0x614);
    }
}
