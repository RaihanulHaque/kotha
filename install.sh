#!/bin/sh
# Installs the newest Kotha on a Mac, and on Ubuntu, Linux Mint and other Debian-like systems:
#   curl -fsSL https://raw.githubusercontent.com/RaihanulHaque/kotha/main/install.sh | sh
# Everything is inside main, so that a download that breaks off halfway runs nothing.
set -eu

releases=${KOTHA_RELEASES:-https://github.com/RaihanulHaque/kotha/releases}

say() { printf '%s\n' "$*"; }
stop() { printf 'Kotha: %s\n' "$*" >&2; exit 1; }

main() {
  [ "$(id -u)" != 0 ] || stop "run this as yourself, without sudo. It asks for your password when it needs it."
  command -v curl >/dev/null || stop "curl is missing. Run: sudo apt install curl"
  case $(uname -s) in
    Darwin) mac ;;
    Linux) linux ;;
    *) stop "this version is only for Linux and macOS." ;;
  esac
}

# The newest release answers with its own address, which ends in the version.
find_newest() {
  newest=$(curl -fsSL -o /dev/null -w '%{url_effective}' "$releases/latest") || stop "could not reach $releases"
  tag=${newest##*/}
  case $tag in v[0-9]*) ;; *) stop "found no release at $releases" ;; esac
}

mac() {
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 12 ] || stop "this Mac's system is too old. It needs macOS 12 or newer."
  find_newest
  file=Kotha_${tag#v}_macos.zip
  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  trap 'exit 1' INT TERM
  curl -fsSL -o "$folder/sums" "$releases/download/$tag/SHA256SUMS-macos" || stop "version ${tag#v} has no download for the Mac."
  say "Downloading Kotha ${tag#v}..."
  curl -fL --progress-bar -o "$folder/$file" "$releases/download/$tag/$file" || stop "the download failed."
  grep " $file\$" "$folder/sums" > "$folder/sum" || stop "there is no checksum for $file."
  (cd "$folder" && shasum -a 256 -c sum >/dev/null 2>&1) || stop "the download is damaged. Nothing was installed; please try again."
  ditto -x -k "$folder/$file" "$folder/new" || stop "could not unpack the download."

  apps=${KOTHA_APPS:-/Applications}
  [ -w "$apps" ] || apps=$HOME/Applications
  mkdir -p "$apps"
  app=$apps/Kotha.app
  if [ -d "$app" ]; then
    "$app/Contents/MacOS/kotha" quit >/dev/null 2>&1 || true
    # The Mac ties its permissions to the exact program. Left alone, the old ones would look switched on and do nothing.
    if codesign -dv "$folder/new/Kotha.app" 2>&1 | grep -q '^Signature=adhoc'; then
      tccutil reset Accessibility app.kotha.Kotha >/dev/null 2>&1 || true
      tccutil reset PostEvent app.kotha.Kotha >/dev/null 2>&1 || true
      tccutil reset Microphone app.kotha.Kotha >/dev/null 2>&1 || true
      say "Your Mac will ask for the two permissions again, because this is a new program to it."
    fi
    rm -rf "$app"
  fi
  ditto "$folder/new/Kotha.app" "$app" || stop "could not put Kotha into $apps."

  # For the kotha command: the first of these folders that is there and ours to write to.
  command=$app/Contents/MacOS/kotha
  for bin in /opt/homebrew/bin /usr/local/bin "$HOME/.local/bin"; do
    if [ -d "$bin" ] && [ -w "$bin" ] && { [ ! -e "$bin/kotha" ] || [ -L "$bin/kotha" ]; }; then
      ln -sf "$command" "$bin/kotha" && command=kotha
      break
    fi
  done
  say "Installed in $app."
  "$app/Contents/MacOS/kotha" setup </dev/null || stop "it is installed, but the setup did not finish. Run: $command setup"
  say ""
  say "Done. Click into a text box, press the microphone key (F5) or Control+Shift+Space, speak, and press it again. If a box refuses the text, press Control+Shift+T."
  [ "$command" = kotha ] || say "To use the commands in a terminal, write $command instead of kotha."
}

linux() {
  [ "$(uname -m)" = x86_64 ] || stop "this version needs an Intel or AMD computer, and this one is $(uname -m)."
  command -v apt-get >/dev/null || stop "this installer needs apt (Ubuntu, Linux Mint, Debian)."
  glibc=$(getconf GNU_LIBC_VERSION | cut -d' ' -f2)
  dpkg --compare-versions "$glibc" ge 2.35 || stop "this system is too old. It needs Ubuntu 22.04, Mint 21 or newer."
  find_newest
  file=kotha_${tag#v}_amd64.deb

  folder=$(mktemp -d)
  trap 'rm -rf "$folder"' EXIT
  trap 'exit 1' INT TERM
  chmod 755 "$folder"
  say "Downloading Kotha ${tag#v}..."
  curl -fL --progress-bar -o "$folder/$file" "$releases/download/$tag/$file" || stop "the download failed."
  curl -fsSL -o "$folder/sums" "$releases/download/$tag/SHA256SUMS" || stop "could not download the checksum."
  grep " $file\$" "$folder/sums" > "$folder/sum" || stop "there is no checksum for $file."
  (cd "$folder" && sha256sum -c sum >/dev/null 2>&1) || stop "the download is damaged. Nothing was installed; please try again."

  say "Installing. Your password may be needed."
  # Not from our own input: when piped into sh, that is the rest of this script.
  sudo apt-get install -y "$folder/$file" </dev/null || stop "the installation failed."
  kotha quit >/dev/null 2>&1 || true

  if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
    kotha setup </dev/null || stop "it is installed, but the setup did not finish. Run: kotha setup"
    say ""
    say "Done. Click into a text box, press Super+Alt+Space, speak, and press it again. If a box refuses the text, press Super+Alt+T."
  else
    say "Installed. Now run this from your desktop: kotha setup"
  fi
}

main "$@"
