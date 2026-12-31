//! Kotha: press a shortcut, speak Bengali and English, and the text lands in the app you are using.
mod ears;
mod hands;
mod ink;
mod sand;
mod setup;
mod typist;
mod window;
mod words;

use ears::Ears;
use sand::{Mood, Sand};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use window::{Broken, Window};
use x11rb::connection::Connection;
use x11rb::protocol::Event;

enum News {
    Toggle,
    Cancel,
    Quit,
    /// Put the last text back on the clipboard, and answer how that went.
    Last(UnixStream),
    /// Finish by typing instead of pasting, or type the last text if nothing is being said.
    Type,
    X(Event),
    /// The words so far, finished ones and guesses, and which recording they belong to.
    Live(u32, String, String),
    Text(Result<String, String>),
    /// When the paste keys went down.
    Pasted(Result<Instant, String>),
    /// The text was typed, or why not.
    Typed(Result<(), String>),
}

/// What to do with the dictated text on the clipboard, once the paste keys were pressed.
#[derive(Debug, PartialEq)]
enum After {
    Wait,
    /// An app took the text: put back what the user had copied before.
    GiveBack,
    /// No app took it, so the paste did not work: the clipboard is the only place where the user can still find the text.
    Leave,
}

fn after(pressed: Instant, taken: Option<Instant>, now: Instant) -> After {
    // Clipboard managers look at once, before the keys are pressed: that does not count.
    match taken.filter(|t| *t >= pressed) {
        // Some apps ask more than once.
        Some(t) if now >= (pressed + Duration::from_millis(900)).max(t + Duration::from_millis(300)) => After::GiveBack,
        // A busy app may need a while.
        None if now >= pressed + Duration::from_secs(5) => After::Leave,
        _ => After::Wait,
    }
}

/// X's numbers for the keys that go with Super+Alt.
const TALK: u32 = 0x20;
const TYPE: u32 = 0x74;

const HELP: &str = "Kotha: speak Bengali and English, and the text lands in the app you are using.

  kotha setup         once: adds the shortcuts, and asks for permission to paste
  kotha toggle        start listening, or stop and paste (what the shortcut runs)
  kotha cancel        stop without pasting
  kotha type          the same as toggle, but types the text, for boxes that refuse a paste (Super+Alt+T);
                      when it is not listening, it types the last text again
  kotha last          put the last text on the clipboard again, if it did not land where you wanted
  kotha run           keep running in the background, ready to listen
  kotha quit          stop the background program
  kotha hear FILE     print the text of a sound file (raw 16 kHz mono 32-bit float)
  kotha demo          show the sand, without the microphone

Click the sand to finish, right-click it to cancel.
Your own corrections go in ~/.config/kotha/words.txt, one per line:  ডোনিস্টার = Tony Stark
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("run") => run(false),
        Some("demo") => run(true),
        Some("toggle") => tell("toggle", true),
        Some("type") => tell("type", true),
        Some("cancel") => tell("cancel", false),
        Some("last") => last(),
        Some("quit") => tell("quit", false),
        Some("setup") => setup::setup(),
        Some("hear") if args.len() == 2 => hear(&args[1]),
        Some("write") if args.len() == 2 => typist::write(&args[1]),
        Some("live") if args.len() == 2 => live(&args[1]),
        Some("frame") if args.len() >= 3 => frame(&args[1], &args[2], args.get(3).map(String::as_str)),
        _ => {
            print!("{HELP}");
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kotha: {e}");
            ExitCode::FAILURE
        }
    }
}

fn socket() -> PathBuf {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    // One per display, so that a test on another display does not talk to the real one.
    let display: String = std::env::var("DISPLAY").unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).collect();
    folder.join(format!("kotha{display}.sock"))
}

pub fn words_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("kotha/words.txt"))
}

/// Passes a word to the background program, starting it first if needed.
fn tell(what: &str, start: bool) -> Result<(), Broken> {
    let mut begun = false;
    for _ in 0..100 {
        if let Ok(mut there) = UnixStream::connect(socket()) {
            writeln!(there, "{what}")?;
            return Ok(());
        }
        if !start {
            return Err("it is not running".into());
        }
        if !begun {
            begun = true;
            use std::os::unix::process::CommandExt;
            Command::new(std::env::current_exe()?).arg("run").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()?;
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err("the background program did not start; try `kotha run` to see why".into())
}

/// The text itself stays inside the background program's memory, so ask it.
fn last() -> Result<(), Broken> {
    let mut there = UnixStream::connect(socket()).map_err(|_| "it is not running, so it remembers no text")?;
    there.set_read_timeout(Some(Duration::from_secs(5)))?;
    writeln!(there, "last")?;
    let mut answer = String::new();
    BufReader::new(there).read_line(&mut answer)?;
    match answer.trim() {
        "ok" => println!("Your last text is on the clipboard. Paste it with Ctrl+V."),
        "none" => return Err("nothing has been dictated since it started".into()),
        _ => return Err("the background program is an older version; run `kotha quit` and try again after your next text".into()),
    }
    Ok(())
}

fn hear(file: &str) -> Result<(), Broken> {
    let sound: Vec<f32> = std::fs::read(file)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let listener = words::Listener::load(&words::model_folder().ok_or("the speech model is missing")?)?;
    let begun = Instant::now();
    println!("{}", words::tidy(&listener.hear(&sound)?, &my_words()));
    eprintln!("{:.1} s of sound in {:.2} s", sound.len() as f32 / ears::RATE as f32, begun.elapsed().as_secs_f32());
    Ok(())
}

/// Shows what appears on the screen while speaking, from a file, and how long the work takes.
fn live(file: &str) -> Result<(), Broken> {
    let sound: Vec<f32> = std::fs::read(file)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let listener = words::Listener::load(&words::model_folder().ok_or("the speech model is missing")?)?;
    let mut live = listener.live()?;
    let (mut all, mut worst) = (Duration::ZERO, Duration::ZERO);
    for (i, piece) in sound.chunks(ears::RATE / 10).enumerate() {
        let begun = Instant::now();
        let changed = live.push(piece);
        (all, worst) = (all + begun.elapsed(), worst.max(begun.elapsed()));
        if changed {
            println!("{:5.1} s  {} | {}", (i + 1) as f32 / 10.0, live.sure, live.guess);
        }
    }
    eprintln!("{:.1} s of sound: {:.2} s of work, at most {:.2} s at once", sound.len() as f32 / ears::RATE as f32, all.as_secs_f32(), worst.as_secs_f32());
    Ok(())
}

fn my_words() -> Vec<(String, String)> {
    words::corrections(&words_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default())
}

/// Draws one moment to a PAM picture, to look at the sand without a screen: `kotha frame listening:2.5:0.7 out.pam`.
fn frame(moment: &str, file: &str, words: Option<&str>) -> Result<(), Broken> {
    let parts: Vec<&str> = moment.split(':').collect();
    let [mood, seconds, voice] = parts[..] else { return Err("mood:seconds:voice".into()) };
    let mut sand = Sand::new(2.0);
    if let Some(words) = words {
        sand.write(&ink::Ink::load(), "", words);
    }
    for _ in 0..120 {
        sand.step(1.0 / 60.0, voice.parse()?);
    }
    sand.set(match mood { "thinking" => Mood::Thinking, "done" => Mood::Done, "sorry" => Mood::Sorry, _ => Mood::Listening });
    for _ in 0..(seconds.parse::<f32>()? * 60.0) as usize {
        sand.step(1.0 / 60.0, voice.parse()?);
    }
    let mut out = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", sand.width, sand.height).into_bytes();
    for p in sand.draw().chunks_exact(4) {
        let full = |c: u8| (c as u32 * 255 / p[3].max(1) as u32).min(255) as u8;
        out.extend([full(p[2]), full(p[1]), full(p[0]), p[3]]);
    }
    std::fs::write(file, out)?;
    Ok(())
}

/// The background program: one loop that owns the window, and threads for everything that waits.
fn run(demo: bool) -> Result<(), Broken> {
    let (tell, news) = channel::<News>();
    if !demo {
        if UnixStream::connect(socket()).is_ok() {
            return Err("it is already running".into());
        }
        let _ = std::fs::remove_file(socket());
        listen(UnixListener::bind(socket())?, tell.clone());
    }
    let mut window = Window::open(|s| ((sand::WIDTH * s) as usize, ((sand::ABOVE + sand::HEIGHT) * s) as usize))?;
    if !demo && !hands::wayland() {
        for (key, name) in [(TALK, "Super+Alt+Space"), (TYPE, "Super+Alt+T")] {
            if let Err(e) = window.grab_shortcut(key, name) {
                eprintln!("kotha: {e}");
            }
        }
    }
    let (conn, x) = (window.conn.clone(), tell.clone());
    thread::spawn(move || while let Ok(event) = conn.wait_for_event() {
        if x.send(News::X(event)).is_err() {
            break;
        }
    });
    let (work, jobs) = channel::<Ears>();
    let back = tell.clone();
    let mut brain: Option<Arc<words::Listener>> = None;
    let ink = ink::Ink::load();
    if !demo {
        let listener = Arc::new(words::Listener::load(&words::model_folder().ok_or("the speech model is missing")?)?);
        brain = Some(listener.clone());
        thread::spawn(move || for ears in jobs {
            let sound = ears.close();
            let text = if sound.is_empty() { Err("the microphone gave no sound".to_string()) } else { listener.hear(&sound).map(|t| words::tidy(&t, &my_words())) };
            let _ = back.send(News::Text(text));
        });
    }

    let mut sand: Option<(Sand, Instant)> = None;
    let mut ears: Option<Ears> = None;
    let mut recording = 0u32;
    let mut waiting = false;
    let mut typing = false;
    // True while keys are being pressed, or the desktop is still asking for permission: never ask twice at once.
    let mut pasting = false;
    let mut old: Option<String> = None;
    // When the paste keys went down, while we wait to see if an app takes the text.
    let mut pressed: Option<Instant> = None;
    // For `kotha last`. Only ever in memory.
    let mut last: Option<String> = None;
    let mut released = 0u32;
    let begun = Instant::now();
    if demo {
        window.show()?;
        sand = Some((Sand::new(window.scale), Instant::now()));
    }
    loop {
        let next = if sand.is_some() || pressed.is_some() {
            match news.recv_timeout(Duration::from_millis(if sand.is_some() { 14 } else { 60 })) {
                Ok(n) => Some(n),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return Ok(()),
            }
        } else {
            Some(news.recv()?)
        };
        // Many events may have piled up during one frame.
        for item in next.into_iter().chain(std::iter::from_fn(|| news.try_recv().ok())) {
            let type_key = matches!(&item, News::X(Event::KeyPress(down)) if window.is_key(down.detail, TYPE));
            let mut act = |what: News| -> Result<bool, Broken> {
                match what {
                    News::Quit => return Ok(false),
                    News::Type if ears.is_none() && !waiting => {
                        if let Some(text) = last.clone().filter(|_| !std::mem::replace(&mut pasting, true)) { by_keys(text, tell.clone()) }
                    }
                    News::Type if waiting => typing = true,
                    News::Toggle | News::Type if ears.is_some() => {
                        typing = matches!(what, News::Type);
                        work.send(ears.take().unwrap())?;
                        waiting = true;
                        if let Some((s, _)) = &mut sand { s.set(Mood::Thinking) }
                    }
                    News::Toggle if !waiting && !demo => {
                        if pressed.take().is_some_and(|p| window.taken >= Some(p)) && window.offering() {
                            if let Some(text) = old.take() { window.offer(text, false)? }
                        }
                        let new = Ears::open();
                        recording += 1;
                        if let Some(listener) = brain.clone() {
                            follow(listener, new.tap(), recording, tell.clone());
                        }
                        ears = Some(new);
                        old = window.ask_old()?;
                        let new = Sand::new(window.scale);
                        window.clickable(true, new.empty())?;
                        window.show()?;
                        sand = Some((new, Instant::now()));
                    }
                    News::Toggle | News::Type => {}
                    News::Live(which, sure, guess) if which == recording && (ears.is_some() || waiting) => {
                        if let Some((s, _)) = &mut sand {
                            s.write(&ink, &sure, &guess);
                            window.clickable(true, s.empty())?;
                        }
                    }
                    News::Live(..) => {}
                    News::Cancel => {
                        ears = None;
                        waiting = false;
                        if let Some((s, _)) = &mut sand { s.set(Mood::Done) }
                    }
                    News::Text(found) if waiting => {
                        waiting = false;
                        window.clickable(false, 0)?;
                        let mood = match found {
                            Ok(text) if !text.is_empty() => {
                                last = Some(text.clone());
                                if let Some((s, _)) = &mut sand { s.write(&ink, &text, "") }
                                if typing {
                                    if !std::mem::replace(&mut pasting, true) { by_keys(text, tell.clone()) }
                                } else {
                                    // The space is for the next sentence.
                                    window.offer(text + " ", true)?;
                                    let back = tell.clone();
                                    if !std::mem::replace(&mut pasting, true) { thread::spawn(move || {
                                        // Lets the desktop notice the new clipboard first.
                                        thread::sleep(Duration::from_millis(60));
                                        let _ = back.send(News::Pasted(hands::paste().map_err(|e| e.to_string())));
                                    }); }
                                }
                                Mood::Done
                            }
                            Ok(_) => Mood::Sorry,
                            Err(e) => {
                                eprintln!("kotha: {e}");
                                Mood::Sorry
                            }
                        };
                        if let Some((s, _)) = &mut sand { s.set(mood) }
                    }
                    News::Text(_) => {}
                    News::Last(mut asker) => {
                        let answer = if let Some(text) = &last {
                            // Also as the "old" text, so that a paste still going on puts this one back.
                            old = Some(text.clone());
                            window.offer(text.clone(), true)?;
                            "ok"
                        } else {
                            "none"
                        };
                        let _ = writeln!(asker, "{answer}");
                    }
                    // If pasting failed, the text stays on the clipboard.
                    News::Pasted(Ok(when)) => {
                        pasting = false;
                        pressed = Some(when);
                    }
                    News::Pasted(Err(e)) => {
                        pasting = false;
                        old = None;
                        eprintln!("kotha: {e}; the text is on the clipboard");
                    }
                    News::Typed(Ok(())) => pasting = false,
                    News::Typed(Err(e)) => {
                        pasting = false;
                        if let Some(text) = &last { window.offer(text.clone(), true)? }
                        eprintln!("kotha: {e}; the text is on the clipboard");
                    }
                    News::X(_) => {}
                }
                Ok(true)
            };
            let go_on = match item {
                // A key held down repeats as a release and a press at the same instant: only the first press counts.
                News::X(Event::KeyRelease(up)) => {
                    released = up.time;
                    true
                }
                News::X(Event::KeyPress(down)) if down.time.wrapping_sub(released) < 3 => true,
                News::X(Event::KeyPress(_)) => act(if type_key { News::Type } else { News::Toggle })?,
                News::X(Event::ButtonPress(_)) if demo => false,
                News::X(Event::ButtonPress(click)) => act(if click.detail == 3 { News::Cancel } else { News::Toggle })?,
                News::X(event) => {
                    if let Some(text) = window.clipboard(&event)? {
                        old = Some(text);
                    }
                    true
                }
                other => act(other)?,
            };
            if !go_on {
                let _ = std::fs::remove_file(socket());
                return Ok(());
            }
        }
        match pressed.map_or(After::Wait, |p| after(p, window.taken, Instant::now())) {
            After::Wait => {}
            After::GiveBack => {
                pressed = None;
                // Not if the user has copied something new meanwhile.
                if let Some(text) = old.take().filter(|_| window.offering()) {
                    window.offer(text, false)?;
                }
            }
            After::Leave => {
                pressed = None;
                old = None;
                eprintln!("kotha: no app took the text; it is still on the clipboard");
            }
        }
        if let Some((s, last)) = &mut sand {
            let voice = if demo {
                let t = begun.elapsed().as_secs_f32();
                s.set(if t % 12.0 < 8.0 { Mood::Listening } else { Mood::Thinking });
                ((t * 1.7).sin() * 0.5 + (t * 5.3).sin() * 0.3 + 0.3).clamp(0.0, 1.0)
            } else {
                ears.as_ref().map_or(0.0, Ears::level)
            };
            s.step(last.elapsed().as_secs_f32(), voice);
            *last = Instant::now();
            window.paint(s.draw())?;
            if s.gone() {
                window.hide()?;
                sand = None;
            }
        }
    }
}

/// Types in a thread of its own: it takes a while, and the sand should not stand still.
fn by_keys(text: String, tell: Sender<News>) {
    // The space is for the next sentence.
    thread::spawn(move || tell.send(News::Typed(typist::write(&(text + " ")).map_err(|e| e.to_string()))));
}

/// Recognizes while the user is still speaking, for the screen only. The pasted text comes from a more careful pass at the end.
fn follow(listener: Arc<words::Listener>, mut tap: ears::Tap, recording: u32, tell: Sender<News>) {
    thread::spawn(move || {
        let mine = my_words();
        let Ok(mut live) = listener.live() else { return };
        while let Some(sound) = tap.next() {
            // In short stretches, so that the final pass never waits long.
            for piece in sound.chunks(ears::RATE / 5) {
                if tap.over() {
                    return;
                }
                if live.push(piece) {
                    // The full stop at the end of a guess jumps along with every word.
                    let guess = words::tidy(&live.guess, &mine);
                    let guess = guess.trim_end_matches(['।', '.', '?', '!', ',']).to_string();
                    if tell.send(News::Live(recording, words::tidy(&live.sure, &mine), guess)).is_err() {
                        return;
                    }
                }
            }
        }
    });
}

fn listen(door: UnixListener, tell: Sender<News>) {
    thread::spawn(move || for visitor in door.incoming().flatten() {
        let mut line = String::new();
        let _ = visitor.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = BufReader::new(&visitor).read_line(&mut line);
        let news = match line.trim() {
            "toggle" => News::Toggle,
            "type" => News::Type,
            "cancel" => News::Cancel,
            "quit" => News::Quit,
            "last" => News::Last(visitor),
            _ => continue,
        };
        if tell.send(news).is_err() {
            break;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_clipboard_comes_back_only_after_the_text_was_taken() {
        let (pressed, ms) = (Instant::now() + Duration::from_secs(9), Duration::from_millis);
        // Nobody took it: it stays.
        assert_eq!(after(pressed, None, pressed + ms(4900)), After::Wait);
        assert_eq!(after(pressed, None, pressed + ms(5000)), After::Leave);
        // A clipboard manager looked before the keys: that is not a paste.
        assert_eq!(after(pressed, Some(pressed - ms(40)), pressed + ms(5000)), After::Leave);
        // Taken at once, and taken late by a busy app.
        assert_eq!(after(pressed, Some(pressed + ms(5)), pressed + ms(800)), After::Wait);
        assert_eq!(after(pressed, Some(pressed + ms(5)), pressed + ms(900)), After::GiveBack);
        assert_eq!(after(pressed, Some(pressed + ms(3000)), pressed + ms(3200)), After::Wait);
        assert_eq!(after(pressed, Some(pressed + ms(3000)), pressed + ms(3300)), After::GiveBack);
    }
}
