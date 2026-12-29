# Universal Media ASIC & Falcon Firmware HAL Design

## Overview

`src/media_asic.rs` (integrated with `src/vendor_hal.rs`) provides a vendor-neutral hardware media engine HAL and Nouveau-style signed firmware container parser to prepare optional hardware video decode/encode offload over the existing `GCL6_OP_MEDIA_SUBMIT` (opcode `58`) ring transport.

### Design Principles
- **Zero Proprietary Blobs**: No NVIDIA, AMD, or Intel firmware binaries are committed to the repository. Signed firmware is discovered at runtime from host OS locations (`/lib/firmware/...`, Windows `DriverStore\FileRepository`, or `GCL_MEDIA_FW_DIR`).
- **Universal Multi-Vendor Coverage**: Dynamically resolves capabilities across NVIDIA Turing through Blackwell (`sm_75..sm_120`), AMD RDNA2..4 / CDNA (`vcn3` / `vcn4`), and Intel Xe (`xe_lp` / `xe_hpg` / `xe2`) with zero single-SKU hardcodes.
- **Safe Fallback by Default**: If signed firmware is absent or fails validation, or if a codec/bit-depth/engine is unavailable on the target ASIC, `build_media_submit_packet` returns `uses_hardware_asic = false` and `fallback_to_compute = true` with an empty pushbuffer so callers stay on compute/software paths cleanly.

## Supported ASIC Profile Matrix

| Vendor | Arch (`codename`) | HW Classes / Engine | H.264 (Dec/Enc) | HEVC (Dec/Enc) | VP9 (Dec/Enc) | AV1 (Dec/Enc) |
| --- | --- | --- | --- | --- | --- | --- |
| NVIDIA | Turing (`tu102`) | `0xC4B0` / `0xC4B7` | 8b / 8b | 8-12b / 8-10b | 8-10b / — | — / — |
| NVIDIA | Ampere (`ga100`) | `0xC6B0` / — | 8b / — | 8-12b / — | 8-10b / — | — / — |
| NVIDIA | Ampere (`ga102`) | `0xC7B0` / `0xC7B7` | 8b / 8b | 8-12b / 8-10b | 8-10b / — | 8-10b / — |
| NVIDIA | Hopper (`gh100`) | `0xC8B0` / — | 8b / — | 8-12b / — | 8-10b / — | 8-10b / — |
| NVIDIA | Ada (`ad102`) | `0xC9B0` / `0xC9B7` | 8b / 8b | 8-12b / 8-10b | 8-10b / — | 8-10b / 8-10b |
| NVIDIA | Blackwell (`gb100`) | `0xCBB0` / — | 8-10b / — | 8-12b / — | 8-10b / — | 8-10b / — |
| NVIDIA | Blackwell (`gb202`) | `0xCBB0` / `0xCBB7` | 8-10b / 8-10b | 8-12b / 8-10b | 8-10b / — | 8-10b / 8-10b |
| AMD | RDNA2 (`vcn3`) | VCN 3.x Unified IB | 8b / 8b | 8-10b / 8-10b | 8-10b / — | 8-10b / — |
| AMD | RDNA3/4 & CDNA (`vcn4`) | VCN 4.x/5.x Unified IB | 8b / 8b | 8-10b / 8-10b | 8-10b / — | 8-10b / 8-10b |
| Intel | Xe-LP (`xe_lp`) | VDBox (MFX/HCP/AVP) | 8b / 8b | 8-12b / 8-10b | 8-10b / 8-10b | 8-10b / — |
| Intel | Alchemist/Flex (`xe_hpg`) | VDBox (MFX/HCP/AVP) | 8b / 8b | 8-12b / 8-10b | 8-10b / 8-10b | 8-10b / 8-10b |
| Intel | Battlemage/Xe3/Xe3P (`xe2`) | VDBox (MFX/HCP/AVP) | 8b / 8b | 8-12b / 8-10b | 8-10b / 8-10b | 8-10b / 8-10b |

## Firmware Container Parsers

`src/media_asic.rs` implements zero-panic, bounds-checked little-endian parsers for Nouveau-compatible Falcon firmware headers:
- `NvfwBinHdr` (24 bytes): checks `bin_magic == 0x10de`, non-zero `bin_ver`, `bin_size <= input.len()`, and `checked_add` bounds on `header_offset` and `data_offset + data_size`.
- `NvfwHsHeader` (32 bytes v1 / 44 bytes v2): validates debug/production signature slices, patch offsets, sub-header bounds, and requires non-zero `sig_prod_size`.
- `NvfwBlDesc` (36 bytes): validates 4-byte alignment of `code_entry_point` and checks `non_sec_code`, `sec_code`, and `data_size` against the payload slice.

## `GCL6_OP_MEDIA_SUBMIT` Bring-Up Flow

1. **Discover Profile**: Call `DeviceCaps::media_asic_profile()` (or `media_asic_profile_with_boot0(boot0)` on NVIDIA).
2. **Locate & Validate Firmware**: Search `profile.firmware_search_paths()` and parse with `ParsedNvfwContainer::parse_hs(...)` to produce `FalconFirmwareState::Verified` (or `HostManaged` when OS/GSP-RM owns boot, or `Absent(reason)` for safe fallback).
3. **Prepare Boot & Ring Packet**:
   - `FalconBootCommand::prepare(...)` populates IMEM/DMEM entry point and HS signature offsets for Falcon microcode load.
   - `build_media_submit_packet(...)` emits 32-bit command words within `GCL6_MEDIA_MIN_BYTES..=GCL6_MEDIA_MAX_BYTES` (`4..=2048` bytes):
     - **NVIDIA**: `SET_OBJECT` + `SET_APPLICATION_ID` + `SET_CONTROL_PARAMS` + bitstream/surface bindings + `EXECUTE` + host semaphore release on subchannel 5 (`MEDIA_SUBCH`).
     - **AMD VCN**: 6-dword `unified_ib_cmd` + surface/semaphore words.
     - **Intel VDBOX**: `MFX/HCP/AVP_PIPE_MODE_SELECT` + bitstream/surface addresses + `PIPE_CONTROL` post-sync signal + `MI_BATCH_BUFFER_END`.
4. **Verify**: Run `cargo test --lib` in repo root to validate header parsing, malformed-input rejection, multi-vendor resolution, and UAPI-bounded packet emission.
