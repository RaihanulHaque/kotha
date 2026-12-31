# Kotha (কথা)

Voice typing for Linux, in Bengali mixed with English. Press **Super+Alt+Space**, speak, press it again, and the text lands in the
app you are using. While you speak, sand drifts with your voice. Everything runs on your computer: no sound or text leaves it, and
nothing is saved.

## Install

On Ubuntu 22.04, Mint 21 or newer, run this in a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/RaihanulHaque/kotha/main/install.sh | sh
```

It downloads the newest version, checks it, installs it and runs `kotha setup`. Run it again to update. It works for everyone only while
this repository is public.

Or do it by hand: download `kotha_0.2.1_amd64.deb` from the Releases page of this repository, then, in the folder where it is:

```bash
sudo apt install ./kotha_0.2.1_amd64.deb
kotha setup
```

`kotha setup` runs once per person. It adds the shortcut, starts Kotha with the desktop, and on Wayland (Ubuntu's default) your desktop
asks for a permission: switch on **Allow Remote Interaction**, keep **Remember This Selection**, and press **Share**. Kotha uses it only
to press paste. On Mint there is no such question.

While you speak, the words show up above the sand. They are a first guess and may still change; the text that lands in your app comes
from a more careful pass when you finish. Click the sand to finish, or right-click it to cancel.

If the text did not land where you wanted, run `kotha last` and press Ctrl+V. Kotha remembers only the last text, only in memory, and
forgets it when it stops.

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
| `src/setup.rs` | `kotha setup` |

The text goes through the clipboard. Once an app has taken it, the text you had copied before is put back about a second later; a copied
picture is not. If no app takes it within 5 seconds, the dictated text stays on the clipboard, so that you can paste it yourself.

## Build

```bash
cargo build --release && cargo test --release    # needs models/bn.tzf and models/silero_vad.onnx
./package.sh                                     # makes the .deb, for Ubuntu 22.04 / Mint 21 and newer
```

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

Two things to know:

- Selected text is replaced in Chrome, Firefox, VS Code and Writer. In Text Editor it is **not**: the new text is added and the old
  stays. Terminals paste from a second clipboard, the "selection", so Kotha has to take that one too, and Text Editor then drops its
  selection. Other GTK editors may do the same.
- In Calc, dictating again on the same cell replaces what was in it, as any paste does.

It is also in use on one real GNOME desktop on Wayland. Not yet tried: Linux Mint itself, KDE, other Ubuntu versions, clipboard managers, more than one screen, and
screens with enlarged text.

## Licences

Kotha, tinyasr and its Bengali model: Apache-2.0. Silero voice detector: MIT.
