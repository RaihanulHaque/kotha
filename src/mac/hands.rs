//! Presses Cmd+V in whatever app has the focus. The Mac allows that only to apps that the user has switched on under
//! Privacy & Security, on the page that `page` names.
use crate::window::Broken;
use dispatch2::run_on_main;
use objc2_core_foundation::CFData;
use objc2_core_graphics::{CGPreflightPostEventAccess, CGRequestPostEventAccess, CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation};
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};
use std::ffi::c_void;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Where the user switches it on. macOS 27.3 moved it, and kept the old name for screen readers and the like.
pub fn page() -> &'static str {
    let moved = NSOperatingSystemVersion { majorVersion: 27, minorVersion: 3, patchVersion: 0 };
    if NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(moved) { "System & App Protection Override" } else { "Accessibility" }
}

pub fn not_allowed() -> Broken {
    format!("Kotha may not press keys yet: switch it on in System Settings > Privacy & Security > {}", page()).into()
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const CFData;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(layout: *const u8, key: u16, action: u16, modifiers: u32, keyboard: u32, options: u32, dead: *mut u32, room: usize, length: *mut usize, text: *mut u16) -> i32;
    fn CFRelease(thing: *const c_void);
}

/// There is no such thing on a Mac.
pub fn wayland() -> bool {
    false
}

/// Whether we may press keys. With `ask`, the system shows its question if not.
/// Not AXIsProcessTrusted: since macOS 27.3 that can say yes while the system silently drops our keys.
pub fn allowed(ask: bool) -> bool {
    CGPreflightPostEventAccess() || ask && CGRequestPostEventAccess()
}

/// Where a letter is on the user's keyboard, which need not be QWERTY. With a Bengali keyboard, shortcuts use the English one beside it.
pub fn key_for(letter: char, with_command: bool) -> Option<u16> {
    // The keyboard may only be looked at from the main thread.
    run_on_main(|_| unsafe {
        let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let layout = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = layout.as_ref().and_then(|layout| (0..128).find(|key| {
            let (mut dead, mut length, mut text) = (0, 0, [0u16; 4]);
            // 3 asks what the key shows, and the option 1 ignores dead keys.
            UCKeyTranslate(layout.byte_ptr(), *key, 3, with_command as u32, LMGetKbdType() as u32, 1, &mut dead, 4, &mut length, text.as_mut_ptr()) == 0
                && length == 1 && text[0] as u32 == letter as u32
        }));
        CFRelease(source);
        found
    })
}

/// True while Cmd, Ctrl, Option or Shift is down.
pub fn held() -> bool {
    let keys = CGEventFlags::MaskCommand | CGEventFlags::MaskControl | CGEventFlags::MaskAlternate | CGEventFlags::MaskShift;
    CGEventSource::flags_state(CGEventSourceStateID::HIDSystemState).intersects(keys)
}

/// Gives back the moment the keys went down.
pub fn paste() -> Result<Instant, Broken> {
    if !allowed(true) {
        return Err(not_allowed());
    }
    let key = key_for('v', true).unwrap_or(9);
    // The shortcut's own keys may still be down, and would turn the paste into something else.
    let begun = Instant::now();
    while held() && begun.elapsed() < Duration::from_secs(2) {
        sleep(Duration::from_millis(15));
    }
    let pressed = Instant::now();
    // Cmd goes down and up as a key of its own. Otherwise the system believes that it is still held.
    const COMMAND: u16 = 55;
    for (key, down, flags) in [(COMMAND, true, CGEventFlags::MaskCommand), (key, true, CGEventFlags::MaskCommand), (key, false, CGEventFlags::MaskCommand), (COMMAND, false, CGEventFlags::empty())] {
        press(key, down, flags, None)?;
        sleep(Duration::from_millis(8));
    }
    Ok(pressed)
}

/// Moves one key. With `text`, the key means that text, whatever the keyboard says.
pub fn press(key: u16, down: bool, flags: CGEventFlags, text: Option<&[u16]>) -> Result<(), Broken> {
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    let event = CGEvent::new_keyboard_event(source.as_deref(), key, down).ok_or("the system did not let us press a key")?;
    CGEvent::set_flags(Some(&event), flags);
    if let Some(text) = text {
        unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), text.len() as _, text.as_ptr()) };
    }
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    Ok(())
}
