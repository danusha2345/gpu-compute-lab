#![cfg_attr(not(any(test, feature = "std")), no_std)]

pub mod device_prop;
pub mod errors;
pub mod ffi;
pub mod launch;
pub mod memcpy;
pub mod redirect;
pub mod runtime;

#[cfg(not(any(test, feature = "std")))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
