//! The floating window, the clipboard and the shortcuts on a Mac. All of them belong to the main thread, so the system's own loop
//! runs there and ours runs beside it; every method here crosses over.
use crate::hands::key_for;
use dispatch2::run_on_main;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_core_foundation::{kCFRunLoopCommonModes, CFData, CFMachPort, CFRunLoop, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_foundation::*;
use objc2_quartz_core::{kCAGravityBottom, CALayer, CATransaction};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut, NonNull};
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub type Broken = Box<dyn std::error::Error + Send + Sync>;

pub const TALK_KEYS: &str = "The microphone key (F5), or Control+Shift+Space,";
pub const TYPE_KEYS: &str = "Control+Shift+T";
pub const PASTE_KEYS: &str = "Cmd+V";

/// What an event from the screen means for us.
#[derive(Clone)]
#[allow(dead_code)] // The old clipboard text never comes late here.
pub enum Heard {
    Nothing,
    Talk,
    Type,
    Click,
    RightClick,
    /// The clipboard text from before.
    Old(String),
}
pub type Event = Heard;

type Send_ = Box<dyn Fn(Event) -> bool + Send>;
static WATCHER: Mutex<Option<Send_>> = Mutex::new(None);

fn tell(event: Event) {
    if let Some(send) = &*WATCHER.lock().unwrap() {
        send(event);
    }
}

/// Runs the program beside the system's loop, and leaves when it is done.
pub fn host(work: impl FnOnce() -> Result<(), Broken> + Send + 'static) -> Result<(), Broken> {
    let main = MainThreadMarker::new().ok_or("not on the main thread")?;
    let app = NSApplication::sharedApplication(main);
    // No Dock icon and no menu.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    std::thread::spawn(move || {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        std::process::exit(match done {
            Ok(Ok(())) => 0,
            Ok(Err(e)) => {
                eprintln!("kotha: {e}");
                1
            }
            Err(_) => 101,
        });
    });
    app.run();
    Ok(())
}

define_class!(
    /// What is inside the window: only there for the clicks.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "KothaGlass"]
    struct Glass;

    impl Glass {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            // Ctrl and a click is the Mac's other right click.
            tell(if event.modifierFlags().contains(NSEventModifierFlags::Control) { Event::RightClick } else { Event::Click });
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            tell(Event::RightClick);
        }
    }
);

struct Offer {
    text: String,
    taken: Arc<Mutex<Option<Instant>>>,
}

define_class!(
    /// Hands the text over only when an app asks for it, which is how we know that the paste worked.
    #[unsafe(super(NSObject))]
    #[name = "KothaClerk"]
    #[ivars = Offer]
    struct Clerk;

    unsafe impl NSObjectProtocol for Clerk {}

    unsafe impl NSPasteboardItemDataProvider for Clerk {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSPasteboardType) {
            item.setString_forType(&NSString::from_str(&self.ivars().text), kind);
            *self.ivars().taken.lock().unwrap() = Some(Instant::now());
        }
    }
);

struct Desk {
    panel: Retained<NSPanel>,
    layer: Retained<CALayer>,
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
    /// The newest offer: the clipboard does not keep it alive for us.
    static CLERK: RefCell<Option<Retained<Clerk>>> = const { RefCell::new(None) };
    static HOTKEYS: Cell<bool> = const { Cell::new(false) };
}

fn desk<R: Send>(work: impl FnOnce(&Desk) -> R + Send) -> R {
    run_on_main(|_| DESK.with_borrow(|desk| work(desk.as_ref().expect("the window is open"))))
}

pub struct Window {
    width: usize,
    height: usize,
    pub scale: f32,
    offer: Option<String>,
    /// Which change of the clipboard was ours.
    ours: isize,
    taken: Arc<Mutex<Option<Instant>>>,
}

impl Window {
    pub fn open(size: impl Fn(f32) -> (usize, usize)) -> Result<Self, Broken> {
        // As on every Retina screen. Others show it at half the size, which the system does well.
        let scale = 2.0;
        let (width, height) = size(scale);
        run_on_main(|main| {
            let frame = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64 / scale as f64, height as f64 / scale as f64));
            let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(main), frame, style, NSBackingStoreType::Buffered, false);
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setTitle(&NSString::from_str("Kotha"));
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(false);
            panel.setHidesOnDeactivate(false);
            panel.setLevel(NSStatusWindowLevel);
            // On whichever desktop the user is, also above an app that fills the screen.
            panel.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);
            let glass: Retained<Glass> = unsafe { msg_send![Glass::alloc(main), initWithFrame: frame] };
            let layer = CALayer::new();
            layer.setContentsScale(scale as f64);
            // The picture stands on the lower edge, so a lower window shows only the glass.
            layer.setContentsGravity(unsafe { kCAGravityBottom });
            layer.setMasksToBounds(true);
            glass.setLayer(Some(&layer));
            glass.setWantsLayer(true);
            panel.setContentView(Some(&glass));
            DESK.set(Some(Desk { panel, layer }));
        });
        Ok(Window { width, height, scale, offer: None, ours: -1, taken: Arc::default() })
    }

    /// Shows the window near the bottom of the screen that the pointer is on, without taking the focus.
    pub fn show(&self) -> Result<(), Broken> {
        run_on_main(|main| {
            let at = NSEvent::mouseLocation();
            let on = |s: &Retained<NSScreen>| {
                let f = s.frame();
                (f.origin.x..f.origin.x + f.size.width).contains(&at.x) && (f.origin.y..=f.origin.y + f.size.height).contains(&at.y)
            };
            // Without the Dock.
            let Some(room) = NSScreen::screens(main).iter().find(on).or_else(|| NSScreen::mainScreen(main)).map(|s| s.visibleFrame()) else { return };
            DESK.with_borrow(|desk| if let Some(desk) = desk {
                let wide = desk.panel.frame().size.width;
                desk.panel.setFrameOrigin(CGPoint::new(room.origin.x + ((room.size.width - wide) / 2.0).round(), room.origin.y + 24.0));
                desk.panel.orderFrontRegardless();
            });
        });
        Ok(())
    }

    pub fn hide(&self) -> Result<(), Broken> {
        desk(|d| d.panel.orderOut(None));
        Ok(())
    }

    /// While the sand falls away, clicks go to whatever is underneath.
    /// Otherwise they count from the row `top`, where the glass begins: above it there is no window.
    pub fn clickable(&self, yes: bool, top: usize) -> Result<(), Broken> {
        let high = (self.height - top) as f64 / self.scale as f64;
        desk(|d| {
            d.panel.setIgnoresMouseEvents(!yes);
            let mut frame = d.panel.frame();
            if frame.size.height != high {
                frame.size.height = high;
                d.panel.setFrame_display(frame, true);
            }
        });
        Ok(())
    }

    pub fn paint(&self, pixels: &[u8]) -> Result<(), Broken> {
        let (width, height) = (self.width, self.height);
        desk(|d| {
            let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
            let source = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(pixels)));
            // Blue, green, red, alpha, as the sand draws them.
            let order = CGBitmapInfo(CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0);
            let image = unsafe { CGImage::new(width, height, 8, 32, width * 4, space.as_deref(), order, source.as_deref(), null(), false, CGColorRenderingIntent::RenderingIntentDefault) };
            let Some(image) = image else { return };
            CATransaction::begin();
            // Otherwise each picture would fade into the next.
            CATransaction::setDisableActions(true);
            unsafe { d.layer.setContents(Some(image.as_ref())) };
            CATransaction::commit();
        });
        Ok(())
    }

    pub fn watch(&self, send: impl Fn(Event) -> bool + Send + 'static) {
        *WATCHER.lock().unwrap() = Some(Box::new(send));
    }

    pub fn understand(&mut self, event: &Event) -> Result<Heard, Broken> {
        Ok(event.clone())
    }

    /// Gives back what went wrong.
    pub fn grab_shortcuts(&self) -> Vec<Broken> {
        // Without the permission the key still works, but Apple's Dictation opens as well. Once we get it, we start anew.
        let mine = take_microphone_key();
        let t = key_for('t', false).unwrap_or(17);
        run_on_main(|_| unsafe {
            let target = GetEventDispatcherTarget();
            if !HOTKEYS.replace(true) {
                let kind = EventKind { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
                InstallEventHandler(target, shortcut, 1, &kind, null_mut(), null_mut());
            }
            const CONTROL_SHIFT: u32 = 0x1000 | 0x200;
            [(TALK, MICROPHONE, 0, "the microphone key"), (TALK, 49, CONTROL_SHIFT, "Control+Shift+Space"), (TYPE, t, CONTROL_SHIFT, TYPE_KEYS)].into_iter().filter(|(_, key, ..)| !(mine && *key == MICROPHONE)).filter_map(|(id, key, with, name)| {
                let mut made = null_mut();
                let done = RegisterEventHotKey(key as u32, with, HotKey { owner: u32::from_be_bytes(*b"koth"), id }, target, 0, &mut made);
                (done != 0).then(|| Broken::from(format!("another program already uses {name}")))
            }).collect()
        })
    }

    /// The text that is on the clipboard now, to put it back later.
    pub fn ask_old(&self) -> Result<Option<String>, Broken> {
        if self.offering() {
            return Ok(self.offer.clone());
        }
        Ok(run_on_main(|_| NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string())))
    }

    /// Puts text on the clipboard. Dictated text goes to `both` clipboards on Linux. Here there is one, and we watch who takes it.
    /// Other text is simply put there, so that it stays when we leave.
    pub fn offer(&mut self, text: String, both: bool) -> Result<(), Broken> {
        self.offer = Some(text.clone());
        let taken = self.taken.clone();
        self.ours = run_on_main(|_| {
            let clerk = Clerk::alloc().set_ivars(Offer { text, taken });
            let clerk: Retained<Clerk> = unsafe { msg_send![super(clerk), init] };
            let item = NSPasteboardItem::new();
            let kind = unsafe { NSPasteboardTypeString };
            if both {
                item.setDataProvider_forTypes(ProtocolObject::from_ref(&*clerk), &NSArray::from_slice(&[kind]));
            } else {
                item.setString_forType(&NSString::from_str(&clerk.ivars().text), kind);
            }
            // Clipboard managers know these marks (nspasteboard.org) and keep no copy. The text may be a password from before.
            for mark in ["org.nspasteboard.TransientType", "org.nspasteboard.ConcealedType"] {
                item.setString_forType(&NSString::from_str(""), &NSString::from_str(mark));
            }
            let board = NSPasteboard::generalPasteboard();
            // Otherwise the system would offer the text to the user's iPhone too.
            board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
            board.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::from_retained(item)]));
            CLERK.set(Some(clerk));
            board.changeCount()
        });
        Ok(())
    }

    /// Leaves the offered text behind for after we are gone.
    pub fn leave(&mut self) -> Result<(), Broken> {
        match self.offer.clone().filter(|_| self.offering()) {
            Some(text) => self.offer(text, false),
            None => Ok(()),
        }
    }

    /// False once someone copied something else.
    pub fn offering(&self) -> bool {
        self.offer.is_some() && run_on_main(|_| NSPasteboard::generalPasteboard().changeCount()) == self.ours
    }

    /// When an app last took the text.
    pub fn taken(&self) -> Option<Instant> {
        *self.taken.lock().unwrap()
    }
}

/// The key with the microphone on it has a number of its own. F5 itself, with fn, stays with the apps.
const MICROPHONE: u16 = 176;

/// Catches the microphone key before Apple's Dictation sees it. For that the system shows us every key press; we compare its number
/// and pass it on, nothing else. It ends with the program. False if we may not.
fn take_microphone_key() -> bool {
    if !crate::hands::allowed(false) {
        return false;
    }
    let (done, made) = std::sync::mpsc::channel();
    // In a thread of its own, so that typing never waits for our drawing.
    std::thread::spawn(move || {
        let kinds = 1 << CGEventType::KeyDown.0 | 1 << CGEventType::KeyUp.0;
        let tap = unsafe { CGEvent::tap_create(CGEventTapLocation::HIDEventTap, CGEventTapPlacement::HeadInsertEventTap, CGEventTapOptions::Default, kinds, Some(key_came), null_mut()) };
        let source = tap.as_deref().and_then(|tap| CFMachPort::new_run_loop_source(None, Some(tap), 0));
        let (Some(tap), Some(source), Some(here)) = (tap, source, CFRunLoop::current()) else {
            let _ = done.send(false);
            return;
        };
        TAP.store((&raw const *tap).cast_mut(), Relaxed);
        here.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        let _ = done.send(true);
        CFRunLoop::run();
    });
    made.recv().unwrap_or(false)
}

static TAP: AtomicPtr<CFMachPort> = AtomicPtr::new(null_mut());

unsafe extern "C-unwind" fn key_came(_: CGEventTapProxy, kind: CGEventType, event: NonNull<CGEvent>, _: *mut c_void) -> *mut CGEvent {
    if kind == CGEventType::TapDisabledByTimeout || kind == CGEventType::TapDisabledByUserInput {
        // The system lets go of a program that was slow once.
        if let Some(tap) = unsafe { TAP.load(Relaxed).as_ref() } {
            CGEvent::tap_enable(tap, true);
        }
        return event.as_ptr();
    }
    let key = unsafe { event.as_ref() };
    if CGEvent::integer_value_field(Some(key), CGEventField::KeyboardEventKeycode) != MICROPHONE as i64 {
        return event.as_ptr();
    }
    if kind == CGEventType::KeyDown && CGEvent::integer_value_field(Some(key), CGEventField::KeyboardEventAutorepeat) == 0 {
        tell(Event::Talk);
    }
    null_mut()
}

// The other shortcuts: an old part of the system, but still the only one that needs no permission.
const TALK: u32 = 1;
const TYPE: u32 = 2;

#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}
#[repr(C)]
struct HotKey {
    owner: u32,
    id: u32,
}
type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetEventDispatcherTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: Handler, count: usize, kinds: *const EventKind, user: *mut c_void, made: *mut *mut c_void) -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: HotKey, target: *mut c_void, options: u32, made: *mut *mut c_void) -> i32;
    fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, real_kind: *mut u32, room: usize, size: *mut usize, out: *mut c_void) -> i32;
}

extern "C" fn shortcut(_: *mut c_void, event: *mut c_void, _: *mut c_void) -> i32 {
    let mut pressed = HotKey { owner: 0, id: 0 };
    unsafe { GetEventParameter(event, u32::from_be_bytes(*b"----"), u32::from_be_bytes(*b"hkid"), null_mut(), size_of::<HotKey>(), null_mut(), (&raw mut pressed).cast()) };
    match pressed.id {
        TALK => tell(Event::Talk),
        TYPE => tell(Event::Type),
        _ => {}
    }
    0
}
