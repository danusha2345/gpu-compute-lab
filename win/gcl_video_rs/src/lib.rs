#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod av1_enc;
pub mod bitstream;
pub mod caps;
pub mod cavlc;
pub mod falcon_asic;
pub mod ffi;
pub mod h264;
pub mod h264_cabac;
pub mod hevc_enc;
pub mod nal;
pub mod nvdec;
pub mod nvdec_hevc10;
pub mod nvdec_pack;
pub mod nvenc_2pass;
pub mod nvenc_rc;
pub mod rc;
pub mod tables;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
