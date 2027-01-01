//! The floating window, the clipboard and the shortcut, all over X11. Mint and other X11 desktops speak it directly, and on
//! Wayland it goes through XWayland, which unlike Wayland itself lets a small window float on top without taking the focus.
use std::sync::Arc;
use std::time::Instant;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub use x11rb::protocol::Event;

pub const TALK_KEYS: &str = "Super+Alt+Space";
pub const TYPE_KEYS: &str = "Super+Alt+T";
pub const PASTE_KEYS: &str = "Ctrl+V";
/// X's numbers for the keys that go with Super+Alt.
const TALK: u32 = 0x20;
const TYPE: u32 = 0x74;

/// What an event from the screen means for us.
pub enum Heard {
    Nothing,
    Talk,
    Type,
    Click,
    RightClick,
    /// The clipboard text from before.
    Old(String),
}

/// Runs the program. Only a Mac needs more than this.
pub fn host(work: impl FnOnce() -> Result<(), Broken> + Send + 'static) -> Result<(), Broken> {
    work()
}

pub type Broken = Box<dyn std::error::Error + Send + Sync>;

x11rb::atom_manager! {
    pub Names: NamesCookie {
        CLIPBOARD, TARGETS, UTF8_STRING, TEXT, INCR, OLD_TEXT,
        _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_NOTIFICATION, _NET_WM_NAME,
        PLAIN: b"text/plain", PLAIN_UTF8: b"text/plain;charset=utf-8",
    }
}

pub struct Window {
    conn: Arc<RustConnection>,
    root: Window32,
    window: Window32,
    /// Never shown: owns the clipboard.
    clerk: Window32,
    gc: Gcontext,
    names: Names,
    width: u16,
    height: u16,
    pub scale: f32,
    /// What we offer to whoever pastes.
    offer: Option<String>,
    /// When an app last took that text.
    taken: Option<Instant>,
    /// When a key last came up, in X's own time.
    released: u32,
    /// Clipboard text that is arriving in pieces.
    pieces: Option<Vec<u8>>,
}
type Window32 = x11rb::protocol::xproto::Window;

impl Window {
    pub fn open(size: impl Fn(f32) -> (usize, usize)) -> Result<Self, Broken> {
        Self::open_on(None, size)
    }

    fn open_on(display: Option<&str>, size: impl Fn(f32) -> (usize, usize)) -> Result<Self, Broken> {
        let (conn, number) = RustConnection::connect(display)?;
        let screen = conn.setup().roots[number].clone();
        let names = Names::new(&conn)?.reply()?;
        let visual = screen.allowed_depths.iter().filter(|d| d.depth == 32).flat_map(|d| &d.visuals).find(|v| v.class == VisualClass::TRUE_COLOR)
            .ok_or("this screen cannot show see-through windows")?.visual_id;
        let (colours, window, clerk, gc) = (conn.generate_id()?, conn.generate_id()?, conn.generate_id()?, conn.generate_id()?);
        conn.create_colormap(ColormapAlloc::NONE, colours, screen.root, visual)?;
        let scale = dpi(&conn, screen.root).map_or(1.0, |d| (d / 96.0).clamp(1.0, 3.0));
        let (width, height) = size(scale);
        let look = CreateWindowAux::new().background_pixel(0).border_pixel(0).colormap(colours).override_redirect(1)
            .event_mask(EventMask::BUTTON_PRESS | EventMask::EXPOSURE);
        conn.create_window(32, window, screen.root, 0, 0, width as u16, height as u16, 0, WindowClass::INPUT_OUTPUT, visual, &look)?;
        conn.change_property32(PropMode::REPLACE, window, names._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[names._NET_WM_WINDOW_TYPE_NOTIFICATION])?;
        conn.change_property8(PropMode::REPLACE, window, names._NET_WM_NAME, names.UTF8_STRING, b"Kotha")?;
        conn.create_window(0, clerk, screen.root, -9, -9, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
        conn.create_gc(gc, window, &CreateGCAux::new())?;
        conn.flush()?;
        Ok(Window { conn: Arc::new(conn), root: screen.root, window, clerk, gc, names, width: width as u16, height: height as u16, scale, offer: None, taken: None, released: 0, pieces: None })
    }

    /// Shows the window near the bottom of the screen that the pointer is on, without taking the focus.
    pub fn show(&self) -> Result<(), Broken> {
        let at = self.conn.query_pointer(self.root)?.reply()?;
        let screens = self.conn.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let on = |m: &&x11rb::protocol::randr::MonitorInfo| (m.x..m.x + m.width as i16).contains(&at.root_x) && (m.y..m.y + m.height as i16).contains(&at.root_y);
        let (x, y, w, h) = screens.iter().find(on).or(screens.iter().find(|m| m.primary)).or(screens.first()).map(|m| (m.x as i32, m.y as i32, m.width as i32, m.height as i32))
            .map_or_else(|| self.conn.get_geometry(self.root)?.reply().map(|g| (0, 0, g.width as i32, g.height as i32)).map_err(Broken::from), Ok)?;
        let place = ConfigureWindowAux::new().x(x + (w - self.width as i32) / 2).y(y + h - self.height as i32 - (72.0 * self.scale) as i32).stack_mode(StackMode::ABOVE);
        self.conn.configure_window(self.window, &place)?;
        self.conn.map_window(self.window)?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn hide(&self) -> Result<(), Broken> {
        self.conn.unmap_window(self.window)?;
        self.conn.flush()?;
        Ok(())
    }

    /// While the sand falls away, clicks go to whatever is underneath.
    /// Otherwise they count from the row `top`, where the glass begins.
    pub fn clickable(&self, yes: bool, top: usize) -> Result<(), Broken> {
        let all = [Rectangle { x: 0, y: top as i16, width: self.width, height: self.height.saturating_sub(top as u16) }];
        self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, self.window, 0, 0, if yes { &all } else { &[] })?;
        Ok(())
    }

    pub fn paint(&self, pixels: &[u8]) -> Result<(), Broken> {
        // In strips: an X request has a size limit.
        let row = self.width as usize * 4;
        for (i, strip) in pixels.chunks(row * 32).enumerate() {
            self.conn.put_image(ImageFormat::Z_PIXMAP, self.window, self.gc, self.width, (strip.len() / row) as u16, 0, i as i16 * 32, 0, 32, strip)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    /// Passes on what happens on the screen, for as long as `send` says yes.
    pub fn watch(&self, send: impl Fn(Event) -> bool + Send + 'static) {
        let conn = self.conn.clone();
        std::thread::spawn(move || while let Ok(event) = conn.wait_for_event() {
            if !send(event) {
                break;
            }
        });
    }

    pub fn understand(&mut self, event: &Event) -> Result<Heard, Broken> {
        Ok(match event {
            // A key held down repeats as a release and a press at the same instant: only the first press counts.
            Event::KeyRelease(up) => {
                self.released = up.time;
                Heard::Nothing
            }
            Event::KeyPress(down) if down.time.wrapping_sub(self.released) < 3 => Heard::Nothing,
            Event::KeyPress(down) => if self.is_key(down.detail, TYPE) { Heard::Type } else { Heard::Talk },
            Event::ButtonPress(click) => if click.detail == 3 { Heard::RightClick } else { Heard::Click },
            other => self.clipboard(other)?.map_or(Heard::Nothing, Heard::Old),
        })
    }

    pub fn taken(&self) -> Option<Instant> {
        self.taken
    }

    /// Gives back what went wrong.
    pub fn grab_shortcuts(&self) -> Vec<Broken> {
        [(TALK, TALK_KEYS), (TYPE, TYPE_KEYS)].into_iter().filter_map(|(key, name)| self.grab_shortcut(key, name).err()).collect()
    }

    /// Super+Alt and a key, on X11 desktops. On Wayland the desktop's own shortcut settings do this.
    fn grab_shortcut(&self, symbol: u32, name: &str) -> Result<(), Broken> {
        let key = keycode(&self.conn, symbol)?.ok_or_else(|| format!("no key for {name}"))?;
        for locks in [0u16, 2, 16, 18] {
            self.conn.grab_key(true, self.root, ModMask::from(u16::from(ModMask::M4 | ModMask::M1) | locks), key, GrabMode::ASYNC, GrabMode::ASYNC)?.check()
                .map_err(|_| format!("another program already uses {name}"))?;
        }
        Ok(())
    }

    fn is_key(&self, code: u8, symbol: u32) -> bool {
        matches!(keycode(&self.conn, symbol), Ok(Some(key)) if key == code)
    }

    /// The text that is on the clipboard now, to put it back later. If it is another program's, it comes as an event instead.
    pub fn ask_old(&self) -> Result<Option<String>, Broken> {
        if self.offer.is_none() {
            self.conn.convert_selection(self.clerk, self.names.CLIPBOARD, self.names.UTF8_STRING, self.names.OLD_TEXT, x11rb::CURRENT_TIME)?;
            self.conn.flush()?;
        }
        Ok(self.offer.clone())
    }

    /// Puts text on the clipboard. Both of them, because Shift+Insert pastes one in terminals and the other elsewhere.
    pub fn offer(&mut self, text: String, both: bool) -> Result<(), Broken> {
        self.offer = Some(text);
        self.conn.set_selection_owner(self.clerk, self.names.CLIPBOARD, x11rb::CURRENT_TIME)?;
        if both {
            self.conn.set_selection_owner(self.clerk, u32::from(AtomEnum::PRIMARY), x11rb::CURRENT_TIME)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    /// False once someone copied something else.
    pub fn offering(&self) -> bool {
        self.offer.is_some()
    }

    /// Handles clipboard traffic. Gives back the old clipboard text when it arrives.
    fn clipboard(&mut self, event: &Event) -> Result<Option<String>, Broken> {
        match event {
            Event::SelectionRequest(ask) => {
                let n = &self.names;
                let property = if ask.property == x11rb::NONE { ask.target } else { ask.property };
                let mut given = property;
                if ask.target == n.TARGETS {
                    let kinds = [n.TARGETS, n.UTF8_STRING, n.PLAIN_UTF8, n.PLAIN, n.TEXT];
                    self.conn.change_property32(PropMode::REPLACE, ask.requestor, property, AtomEnum::ATOM, &kinds)?;
                } else if let (Some(text), true) = (&self.offer, [n.UTF8_STRING, n.PLAIN_UTF8, n.PLAIN, n.TEXT].contains(&ask.target)) {
                    let kind = if ask.target == n.TEXT { n.UTF8_STRING } else { ask.target };
                    self.conn.change_property8(PropMode::REPLACE, ask.requestor, property, kind, text.as_bytes())?;
                    self.taken = Some(Instant::now());
                } else {
                    given = x11rb::NONE;
                }
                let answer = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: ask.time, requestor: ask.requestor, selection: ask.selection, target: ask.target, property: given };
                self.conn.send_event(false, ask.requestor, EventMask::NO_EVENT, answer)?;
                self.conn.flush()?;
            }
            Event::SelectionClear(lost) if lost.selection == self.names.CLIPBOARD => self.offer = None,
            Event::SelectionNotify(came) if came.requestor == self.clerk && came.property != x11rb::NONE => {
                let old = self.conn.get_property(true, self.clerk, self.names.OLD_TEXT, AtomEnum::ANY, 0, 1 << 20)?.reply()?;
                // Reading an INCR away tells the sender to start with the pieces: that is how long texts come.
                self.pieces = (old.type_ == self.names.INCR).then(Vec::new);
                self.conn.flush()?;
                if old.type_ == self.names.UTF8_STRING && old.bytes_after == 0 {
                    return Ok(String::from_utf8(old.value).ok());
                }
            }
            Event::PropertyNotify(new) if new.window == self.clerk && new.atom == self.names.OLD_TEXT && new.state == Property::NEW_VALUE && self.pieces.is_some() => {
                let piece = self.conn.get_property(true, self.clerk, self.names.OLD_TEXT, AtomEnum::ANY, 0, 1 << 20)?.reply()?;
                self.conn.flush()?;
                if piece.value.is_empty() {
                    // The end. An empty property right after the INCR itself was read is only its echo.
                    if piece.type_ != x11rb::NONE {
                        return Ok(self.pieces.take().and_then(|all| String::from_utf8(all).ok()));
                    }
                } else if let Some(all) = &mut self.pieces {
                    all.extend(piece.value);
                    if all.len() > 1 << 24 {
                        self.pieces = None;
                    }
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

pub fn keycode(conn: &RustConnection, symbol: u32) -> Result<Option<u8>, Broken> {
    let (low, high) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let map = conn.get_keyboard_mapping(low, high - low + 1)?.reply()?;
    Ok(map.keysyms.chunks(map.keysyms_per_keycode.max(1) as usize).position(|row| row.contains(&symbol)).map(|i| low + i as u8))
}

/// The desktop's text size, as the X server knows it.
fn dpi(conn: &RustConnection, root: Window32) -> Option<f32> {
    let found = conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16).ok()?.reply().ok()?;
    String::from_utf8_lossy(&found.value).lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    struct Screen(Child);
    impl Drop for Screen {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// On a hidden screen of its own. Without Xvfb there is nothing to test on.
    #[test]
    fn knows_when_the_text_was_taken() {
        let Ok(mut xvfb) = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", "640x480x24"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
            eprintln!("skipped: Xvfb is not installed");
            return;
        };
        let mut number = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(xvfb.stdout.take().unwrap()), &mut number).unwrap();
        let _screen = Screen(xvfb);
        let display = format!(":{}", number.trim());
        let mut window = Window::open_on(Some(&display), |_| (10, 10)).unwrap();
        let (app, at) = RustConnection::connect(Some(&display)).unwrap();
        let (me, root) = (app.generate_id().unwrap(), app.setup().roots[at].root);
        app.create_window(0, me, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).unwrap();
        let names = Names::new(&app).unwrap().reply().unwrap();
        let ask = |window: &mut Window, target: u32| {
            app.convert_selection(me, names.CLIPBOARD, target, names.OLD_TEXT, x11rb::CURRENT_TIME).unwrap();
            app.flush().unwrap();
            for _ in 0..200 {
                while let Some(event) = window.conn.poll_for_event().unwrap() {
                    window.clipboard(&event).unwrap();
                }
                if let Some(Event::SelectionNotify(_)) = app.poll_for_event().unwrap() {
                    return app.get_property(true, me, names.OLD_TEXT, AtomEnum::ANY, 0, 1000).unwrap().reply().unwrap().value;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no answer");
        };
        window.offer("আমি meeting-এ".into(), true).unwrap();
        // Asking which kinds of text there are is not taking it.
        ask(&mut window, names.TARGETS);
        assert_eq!(window.taken, None);
        assert_eq!(ask(&mut window, names.UTF8_STRING), "আমি meeting-এ".as_bytes());
        assert!(window.taken.is_some() && window.offering());
        // Someone else copies something.
        app.set_selection_owner(me, names.CLIPBOARD, x11rb::CURRENT_TIME).unwrap().check().unwrap();
        for _ in 0..200 {
            while let Some(event) = window.conn.poll_for_event().unwrap() {
                window.clipboard(&event).unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!window.offering());
    }
}
