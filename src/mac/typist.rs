//! Typing mode, for boxes that refuse a paste: the text arrives the way a keyboard brings it, without the clipboard.
//! A key press on a Mac can carry any letter along, so Bengali needs no keyboard of its own.
use crate::hands::{allowed, held, not_allowed, press};
use crate::window::Broken;
use crate::words::harmless;
use dispatch2::run_on_main;
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::CGEventFlags;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// The app that gets the letters.
fn in_front() -> Option<i32> {
    run_on_main(|_| NSWorkspace::sharedWorkspace().frontmostApplication().map(|app| app.processIdentifier()))
}

pub fn write(text: &str) -> Result<(), Broken> {
    if !allowed(true) {
        return Err(not_allowed());
    }
    let target = in_front();
    for letter in harmless(text).chars() {
        // With one of these down, our letters would be shortcuts in the app.
        let begun = Instant::now();
        while held() {
            if begun.elapsed() > Duration::from_secs(3) {
                return Err("a key like Cmd or Ctrl was held down".into());
            }
            sleep(Duration::from_millis(15));
        }
        if in_front() != target {
            return Err("another app came up".into());
        }
        if unsafe { IsSecureEventInputEnabled() } != 0 {
            return Err("this is a password box".into());
        }
        let mut room = [0; 2];
        let units = letter.encode_utf16(&mut room);
        for down in [true, false] {
            press(0, down, CGEventFlags::empty(), Some(units))?;
            sleep(Duration::from_millis(3));
        }
    }
    Ok(())
}
