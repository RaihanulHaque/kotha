//! `kotha setup`: the shortcut, the permission to paste, and starting with the desktop.
use crate::hands;
use crate::window::Broken;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const PLACE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kotha/";
const PLACE_TYPE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/kotha-type/";

/// The user's list of shortcuts with ours added, or None if it is already there.
fn with_ours(list: &str, place: &str) -> Option<String> {
    let list = list.trim().trim_start_matches("@as ").trim();
    if list.contains(&format!("'{place}'")) {
        return None;
    }
    let inside = list.strip_prefix('[')?.strip_suffix(']')?.trim();
    Some(if inside.is_empty() { format!("['{place}']") } else { format!("[{inside}, '{place}']") })
}

/// Text the way gsettings wants it. Without the outer quotes it takes a quote at the start for the whole value.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The three settings of a shortcut, each with its value. The program's own path is quoted for the shell, in case it has a space.
fn shortcut(me: &str, name: &str, command: &str, keys: &str) -> [(&'static str, String); 3] {
    [("name", quoted(name)), ("command", quoted(&format!("'{me}' {command}"))), ("binding", quoted(keys))]
}

fn gsettings(args: &[&str]) -> Result<String, Broken> {
    let out = Command::new("gsettings").args(args).output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string().into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

/// Starts the background program.
pub fn launch() -> Result<(), Broken> {
    use std::os::unix::process::CommandExt;
    Command::new(std::env::current_exe()?).arg("run").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()?;
    Ok(())
}

pub fn setup() -> Result<(), Broken> {
    let me = std::env::current_exe()?.display().to_string();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !hands::wayland() {
        println!("Shortcuts: Super+Alt+Space to speak, Super+Alt+T for boxes that refuse a paste, whenever Kotha is running.");
    } else if desktop.contains("GNOME") {
        for (place, name, command, keys) in [(PLACE, "Kotha: speak", "toggle", "<Super><Alt>space"), (PLACE_TYPE, "Kotha: type instead of paste", "type", "<Super><Alt>t")] {
            let ours = format!("{KEYS}.custom-keybinding:{place}");
            for (key, value) in shortcut(&me, name, command, keys) {
                gsettings(&["set", &ours, key, &value])?;
            }
            if let Some(list) = with_ours(&gsettings(&["get", KEYS, "custom-keybindings"])?, place) {
                gsettings(&["set", KEYS, "custom-keybindings", &list])?;
            }
        }
        println!("Shortcuts: Super+Alt+Space to speak, Super+Alt+T for boxes that refuse a paste. They are in Settings > Keyboard > Custom Shortcuts.");
    } else {
        println!("Shortcut: add one in your desktop's keyboard settings that runs:  {me} toggle\nFor boxes that refuse a paste, add another that runs:  {me} type");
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
        assert_eq!(with_ours("@as []\n", PLACE).unwrap(), format!("['{PLACE}']"));
        let one = with_ours("['/a/']", PLACE).unwrap();
        assert_eq!(one, format!("['/a/', '{PLACE}']"));
        assert_eq!(with_ours(&one, PLACE), None);
        // Those who set it up before get the second one next to the first.
        assert_eq!(with_ours(&one, PLACE_TYPE).unwrap(), format!("['/a/', '{PLACE}', '{PLACE_TYPE}']"));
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
            for (key, value) in shortcut("/home/my user/kotha", "Kotha: speak", "toggle", "<Super><Alt>space") {
                let out = run(&["set", &ours, key, &value]).unwrap();
                assert!(out.status.success(), "{key}: {}", String::from_utf8_lossy(&out.stderr));
            }
            let get = |key: &str| String::from_utf8(run(&["get", &ours, key]).unwrap().stdout).unwrap().trim().to_string();
            assert_eq!(get("name"), "'Kotha: speak'");
            assert_eq!(get("command"), "\"'/home/my user/kotha' toggle\"");
            assert_eq!(get("binding"), "'<Super><Alt>space'");
            let list = with_ours("['/a/']", PLACE).unwrap();
            assert!(run(&["set", KEYS, "custom-keybindings", &list]).unwrap().status.success());
            assert_eq!(String::from_utf8(run(&["get", KEYS, "custom-keybindings"]).unwrap().stdout).unwrap().trim(), list);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
