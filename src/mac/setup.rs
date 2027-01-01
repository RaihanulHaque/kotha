//! `kotha setup` on a Mac: the two permissions, and starting at login. The shortcuts need no setting up.
//! The Mac gives permissions to an app, not to a command, so everything that needs one happens in Kotha.app.
use crate::window::{Broken, TALK_KEYS, TYPE_KEYS};
use crate::{hands, mic};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const NAME: &str = "app.kotha.Kotha";

/// The Kotha.app that we are in, if any: three folders above the program.
fn bundle() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?.canonicalize().ok()?;
    me.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// The system itself starts what the user opens. A terminal would be our parent otherwise.
pub fn opened_as_app() -> bool {
    std::os::unix::process::parent_id() == 1 && bundle().is_some()
}

/// Starts the background program. Through the system, because a program that a terminal starts would use the terminal's permissions.
pub fn launch() -> Result<(), Broken> {
    let mut start = match bundle() {
        Some(app) => {
            let mut open = Command::new("/usr/bin/open");
            open.arg("-g").arg(app).args(["--args", "run"]);
            open
        }
        None => {
            use std::os::unix::process::CommandExt;
            let mut me = Command::new(std::env::current_exe()?);
            me.arg("run").process_group(0);
            me
        }
    };
    start.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// Both of the system's questions, if they are still open.
pub fn ask_permissions() {
    mic::ask();
    hands::allowed(true);
}

/// For `kotha may-press`, see below.
pub fn may_press() -> Result<(), Broken> {
    if hands::allowed(false) { Ok(()) } else { Err(hands::not_allowed()) }
}

/// The system tells a program only once, at its start, whether it may press keys. So while we may not, now and then a new one
/// asks for us, and `send` is called when its answer is yes: time to start again.
pub fn watch_permission(send: impl Fn() + Send + 'static) {
    if bundle().is_none() || hands::allowed(false) {
        return;
    }
    std::thread::spawn(move || {
        let Ok(me) = std::env::current_exe() else { return };
        // Often at first, while the user is likely in the settings.
        for wait in std::iter::repeat_n(2, 300).chain(std::iter::repeat(60)) {
            sleep(Duration::from_secs(wait));
            if Command::new(&me).arg("may-press").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
                return send();
            }
        }
    });
}

/// Starts a new background program as soon as this one is gone.
pub fn launch_after_us() -> Result<(), Broken> {
    let app = bundle().ok_or("not in Kotha.app")?;
    let wait = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.1; done; exec /usr/bin/open -g "$2" --args run"#;
    Command::new("/bin/sh").args(["-c", wait, "sh", &std::process::id().to_string()]).arg(app).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

/// What the background program may do, for `kotha setup`, which as a command cannot tell.
pub fn allowed() -> String {
    format!("{} {}", if mic::allowed() == Some(true) { "microphone" } else { "-" }, if hands::allowed(false) { "keys" } else { "-" })
}

fn ask_app() -> Option<String> {
    let mut there = UnixStream::connect(crate::socket()).ok()?;
    there.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    writeln!(there, "allowed").ok()?;
    let mut answer = String::new();
    BufReader::new(there).read_line(&mut answer).ok()?;
    Some(answer)
}

/// Tells the system to start us at login.
fn login_item(me: &str) -> String {
    let me = me.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key><string>{NAME}</string>
	<key>ProgramArguments</key><array><string>{me}</string><string>run</string></array>
	<key>AssociatedBundleIdentifiers</key><string>{NAME}</string>
	<key>RunAtLoad</key><true/>
	<key>ProcessType</key><string>Interactive</string>
	<key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#)
}

pub fn setup() -> Result<(), Broken> {
    let app = bundle().ok_or("setup works from Kotha.app. Build it with ./package-mac.sh, or use `kotha run` while developing")?;
    println!("{TALK_KEYS} to speak, {TYPE_KEYS} for boxes that refuse a paste, whenever Kotha is running.");
    let agents = PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?).join("Library/LaunchAgents");
    std::fs::create_dir_all(&agents)?;
    std::fs::write(agents.join(format!("{NAME}.plist")), login_item(&app.join("Contents/MacOS/kotha").display().to_string()))?;
    println!("Kotha will start when you log in.");
    if let Some(file) = crate::words_file().filter(|f| !f.exists()) {
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, "# Your corrections, one per line:  what it writes = what you mean\n# ডোনিস্টার = Tony Stark\n")?;
        println!("Your word list: {}", file.display());
    }
    if ask_app().is_none() {
        launch()?;
    }
    let (begun, mut told, mut seen) = (Instant::now(), false, Instant::now());
    loop {
        match ask_app() {
            Some(answer) if answer.contains("microphone") && answer.contains("keys") => break,
            Some(answer) => {
                seen = Instant::now();
                if !told {
                    told = true;
                    println!("Your Mac asks for two permissions, in System Settings > Privacy & Security:\n  Microphone: to hear you\n  {0}: switch on Kotha for your entire Mac and all apps, so that it can press paste\n    If Kotha is not in that list, add it with +.", hands::page());
                }
                if begun.elapsed() > Duration::from_secs(180) {
                    let missing = if answer.contains("microphone") { hands::page().to_string() } else if answer.contains("keys") { "Microphone".to_string() } else { format!("Microphone and {}", hands::page()) };
                    return Err(format!("still waiting for: {missing}. Switch Kotha on there, and it works at once").into());
                }
            }
            // It also leaves for a moment to start again with a new permission.
            None if seen.elapsed() > Duration::from_secs(20) => return Err(format!("{} did not start", app.display()).into()),
            None => {}
        }
        sleep(Duration::from_millis(500));
    }
    println!("Permissions given.\nReady.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_can_read_the_login_item() {
        let file = std::env::temp_dir().join(format!("kotha-test-{}.plist", std::process::id()));
        std::fs::write(&file, login_item("/Users/me & you/Kotha.app/Contents/MacOS/kotha")).unwrap();
        let out = Command::new("/usr/bin/plutil").args(["-extract", "ProgramArguments.0", "raw"]).arg(&file).output().unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "/Users/me & you/Kotha.app/Contents/MacOS/kotha");
    }
}
