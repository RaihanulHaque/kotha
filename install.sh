#!/bin/sh
# Installs the newest Kotha on Ubuntu, Linux Mint and other Debian-like systems:
#   curl -fsSL https://raw.githubusercontent.com/RaihanulHaque/kotha/main/install.sh | sh
# Everything is inside main, so that a download that breaks off halfway runs nothing.
set -eu

releases=${KOTHA_RELEASES:-https://github.com/RaihanulHaque/kotha/releases}

say() { printf '%s\n' "$*"; }
stop() { printf 'Kotha: %s\n' "$*" >&2; exit 1; }

main() {
  [ "$(uname -s)" = Linux ] || stop "this version is only for Linux."
  [ "$(uname -m)" = x86_64 ] || stop "this version needs an Intel or AMD computer, and this one is $(uname -m)."
  command -v apt-get >/dev/null || stop "this installer needs apt (Ubuntu, Linux Mint, Debian)."
  command -v curl >/dev/null || stop "curl is missing. Run: sudo apt install curl"
  [ "$(id -u)" != 0 ] || stop "run this as yourself, without sudo. It asks for your password when it needs it."
  glibc=$(getconf GNU_LIBC_VERSION | cut -d' ' -f2)
  dpkg --compare-versions "$glibc" ge 2.35 || stop "this system is too old. It needs Ubuntu 22.04, Mint 21 or newer."

  # The newest release answers with its own address, which ends in the version.
  newest=$(curl -fsSL -o /dev/null -w '%{url_effective}' "$releases/latest") || stop "could not reach $releases"
  tag=${newest##*/}
  case $tag in v[0-9]*) ;; *) stop "found no release at $releases" ;; esac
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
