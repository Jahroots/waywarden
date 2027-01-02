//! Control+Option+P, anywhere in macOS.
use super::menu;
use std::{ffi::c_void, ptr::{null, null_mut}, sync::atomic::{AtomicBool, Ordering}};

type Ref = *const c_void;
#[repr(C)]
struct EventType(u32, u32);
#[repr(C)]
struct HotKeyId(u32, u32);

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(target: Ref, code: extern "C" fn(Ref, Ref, Ref) -> i32, n: usize, types: *const EventType, data: Ref, out: *mut Ref) -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: HotKeyId, target: Ref, options: u32, out: *mut Ref) -> i32;
}

static PRESSED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_press(_: Ref, _: Ref, _: Ref) -> i32 {
    PRESSED.store(true, Ordering::Relaxed);
    menu::wake();
    0
}

pub fn register() -> Result<(), i32> {
    const P: u32 = 0x23; // the place of the key: P on QWERTY and AZERTY
    const OPTION: u32 = 1 << 11;
    const CONTROL: u32 = 1 << 12;
    let code = u32::from_be_bytes;
    let mut hot_key = null();
    unsafe {
        let target = GetApplicationEventTarget();
        // 5: pressed
        let error = InstallEventHandler(target, on_press, 1, &EventType(code(*b"keyb"), 5), null(), null_mut());
        if error != 0 {
            return Err(error);
        }
        match RegisterEventHotKey(P, CONTROL | OPTION, HotKeyId(code(*b"wayw"), 1), target, 0, &mut hot_key) {
            0 => Ok(()),
            error => Err(error),
        }
    }
}

/// Whether the keys were pressed since the last time.
pub fn pressed() -> bool {
    PRESSED.swap(false, Ordering::Relaxed)
}
