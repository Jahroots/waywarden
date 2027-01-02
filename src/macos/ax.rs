//! macOS accessibility: the front window, its focused field and the address of its page. Also simulated keys.

use std::{ffi::c_void, ptr::null, thread::sleep, time::Duration};

pub type Ref = *const c_void;
#[repr(C)]
struct Opaque([u8; 0]);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
    static kCFTypeDictionaryKeyCallBacks: Opaque;
    static kCFTypeDictionaryValueCallBacks: Opaque;
    fn CFStringCreateWithBytes(a: Ref, bytes: *const u8, len: isize, encoding: u32, external: u8) -> Ref;
    fn CFStringGetLength(s: Ref) -> isize;
    fn CFStringGetCString(s: Ref, buffer: *mut u8, size: isize, encoding: u32) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFURLGetTypeID() -> usize;
    fn CFURLGetString(url: Ref) -> Ref;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(a: Ref) -> isize;
    fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
    fn CFGetTypeID(r: Ref) -> usize;
    fn CFEqual(a: Ref, b: Ref) -> u8;
    fn CFRetain(r: Ref) -> Ref;
    fn CFRelease(r: Ref);
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    fn CFNumberGetValue(n: Ref, kind: isize, value: *mut i32) -> u8;
    fn CFDictionaryCreate(a: Ref, keys: *const Ref, values: *const Ref, n: isize, k: *const Opaque, v: *const Opaque) -> Ref;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: Ref;
    static kCGWindowLayer: Ref;
    static kCGWindowOwnerPID: Ref;
    fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    fn CGWindowListCopyWindowInfo(options: u32, window: u32) -> Ref;
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementCopyAttributeValue(element: Ref, name: Ref, value: *mut Ref) -> i32;
    fn AXUIElementSetAttributeValue(element: Ref, name: Ref, value: Ref) -> i32;
    fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> i32;
    fn CGEventCreateKeyboardEvent(source: Ref, key: u16, down: bool) -> Ref;
    fn CGEventKeyboardSetUnicodeString(event: Ref, len: usize, text: *const u16);
    fn CGEventSetFlags(event: Ref, flags: u64);
    fn CGEventPost(tap: u32, event: Ref);
}

const UTF8: u32 = 0x0800_0100;

/// An object that we own.
pub struct Cf(pub Ref);

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

impl PartialEq for Cf {
    fn eq(&self, other: &Self) -> bool {
        unsafe { CFEqual(self.0, other.0) != 0 }
    }
}

pub fn cf(s: &str) -> Cf {
    Cf(unsafe { CFStringCreateWithBytes(null(), s.as_ptr(), s.len() as isize, UTF8, 0) })
}

/// The text of a string or of an address.
pub fn string(r: Ref) -> Option<String> {
    if r.is_null() {
        return None;
    }
    unsafe {
        let r = if CFGetTypeID(r) == CFURLGetTypeID() { CFURLGetString(r) } else { r };
        if r.is_null() || CFGetTypeID(r) != CFStringGetTypeID() {
            return None;
        }
        // At most three bytes for each UTF-16 unit, and the final zero.
        let mut buffer = vec![0u8; CFStringGetLength(r) as usize * 3 + 1];
        if CFStringGetCString(r, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) == 0 {
            return None;
        }
        buffer.truncate(buffer.iter().position(|b| *b == 0)?);
        String::from_utf8(buffer).ok()
    }
}

/// Whether macOS lets this program read windows and type. `ask`: shows the request if not.
pub fn trusted(ask: bool) -> bool {
    unsafe {
        let (keys, values) = ([kAXTrustedCheckOptionPrompt], [if ask { kCFBooleanTrue } else { kCFBooleanFalse }]);
        let (k, v) = (&raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks);
        let options = Cf(CFDictionaryCreate(null(), keys.as_ptr(), values.as_ptr(), 1, k, v));
        AXIsProcessTrustedWithOptions(options.0) != 0
    }
}

/// The owner of the frontmost ordinary window.
pub fn front_pid() -> Option<i32> {
    unsafe {
        // On screen only, without the desktop: front to back.
        let list = CGWindowListCopyWindowInfo(1 | 16, 0);
        if list.is_null() {
            return None;
        }
        let list = Cf(list);
        let number = |window: Ref, key: Ref| {
            let (n, mut value) = (CFDictionaryGetValue(window, key), 0);
            // 3: 32-bit integer
            (!n.is_null() && CFNumberGetValue(n, 3, &mut value) != 0).then_some(value)
        };
        (0..CFArrayGetCount(list.0))
            .map(|i| CFArrayGetValueAtIndex(list.0, i))
            .find(|w| number(*w, kCGWindowLayer) == Some(0))
            .and_then(|w| number(w, kCGWindowOwnerPID))
    }
}

pub fn app(pid: i32) -> Cf {
    let app = Cf(unsafe { AXUIElementCreateApplication(pid) });
    unsafe { AXUIElementSetMessagingTimeout(app.0, 2.0) };
    app
}

pub fn get(element: &Cf, name: &str) -> Option<Cf> {
    let mut value = null();
    let error = unsafe { AXUIElementCopyAttributeValue(element.0, cf(name).0, &mut value) };
    (error == 0 && !value.is_null()).then_some(Cf(value))
}

pub fn text(element: &Cf, name: &str) -> String {
    get(element, name).and_then(|v| string(v.0)).unwrap_or_default()
}

pub fn is_true(element: &Cf, name: &str) -> bool {
    get(element, name).is_some_and(|v| v.0 == unsafe { kCFBooleanTrue })
}

/// Chrome may obey although it answers with an error.
pub fn set_true(element: &Cf, name: &str) {
    unsafe { AXUIElementSetAttributeValue(element.0, cf(name).0, kCFBooleanTrue) };
}

fn children(element: &Cf) -> Vec<Cf> {
    let Some(list) = get(element, "AXChildren") else { return vec![] };
    unsafe {
        if CFGetTypeID(list.0) != CFArrayGetTypeID() {
            return vec![];
        }
        (0..CFArrayGetCount(list.0)).map(|i| Cf(CFRetain(CFArrayGetValueAtIndex(list.0, i)))).collect()
    }
}

/// Whether the window shows a web page.
pub fn has_page(window: Cf) -> bool {
    let mut queue = vec![window];
    for _ in 0..3000 {
        let Some(element) = queue.pop() else { return false };
        if text(&element, "AXRole") == "AXWebArea" {
            return true;
        }
        queue.extend(children(&element));
    }
    false
}

/// The innermost page or frame around a field. `None` outside of pages, as in the address bar.
pub fn page_of(field: &Cf) -> Option<Cf> {
    let mut element = get(field, "AXParent")?;
    for _ in 0..500 {
        if text(&element, "AXRole") == "AXWebArea" {
            return Some(element);
        }
        element = get(&element, "AXParent")?;
    }
    None
}

fn press(key: u16, character: Option<char>) {
    for down in [true, false] {
        unsafe {
            let event = Cf(CGEventCreateKeyboardEvent(null(), key, down));
            if let Some(c) = character {
                let mut units = [0; 2];
                let units = c.encode_utf16(&mut units);
                CGEventKeyboardSetUnicodeString(event.0, units.len(), units.as_ptr());
            }
            // Keys held by the user, such as those of the shortcut, must not count.
            CGEventSetFlags(event.0, 0);
            CGEventPost(0, event.0);
        }
        sleep(Duration::from_millis(3));
    }
}

/// Types the characters themselves, whatever the keyboard layout.
pub fn type_text(text: &str) {
    text.chars().for_each(|c| press(0, Some(c)));
}

pub fn press_tab() {
    press(48, None);
}
