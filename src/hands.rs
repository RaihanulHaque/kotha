//! Presses Shift+Insert in whatever app has the focus. It pastes almost everywhere, terminals included, where Ctrl+V does not.
//! X11 lets a program press keys. Wayland asks the user first, through the desktop's own dialog, and remembers the answer.
use crate::window::{keycode, Broken};
use std::collections::HashMap;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, KeyButMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;
use zbus::blocking::{Connection as Bus, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

pub fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Gives back the moment the keys went down.
pub fn paste() -> Result<Instant, Broken> {
    if wayland() { through_portal(true) } else { through_x11() }
}

/// Asks for the permission without pressing anything.
pub fn ask_permission() -> Result<(), Broken> {
    if wayland() { through_portal(false).map(drop) } else { Ok(()) }
}

fn through_x11() -> Result<Instant, Broken> {
    let (conn, number) = x11rb::rust_connection::RustConnection::connect(None)?;
    let root = conn.setup().roots[number].root;
    // The shortcut's own keys may still be down, and would turn the paste into something else.
    let begun = Instant::now();
    let held = KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4;
    while u16::from(conn.query_pointer(root)?.reply()?.mask) & u16::from(held) != 0 && begun.elapsed() < Duration::from_secs(2) {
        sleep(Duration::from_millis(15));
    }
    let (shift, insert) = (keycode(&conn, 0xffe1)?.ok_or("no Shift key")?, keycode(&conn, 0xff63)?.ok_or("no Insert key")?);
    let pressed = Instant::now();
    for (kind, key) in [(KEY_PRESS_EVENT, shift), (KEY_PRESS_EVENT, insert), (KEY_RELEASE_EVENT, insert), (KEY_RELEASE_EVENT, shift)] {
        conn.xtest_fake_input(kind, key, x11rb::CURRENT_TIME, root, 0, 0, 0)?.check()?;
        sleep(Duration::from_millis(8));
    }
    Ok(pressed)
}

type Options<'a> = HashMap<&'a str, Value<'a>>;

fn token_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join("kotha/paste-permission"))
}

/// The portal answers later, on an object whose name we choose, so listen there before asking.
fn answer(bus: &Bus, token: &str, ask: impl FnOnce() -> zbus::Result<()>) -> Result<HashMap<String, OwnedValue>, Broken> {
    let me = bus.unique_name().ok_or("no bus name")?.trim_start_matches(':').replace('.', "_");
    let request = Proxy::new(bus, "org.freedesktop.portal.Desktop", format!("/org/freedesktop/portal/desktop/request/{me}/{token}"), "org.freedesktop.portal.Request")?;
    let mut answers = request.receive_signal("Response")?;
    ask()?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = answers.next().ok_or("the desktop did not answer")?.body().deserialize()?;
    if code != 0 {
        return Err("permission to paste was not given".into());
    }
    Ok(results)
}

fn through_portal(press: bool) -> Result<Instant, Broken> {
    let bus = Bus::session()?;
    // Tells the desktop which app this is, so that its dialog can show a name. Older desktops do not have it.
    let _ = bus.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.host.portal.Registry"), "Register", &("app.kotha.Kotha", Options::new()));
    let remote = Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.RemoteDesktop")?;
    let made = answer(&bus, "ask1", || remote.call_method("CreateSession", &(Options::from([("handle_token", "ask1".into()), ("session_handle_token", "paste".into())]),)).map(drop))?;
    let handle: String = made.get("session_handle").ok_or("no session")?.try_clone()?.try_into()?;
    let session: OwnedObjectPath = ObjectPath::try_from(handle)?.into();
    let file = token_file();
    let remembered = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).filter(|t| !t.is_empty());
    let mut wish = Options::from([("handle_token", "ask2".into()), ("types", 1u32.into()), ("persist_mode", 2u32.into())]);
    if let Some(token) = &remembered {
        wish.insert("restore_token", token.as_str().into());
    }
    answer(&bus, "ask2", || remote.call_method("SelectDevices", &(&session, wish)).map(drop))?;
    let started = answer(&bus, "ask3", || remote.call_method("Start", &(&session, "", Options::from([("handle_token", "ask3".into())]))).map(drop))?;
    if let (Some(file), Some(token)) = (file, started.get("restore_token").and_then(|t| String::try_from(t.try_clone().ok()?).ok())) {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, token)?;
    }
    if press && remembered.is_none() {
        // The dialog had the focus; give it back to the app.
        sleep(Duration::from_millis(400));
    }
    let pressed = Instant::now();
    if press {
        const SHIFT: i32 = 42;
        const INSERT: i32 = 110;
        for (key, down) in [(SHIFT, 1u32), (INSERT, 1), (INSERT, 0), (SHIFT, 0)] {
            remote.call::<_, _, ()>("NotifyKeyboardKeycode", &(&session, Options::new(), key, down))?;
            sleep(Duration::from_millis(8));
        }
        sleep(Duration::from_millis(60));
    }
    // Closed at once, so that the desktop does not keep showing that it is being controlled.
    let _ = bus.call_method(Some("org.freedesktop.portal.Desktop"), &session, Some("org.freedesktop.portal.Session"), "Close", &());
    Ok(pressed)
}
