//! `kotha setup`: the shortcut, the permission to paste, and starting with the desktop.
use crate::hands;
use crate::window::Broken;
use std::path::PathBuf;
use std::process::Command;

const KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const PLACE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kotha/";

/// The user's list of shortcuts with ours added, or None if it is already there.
fn with_ours(list: &str) -> Option<String> {
    let list = list.trim().trim_start_matches("@as ").trim();
    if list.contains(&format!("'{PLACE}'")) {
        return None;
    }
    let inside = list.strip_prefix('[')?.strip_suffix(']')?.trim();
    Some(if inside.is_empty() { format!("['{PLACE}']") } else { format!("[{inside}, '{PLACE}']") })
}

/// Text the way gsettings wants it. Without the outer quotes it takes a quote at the start for the whole value.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Our shortcut's three settings, each with its value. The program's own path is quoted for the shell, in case it has a space.
fn shortcut(me: &str) -> [(&'static str, String); 3] {
    [("name", quoted("Kotha: speak")), ("command", quoted(&format!("'{me}' toggle"))), ("binding", quoted("<Super><Alt>space"))]
}

fn gsettings(args: &[&str]) -> Result<String, Broken> {
    let out = Command::new("gsettings").args(args).output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string().into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

pub fn setup() -> Result<(), Broken> {
    let me = std::env::current_exe()?.display().to_string();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !hands::wayland() {
        println!("Shortcut: Super+Alt+Space works whenever Kotha is running.");
    } else if desktop.contains("GNOME") {
        let list = gsettings(&["get", KEYS, "custom-keybindings"])?;
        let ours = format!("{KEYS}.custom-keybinding:{PLACE}");
        for (key, value) in shortcut(&me) {
            gsettings(&["set", &ours, key, &value])?;
        }
        if let Some(list) = with_ours(&list) {
            gsettings(&["set", KEYS, "custom-keybindings", &list])?;
        }
        println!("Shortcut: Super+Alt+Space, in Settings > Keyboard > Custom Shortcuts.");
    } else {
        println!("Shortcut: add one in your desktop's keyboard settings that runs:  {me} toggle");
    }
    if let Some(folder) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config"))) {
        std::fs::create_dir_all(folder.join("autostart"))?;
        std::fs::write(folder.join("autostart/kotha.desktop"), format!("[Desktop Entry]\nType=Application\nName=Kotha\nExec=\"{me}\" run\nNoDisplay=true\n"))?;
        println!("Kotha will start with your desktop.");
    }
    if let Some(file) = crate::words_file().filter(|f| !f.exists()) {
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, "# Your corrections, one per line:  what it writes = what you mean\n# ডোনিস্টার = Tony Stark\n")?;
        println!("Your word list: {}", file.display());
    }
    if hands::wayland() {
        println!("Your desktop will now ask if Kotha may control the keyboard. It only ever presses paste.");
        hands::ask_permission()?;
        println!("Permission given.");
    }
    println!("Ready.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_shortcuts_that_are_there() {
        assert_eq!(with_ours("@as []\n").unwrap(), format!("['{PLACE}']"));
        let one = with_ours("['/a/']").unwrap();
        assert_eq!(one, format!("['/a/', '{PLACE}']"));
        assert_eq!(with_ours(&one), None);
    }

    /// Through the real gsettings, but with a settings file of its own: the user's settings are not touched.
    #[test]
    fn gsettings_accepts_the_shortcut() {
        let folder = std::env::temp_dir().join(format!("kotha-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let run = |args: &[&str]| Command::new("gsettings").args(args).env("GSETTINGS_BACKEND", "keyfile").env("XDG_CONFIG_HOME", &folder).output();
        let there = run(&["list-keys", KEYS]).is_ok_and(|o| o.status.success());
        if !there {
            eprintln!("skipped: no GNOME settings here");
        } else {
            let ours = format!("{KEYS}.custom-keybinding:{PLACE}");
            for (key, value) in shortcut("/home/my user/kotha") {
                let out = run(&["set", &ours, key, &value]).unwrap();
                assert!(out.status.success(), "{key}: {}", String::from_utf8_lossy(&out.stderr));
            }
            let get = |key: &str| String::from_utf8(run(&["get", &ours, key]).unwrap().stdout).unwrap().trim().to_string();
            assert_eq!(get("name"), "'Kotha: speak'");
            assert_eq!(get("command"), "\"'/home/my user/kotha' toggle\"");
            assert_eq!(get("binding"), "'<Super><Alt>space'");
            let list = with_ours("['/a/']").unwrap();
            assert!(run(&["set", KEYS, "custom-keybindings", &list]).unwrap().status.success());
            assert_eq!(String::from_utf8(run(&["get", KEYS, "custom-keybindings"]).unwrap().stdout).unwrap().trim(), list);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
