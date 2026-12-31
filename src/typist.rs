//! Typing mode, for boxes that refuse a paste: the text arrives the way a keyboard brings it, without the clipboard.
//! No layout has keys for both Bengali and English. On X11, unused keys get the letters we need for a moment. Wayland does not
//! allow that, so there we become an input method in IBus for a moment, which is how Bengali keyboards work too.
use crate::hands::wayland;
use crate::window::{keycode, Broken};
use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc::{channel, Sender};
use std::thread::sleep;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, KeyButMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{connection::Builder, Proxy};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, StructureBuilder, Value};

pub fn write(text: &str) -> Result<(), Broken> {
    let text = harmless(text);
    if wayland() { through_ibus(&text) } else { through_x11(&text) }
}

/// Never Enter or Tab: those could send a form.
fn harmless(text: &str) -> String {
    text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect()
}

/// X's own number for a letter.
fn symbol(c: char) -> u32 {
    match c as u32 {
        latin @ (0x20..=0x7e | 0xa0..=0xff) => latin,
        other => 0x0100_0000 + other,
    }
}

/// Cuts the text so that no part needs more than `room` different letters. Spaces have their own key.
fn rounds(text: &str, room: usize) -> Vec<(String, Vec<char>)> {
    let mut all: Vec<(String, Vec<char>)> = vec![Default::default()];
    for c in text.chars() {
        let (_, letters) = all.last().unwrap();
        if c != ' ' && !letters.contains(&c) && letters.len() == room {
            all.push(Default::default());
        }
        let (part, letters) = all.last_mut().unwrap();
        part.push(c);
        if c != ' ' && !letters.contains(&c) {
            letters.push(c);
        }
    }
    all
}

/// Keys that mean nothing on this keyboard. They mean nothing again afterwards, whatever happens in between.
struct Spare<'a>(&'a RustConnection, Vec<u8>);

impl Spare<'_> {
    fn find(conn: &RustConnection) -> Result<Spare<'_>, Broken> {
        let (low, high) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let map = conn.get_keyboard_mapping(low, high - low + 1)?.reply()?;
        let rows = map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize);
        let free: Vec<u8> = rows.zip(low..=high).filter(|(row, _)| row.iter().all(|s| *s == 0)).map(|(_, key)| key).collect();
        if free.is_empty() { Err("this keyboard has no unused keys to type with".into()) } else { Ok(Spare(conn, free)) }
    }

    /// Two letters per key, the second one with Shift.
    fn mean(&self, letters: &[char]) -> Result<(), Broken> {
        for (key, pair) in self.1.iter().zip(letters.chunks(2)) {
            self.0.change_keyboard_mapping(1, *key, 2, &[symbol(pair[0]), pair.get(1).map_or(0, |c| symbol(*c))])?;
        }
        self.0.sync()
    }
}

trait Sync {
    fn sync(&self) -> Result<(), Broken>;
}
impl Sync for RustConnection {
    fn sync(&self) -> Result<(), Broken> {
        self.get_input_focus()?.reply()?;
        Ok(())
    }
}

impl Drop for Spare<'_> {
    fn drop(&mut self) {
        // Apps look a key up when they get to it, and a slow one may still be busy with the last letters.
        sleep(Duration::from_millis(700));
        for key in &self.1 {
            let _ = self.0.change_keyboard_mapping(1, *key, 1, &[0]);
        }
        let _ = self.0.sync();
    }
}

fn through_x11(text: &str) -> Result<(), Broken> {
    let (conn, number) = RustConnection::connect(None)?;
    let root = conn.setup().roots[number].root;
    let find = |s: u32, name: &str| keycode(&conn, s)?.ok_or_else(|| Broken::from(format!("no {name} key")));
    let (shift, space) = (find(0xffe1, "Shift")?, find(0x20, "space")?);
    let press = |kind: u8, key: u8| -> Result<(), Broken> {
        conn.xtest_fake_input(kind, key, x11rb::CURRENT_TIME, root, 0, 0, 0)?.check()?;
        Ok(())
    };
    let mask = || -> Result<u16, Broken> { Ok(conn.query_pointer(root)?.reply()?.mask.into()) };
    // With one of these down, our letters would be shortcuts in the app.
    let held = u16::from(KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4);
    let hands_off = || -> Result<(), Broken> {
        let begun = Instant::now();
        while mask()? & held != 0 {
            if begun.elapsed() > Duration::from_secs(3) {
                return Err("a key like Ctrl or Super was held down".into());
            }
            sleep(Duration::from_millis(15));
        }
        Ok(())
    };
    let tap = |key: u8, shifted: bool| -> Result<(), Broken> {
        if shifted { press(KEY_PRESS_EVENT, shift)? }
        press(KEY_PRESS_EVENT, key)?;
        sleep(Duration::from_millis(3));
        press(KEY_RELEASE_EVENT, key)?;
        if shifted { press(KEY_RELEASE_EVENT, shift)? }
        sleep(Duration::from_millis(3));
        Ok(())
    };
    hands_off()?;
    let target = conn.get_input_focus()?.reply()?.focus;
    // Caps Lock would turn "meeting" into "MEETING".
    let caps = if mask()? & u16::from(KeyButMask::LOCK) != 0 { keycode(&conn, 0xffe5)? } else { None };
    if let Some(key) = caps { tap(key, false)? }
    let spare = Spare::find(&conn)?;
    let write = || -> Result<(), Broken> {
        for (i, (part, letters)) in rounds(text, spare.1.len() * 2).iter().enumerate() {
            if i > 0 {
                sleep(Duration::from_millis(250));
            }
            spare.mean(letters)?;
            // Every app has to hear about the new keys first.
            sleep(Duration::from_millis(150));
            for c in part.chars() {
                hands_off()?;
                if conn.get_input_focus()?.reply()?.focus != target {
                    return Err("another window came to the front while typing".into());
                }
                match letters.iter().position(|l| *l == c) {
                    Some(at) => tap(spare.1[at / 2], at % 2 == 1)?,
                    None => tap(space, false)?,
                }
            }
        }
        Ok(())
    };
    let done = write();
    if let Some(key) = caps { tap(key, false)? }
    done
}

const NAME: &str = "kotha";
const ENGINE: &str = "/org/freedesktop/IBus/Engine/kotha";

/// IBus sends its objects as a name, extras we do not use, and the fields.
fn object(name: &'static str, fields: Vec<Value<'static>>) -> Value<'static> {
    let mut all = StructureBuilder::new().add_field(name).add_field(HashMap::<String, Value>::new());
    for field in fields {
        all = all.append_field(field);
    }
    Value::from(all.build().expect("never empty"))
}

fn nothing() -> Value<'static> {
    Value::from(Vec::<Value>::new())
}

fn component() -> Value<'static> {
    let text = |all: &[&'static str]| all.iter().map(|s| Value::from(*s)).collect::<Vec<_>>();
    let mut engine = text(&[NAME, "Kotha", "Voice typing", "other", "Apache-2.0", "", "", "default"]);
    engine.push(0u32.into());
    engine.extend(text(&["", "", "", "", "", "", "", ""]));
    let mut fields = text(&["org.freedesktop.IBus.Kotha", "Voice typing", "1", "Apache-2.0", "", "", "", ""]);
    fields.push(nothing());
    fields.push(Value::from(vec![object("IBusEngineDesc", engine)]));
    object("IBusComponent", fields)
}

fn message(text: &str) -> Value<'static> {
    let looks = object("IBusAttrList", vec![nothing()]);
    object("IBusText", vec![Value::from(text.to_string()), Value::new(looks)])
}

enum Box_ {
    Ready,
    /// What kind of text it wants, as a number.
    Wants(u32),
}

struct Factory;

#[zbus::interface(name = "org.freedesktop.IBus.Factory")]
impl Factory {
    fn create_engine(&self, _name: &str) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(ENGINE)
    }
}

struct Engine(Sender<Box_>);

#[zbus::interface(name = "org.freedesktop.IBus.Engine")]
impl Engine {
    /// The user's own keys go on to the app.
    fn process_key_event(&self, _symbol: u32, _code: u32, _state: u32) -> bool {
        false
    }
    fn focus_in(&self) {
        let _ = self.0.send(Box_::Ready);
    }
    fn focus_out(&self) {}
    fn enable(&self) {}
    fn disable(&self) {}
    fn reset(&self) {}
    fn set_capabilities(&self, _what: u32) {}
    fn set_cursor_location(&self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    #[zbus(property)]
    fn content_type(&self) -> (u32, u32) {
        (0, 0)
    }
    #[zbus(property)]
    fn set_content_type(&mut self, kind: (u32, u32)) {
        let _ = self.0.send(Box_::Wants(kind.0));
    }
    #[zbus(signal)]
    async fn commit_text(to: &SignalEmitter<'_>, text: Value<'_>) -> zbus::Result<()>;
}

fn through_ibus(text: &str) -> Result<(), Broken> {
    const MISSING: &str = "typing on Wayland needs IBus, which is not running";
    let address = Command::new("ibus").arg("address").output().map_err(|_| MISSING)?;
    let address = String::from_utf8(address.stdout)?;
    let address = address.trim();
    if !address.contains(':') {
        return Err(MISSING.into());
    }
    // Stays when our keyboard leaves, to give the user's own back.
    let other = Builder::address(address)?.build()?;
    let keeper = Proxy::new(&other, "org.freedesktop.IBus", "/org/freedesktop/IBus", "org.freedesktop.IBus")?;
    let (tell, news) = channel();
    let bus = Builder::address(address)?.serve_at("/org/freedesktop/IBus/Factory", Factory)?.serve_at(ENGINE, Engine(tell))?.build()?;
    let ibus = Proxy::new(&bus, "org.freedesktop.IBus", "/org/freedesktop/IBus", "org.freedesktop.IBus")?;
    let before: OwnedValue = ibus.call("GetGlobalEngine", &())?;
    let before = engine_name(&before).ok_or("IBus did not say which keyboard is in use")?;
    ibus.call::<_, _, ()>("RegisterComponent", &(component(),))?;
    let write = || -> Result<(), Broken> {
        ibus.call::<_, _, ()>("SetGlobalEngine", &(NAME,))?;
        let (mut ready, mut until) = (false, Instant::now() + Duration::from_millis(1500));
        while let Ok(new) = news.recv_timeout(until.saturating_duration_since(Instant::now())) {
            match new {
                // The kind of box may be told just after.
                Box_::Ready if !ready => (ready, until) = (true, Instant::now() + Duration::from_millis(80)),
                Box_::Ready => {}
                Box_::Wants(8 | 9) => return Err("this is a password box".into()),
                Box_::Wants(_) => {}
            }
        }
        if !ready {
            return Err("no text box is waiting for text".into());
        }
        bus.emit_signal(None::<&str>, ENGINE, "org.freedesktop.IBus.Engine", "CommitText", &(message(text),))?;
        // It must arrive before we stop being the keyboard.
        sleep(Duration::from_millis(150));
        Ok(())
    };
    let done = write();
    let _ = ibus.call::<_, _, ()>("SetGlobalEngine", &(before.as_str(),));
    drop(ibus);
    let _ = bus.close();
    give_back(&keeper, &before)?;
    done
}

/// When an input method leaves, IBus forgets the user's keyboard along with it, a moment later. So look until it stays.
fn give_back(ibus: &Proxy, keyboard: &str) -> Result<(), Broken> {
    let (begun, mut good) = (Instant::now(), 0);
    while good < 6 {
        if begun.elapsed() > Duration::from_secs(5) {
            return Err(format!("could not switch back to your keyboard; run: ibus engine {keyboard}").into());
        }
        let now: Option<String> = ibus.call::<_, _, OwnedValue>("GetGlobalEngine", &()).ok().and_then(|e| engine_name(&e));
        if now.as_deref() == Some(keyboard) {
            good += 1;
        } else {
            good = 0;
            let _ = ibus.call::<_, _, ()>("SetGlobalEngine", &(keyboard,));
        }
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The third field of an engine's description.
fn engine_name(engine: &Value) -> Option<String> {
    match engine {
        Value::Value(inner) => engine_name(inner),
        Value::Structure(all) => match all.fields().get(2)? {
            Value::Str(name) => Some(name.to_string()),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_part_needs_more_letters_than_there_are_keys() {
        let text = "আমি আজকে meeting-এ ৫০০ টাকা spend করেছি।";
        let parts = rounds(text, 6);
        assert_eq!(parts.iter().map(|p| p.0.as_str()).collect::<String>(), text);
        for (part, letters) in &parts {
            assert!(letters.len() <= 6 && !letters.contains(&' '));
            assert!(part.chars().all(|c| c == ' ' || letters.contains(&c)));
        }
        assert_eq!(rounds(text, 60).len(), 1);
    }

    #[test]
    fn never_presses_enter() {
        assert_eq!(harmless("এক\nদুই\tthree\u{1b}\r"), "এক দুই three ");
    }

    #[test]
    fn ibus_objects_have_the_right_shape() {
        assert_eq!(component().value_signature().to_string(), "(sa{sv}ssssssssavav)");
        assert_eq!(message("আমি").value_signature().to_string(), "(sa{sv}sv)");
    }
}
