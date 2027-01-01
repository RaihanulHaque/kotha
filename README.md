# Kotha (কথা)

Voice typing for Linux and macOS, in Bengali mixed with English. Press **Super+Alt+Space** (on a Mac the **microphone key**, F5), speak, press it again, and the text lands in the
app you are using. While you speak, sand drifts with your voice. Everything runs on your computer: no sound or text leaves it, and
nothing is saved.

## Install

On Ubuntu 22.04, Mint 21 or newer, or on a Mac with macOS 12 or newer, run this in a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/RaihanulHaque/kotha/main/install.sh | sh
```

It downloads the newest version, checks it, installs it and runs `kotha setup`. Run it again to update.

Or do it by hand on Linux: download `kotha_0.3.0_amd64.deb` from the Releases page of this repository, then, in the folder where it is:

```bash
sudo apt install ./kotha_0.3.0_amd64.deb
kotha setup
```

`kotha setup` runs once per person. It adds the shortcuts, starts Kotha with the desktop, and on Wayland (Ubuntu's default) your desktop
asks for a permission: switch on **Allow Remote Interaction**, keep **Remember This Selection**, and press **Share**. Kotha uses it only
to press paste. On Mint there is no such question.

### On a Mac

Press the **microphone key** (F5) to speak, and press it again to finish. While Kotha runs, that key starts Kotha instead of Apple's
Dictation (not in password boxes, where macOS hides the keys); F5 itself, with fn, still goes to your apps. On a keyboard without that key, use **Control+Shift+Space**. Typing mode is
**Control+Shift+T**. The Mac asks for two permissions, in System
Settings > Privacy & Security:

- **Microphone**, to hear you.
- **System & App Protection Override**, to press paste (Cmd+V) and to type. Add Kotha with **+** if it is not in the list, and allow it
  for the entire Mac and all apps. Before macOS 27.3 this was called **Accessibility**; now that page is only for screen readers and the
  like. The Mac warns that such an app could control everything, and it has no smaller permission for pressing keys in any app. Kotha
  uses it to paste, to type your text, and to keep the microphone key from also opening Apple's Dictation. For the last one macOS passes
  every key press by Kotha, which looks only for that one key and neither keeps nor sends anything. Without the permission, the text
  waits on the clipboard for you to press Cmd+V, and the microphone key opens both.

The download is not signed with an Apple developer certificate. That is why the Mac asks for both again after an update, and why it refuses the
zip from the Releases page if you download it with a browser: use the command above instead.

To remove it: `kotha quit`, then delete `Kotha.app` and `~/Library/LaunchAgents/app.kotha.Kotha.plist`.

### Using it

While you speak, the words show up above the sand. They are a first guess and may still change; the text that lands in your app comes
from a more careful pass when you finish. Click the sand to finish, or right-click it to cancel.

If the text did not land where you wanted, run `kotha last` and press Ctrl+V (Cmd+V on a Mac). Kotha remembers only the last text, only in memory, and
forgets it when it stops.

## Boxes that refuse a paste

Some boxes do not accept a paste, such as "confirm your email" on some websites. For those there is typing mode, with **Super+Alt+T** (on a Mac **Control+Shift+T**):

- Finish with it instead of the usual shortcut, and the text is typed rather than pasted.
- Or press it later, and the last text is typed into the box you are in. Useful when a paste has just been refused.

Typing mode never presses Enter and leaves your clipboard alone. It cannot see whether the text arrived, so if nothing shows up, use
`kotha last`. If you updated from an older version, run `kotha setup` once more to get this shortcut.

- On Wayland it goes through IBus, which Ubuntu has. Password boxes are refused, and it does not reach into remote desktops or virtual
  machines.
- On X11 it presses keys one by one, which takes about 3 seconds for 170 letters. Hands off meanwhile: it waits while you hold Ctrl, Alt,
  Shift or Super, and stops if another window comes up. It cannot recognize a password box there.
- On a Mac it presses keys too, about 1 second for 170 letters. It waits and stops as on X11, and password boxes are refused.
- An app's own typing help also acts on it: LibreOffice Writer may turn ' into ’.

## Your own words

When it keeps getting a name wrong, add it to `~/.config/kotha/words.txt`. It is read again for every recording.

```
ডোনিস্টার = Tony Stark
```

A Bengali ending is kept: ডোনিস্টারের becomes Tony Stark-এর.

## How it works

| File | What it does |
|---|---|
| `src/main.rs` | The background program and its commands |
| `src/sand.rs` | The animation, drawn into plain memory |
| `src/ink.rs` | Writes the live words, with the desktop's own fonts |
| `src/ears.rs` | The microphone, through `parec`, `arecord` or `pw-record` |
| `src/words.rs` | The speech model ([tinyasr](https://github.com/dkaraush/tinyasr)), filler words, corrections |
| `src/window.rs` | The floating window, the clipboard, and the shortcut on X11 |
| `src/hands.rs` | Presses Shift+Insert: XTEST on X11, the desktop's remote-desktop portal on Wayland |
| `src/typist.rs` | Typing mode: borrowed keys on X11, an input method in IBus on Wayland |
| `src/setup.rs` | `kotha setup` |
| `src/mac/` | The same for macOS: `window.rs`, `hands.rs`, `typist.rs`, `setup.rs`, and `mic.rs` for the microphone |

The text goes through the clipboard. Once an app has taken it, the text you had copied before is put back about a second later; a copied
picture is not. If no app takes it within 5 seconds, the dictated text stays on the clipboard, so that you can paste it yourself.

## Build

```bash
cargo build --release && cargo test --release    # needs models/bn.tzf and models/silero_vad.onnx
./package.sh                                     # makes the .deb, for Ubuntu 22.04 / Mint 21 and newer
./package-mac.sh                                 # on a Mac: makes Kotha.app and its zip, for Apple and Intel Macs
```

For a release, upload the `.deb` with `SHA256SUMS`, and the Mac zip with `SHA256SUMS-macos`; `install.sh` looks for these names.

`kotha frame listening:2:0.7 out.pam` draws one moment of the animation to a picture.

## Tested (2026-12-30)

On hidden test screens on Ubuntu 26.04, with a recorded voice in place of the microphone: X11 with a plain window manager (xfwm4), and
GNOME 50 on Wayland. Each app got two dictations in a row, and the old clipboard was checked after the first.

| Where the text goes | X11 | Wayland |
|---|---|---|
| Chrome: text box, one-line box, rich text box | works | works |
| Firefox: the same three (run outside its snap sandbox) | works | works |
| Text Editor (GNOME) | works, see below | works, see below |
| Terminals: Ptyxis, GNOME Terminal | works | works |
| VS Code (Electron): the editor and its terminal | works | works |
| LibreOffice Writer | works | works |
| LibreOffice Calc | works, see below | works, see below |
| A small GTK entry (zenity) | works | works |
| A window with no text box | the text stays on the clipboard | the same |
| An app that is frozen while you paste | the text arrives when it wakes | the same |

The table was made with version 0.1. Version 0.2, with the live words, was tried again in Text Editor on both, and in Chrome and Ptyxis on
Wayland.

Chrome and Firefox (text box) and VS Code (editor) also work on Wayland when they run as X11 apps.

Typing mode (version 0.3, 2026-12-31) got the same 169 letters of Bengali and English twice in each of these, and every letter arrived:
Chrome and Firefox on a page that refuses pastes, Text Editor, Ptyxis, GNOME Terminal, VS Code and Writer, on both X11 and Wayland; and on
Wayland also VS Code's terminal, zenity, and Chrome as an X11 app.

Two things to know:

- Selected text is replaced in Chrome, Firefox, VS Code and Writer. In Text Editor it is **not**: the new text is added and the old
  stays. Terminals paste from a second clipboard, the "selection", so Kotha has to take that one too, and Text Editor then drops its
  selection. Other GTK editors may do the same.
- In Calc, dictating again on the same cell replaces what was in it, as any paste does.

It is also in use on one real GNOME desktop on Wayland. Not yet tried: Linux Mint itself, KDE, other Ubuntu versions, clipboard managers, more than one screen, and
screens with enlarged text.

On macOS 27.3 (Apple chip, 2027-01-01), with a recorded voice played through the speakers: dictating into a plain system text box,
getting the old clipboard back, and typing the same text again with typing mode. The microphone key was pressed by hand on a MacBook: it
opens only Kotha, not Apple's Dictation. Not yet tried there: browsers, terminals, VS Code and
other apps one by one, password boxes, older versions of macOS, and dictating on an Intel Mac.

## Licences

Kotha, tinyasr and its Bengali model: Apache-2.0. Silero voice detector: MIT.
