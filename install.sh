#!/usr/bin/env bash
# Pasang Copas untuk pengguna ini (tanpa root, kecuali untuk memasang paket sistem).
#
#   ./install.sh                 pasang semuanya + shortcut Super+V
#   ./install.sh --no-deps       jangan pasang paket sistem
#   ./install.sh --no-shortcut   jangan ubah shortcut keyboard
#   ./install.sh --key '<Super><Shift>v'   pakai kombinasi lain
#   ./install.sh --build         kompilasi sendiri dari kode sumber (butuh Rust/cargo)
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
BIN="$BIN_DIR/copas"
BIND="$BIN_DIR/copasd"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
STATE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/copas"
KEY='<Super>v'
DO_DEPS=1
DO_KEY=1
DO_BUILD=0

while [ $# -gt 0 ]; do
  case "$1" in
    --no-deps) DO_DEPS=0 ;;
    --no-shortcut) DO_KEY=0 ;;
    --key) KEY="$2"; shift ;;
    --build) DO_BUILD=1 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "Opsi tidak dikenal: $1" >&2; exit 1 ;;
  esac
  shift
done

say()  { printf '\033[1;32m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m!!\033[0m %s\n' "$*"; }

# ------------------------------------------------------------- dependensi
install_deps() {
  local SUDO="" WTYPE=1
  # wtype hanya berguna di Sway/Hyprland; GNOME dan KDE tidak mengizinkannya.
  case "$(printf '%s' "${XDG_CURRENT_DESKTOP:-}" | tr '[:upper:]' '[:lower:]')" in *gnome*|*kde*|*xfce*|*cinnamon*|*mate*) WTYPE=0 ;; esac
  [ "$(id -u)" -ne 0 ] && SUDO="sudo"
  if command -v apt-get >/dev/null; then
    say "Memasang paket (Debian/Ubuntu/Mint/Pop!_OS)…"
    $SUDO apt-get install -y xclip xdotool x11-utils wl-clipboard
    ldconfig -p | grep -q libgtk-3.so.0 || $SUDO apt-get install -y libgtk-3-0t64 || $SUDO apt-get install -y libgtk-3-0
    [ "$WTYPE" = 1 ] && { $SUDO apt-get install -y wtype 2>/dev/null || true; }
  elif command -v dnf >/dev/null; then
    say "Memasang paket (Fedora)…"
    $SUDO dnf install -y gtk3 xclip xdotool xprop wl-clipboard
    [ "$WTYPE" = 1 ] && { $SUDO dnf install -y wtype 2>/dev/null || true; }
  elif command -v pacman >/dev/null; then
    say "Memasang paket (Arch/Manjaro/EndeavourOS)…"
    $SUDO pacman -S --needed --noconfirm gtk3 xclip xdotool xorg-xprop wl-clipboard
    [ "$WTYPE" = 1 ] && { $SUDO pacman -S --needed --noconfirm wtype 2>/dev/null || true; }
  elif command -v zypper >/dev/null; then
    say "Memasang paket (openSUSE)…"
    $SUDO zypper --non-interactive install libgtk-3-0 xclip xdotool xprop wl-clipboard
  else
    warn "Pengelola paket tidak dikenali. Pasang sendiri: GTK 3, xclip, xdotool, xprop, wl-clipboard."
  fi
  return 0
}

# Paket untuk kompilasi sendiri (hanya dipakai kalau tidak ada program siap pakai).
install_build_deps() {
  local SUDO=""
  [ "$(id -u)" -ne 0 ] && SUDO="sudo"
  if command -v apt-get >/dev/null; then
    $SUDO apt-get install -y build-essential pkg-config libgtk-3-dev
  elif command -v dnf >/dev/null; then
    $SUDO dnf install -y gcc pkgconf-pkg-config gtk3-devel
  elif command -v pacman >/dev/null; then
    $SUDO pacman -S --needed --noconfirm base-devel pkgconf gtk3
  elif command -v zypper >/dev/null; then
    $SUDO zypper --non-interactive install gcc pkg-config gtk3-devel
  fi
  return 0
}

[ "$DO_DEPS" = 1 ] && install_deps

# ------------------------------------------------------------- biner
SRC_BIN="$HERE/bin"
chmod +x "$SRC_BIN/copas" "$SRC_BIN/copasd" 2>/dev/null || true
if [ "$DO_BUILD" = 0 ] && { [ "$(uname -m)" != "x86_64" ] || ! "$SRC_BIN/copasd" --version >/dev/null 2>&1; }; then
  if [ -e "$SRC_BIN/copasd" ]; then
    warn "Biner siap pakai tidak cocok untuk sistem ini ($(uname -m)); mencoba kompilasi sendiri."
  else
    say "Belum ada program siap pakai di folder bin/; mengompilasi dari kode sumber."
  fi
  DO_BUILD=1
fi
if [ "$DO_BUILD" = 1 ]; then
  if [ "$DO_DEPS" = 1 ]; then
    say "Memasang paket untuk kompilasi (pkg-config, GTK 3 untuk pengembang)…"
    install_build_deps
  fi
  if ! command -v cargo >/dev/null; then
    warn "cargo belum ada. Pasang Rust dari https://rustup.rs dan paket pengembangan GTK 3 (libgtk-3-dev / gtk3-devel), lalu jalankan lagi."
    exit 1
  fi
  say "Mengompilasi dari kode sumber (beberapa menit)…"
  (cd "$HERE" && cargo build --release)
  SRC_BIN="$HERE/target/release"
fi
if ! "$SRC_BIN/copas" --version >/dev/null 2>&1; then
  warn "copas tidak bisa dijalankan. Pastikan GTK 3 terpasang (jalankan lagi tanpa --no-deps)."
  exit 1
fi

# Hentikan pencatat yang sedang jalan sebelum diganti.
pkill -x copasd 2>/dev/null || true

say "Memasang copas dan copasd ke $BIN_DIR"
mkdir -p "$BIN_DIR" "$AUTOSTART_DIR" "$APPS_DIR" "$STATE_DIR"
install -m 755 "$SRC_BIN/copas" "$BIN"
install -m 755 "$SRC_BIN/copasd" "$BIND"

cat > "$AUTOSTART_DIR/copas-daemon.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Copas (pencatat clipboard)
Comment=Mencatat riwayat clipboard untuk panel Super+V
Exec=$BIND daemon
Icon=edit-paste
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=2
EOF

cat > "$APPS_DIR/copas.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Copas
GenericName=Riwayat Clipboard
Comment=Buka riwayat clipboard (Super+V)
Exec=$BIN show
Icon=edit-paste
Terminal=false
Categories=Utility;
Keywords=clipboard;copy;paste;riwayat;salin;tempel;
StartupNotify=false
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$APPS_DIR" 2>/dev/null || true

# ------------------------------------------------------------- shortcut
CMD="$BIN show"
DESK="$(printf '%s' "${XDG_CURRENT_DESKTOP:-${DESKTOP_SESSION:-}}" | tr '[:upper:]' '[:lower:]')"

# Tambah satu entri ke daftar gsettings seperti "['a', 'b']" atau "@as []".
gsettings_append_path() { # $1 schema, $2 key, $3 entri
  local cur
  cur="$(gsettings get "$1" "$2")"
  case "$cur" in
    *"'$3'"*) printf '%s\n' "$cur" ;;
    "@as []"|"[]") printf "['%s']\n" "$3" ;;
    *) printf '%s\n' "${cur%]}, '$3']" ;;
  esac
}

# Buang satu entri (tanpa peduli huruf besar/kecil) dari daftar gsettings.
gsettings_remove_entry() { # $1 daftar, $2 entri
  local out="" item
  local body="${1#@as }"; body="${body#[}"; body="${body%]}"
  IFS=',' read -ra parts <<< "$body"
  for item in "${parts[@]}"; do
    item="$(printf '%s' "$item" | sed "s/^ *//; s/ *$//")"
    [ -z "$item" ] && continue
    [ "$(printf '%s' "$item" | tr '[:upper:]' '[:lower:]')" = "'$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')'" ] && continue
    out="${out:+$out, }$item"
  done
  printf '[%s]\n' "$out"
}

setup_gnome() {
  local schema=org.gnome.settings-daemon.plugins.media-keys
  local path=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/copas/
  local new
  new="$(gsettings_append_path $schema custom-keybindings "$path")"
  gsettings set $schema custom-keybindings "$new"
  gsettings set "$schema.custom-keybinding:$path" name 'Copas - riwayat clipboard'
  gsettings set "$schema.custom-keybinding:$path" command "$CMD"
  gsettings set "$schema.custom-keybinding:$path" binding "$KEY"
  # GNOME memakai Super+V untuk membuka daftar notifikasi; pindahkan supaya tidak bentrok.
  if gsettings list-keys org.gnome.shell.keybindings 2>/dev/null | grep -qx toggle-message-tray; then
    local tray
    tray="$(gsettings get org.gnome.shell.keybindings toggle-message-tray)"
    if printf '%s' "$tray" | grep -qi "'<super>v'"; then
      [ -f "$STATE_DIR/gnome-message-tray.bak" ] || printf '%s\n' "$tray" > "$STATE_DIR/gnome-message-tray.bak"
      local newtray
      newtray="$(gsettings_remove_entry "$tray" "$KEY")"
      gsettings set org.gnome.shell.keybindings toggle-message-tray "$newtray"
      say "Super+V dilepas dari daftar notifikasi GNOME (Super+M tetap membuka notifikasi)."
    fi
  fi
  say "Shortcut $KEY dipasang di GNOME."
}

setup_cinnamon() {
  local schema=org.cinnamon.desktop.keybindings
  local new
  new="$(gsettings_append_path $schema custom-list copas)"
  gsettings set $schema custom-list "$new"
  local p=/org/cinnamon/desktop/keybindings/custom-keybindings/copas/
  gsettings set "$schema.custom-keybinding:$p" name 'Copas'
  gsettings set "$schema.custom-keybinding:$p" command "$CMD"
  gsettings set "$schema.custom-keybinding:$p" binding "['$KEY']"
  say "Shortcut $KEY dipasang di Cinnamon."
}

setup_xfce() {
  xfconf-query -c xfce4-keyboard-shortcuts -p "/commands/custom/$KEY" -n -t string -s "$CMD"
  printf '%s\n' "$KEY" > "$STATE_DIR/xfce-key"
  say "Shortcut $KEY dipasang di XFCE."
}

setup_mate() {
  gsettings set org.mate.Marco.keybinding-commands command-9 "$CMD"
  gsettings set org.mate.Marco.global-keybindings run-command-9 "${KEY//<Super>/<Mod4>}"
  say "Shortcut $KEY dipasang di MATE."
}

print_manual() {
  cat <<EOF

Pasang shortcut sendiri di pengaturan keyboard desktop Anda:
  Perintah : $CMD
  Tombol   : Super+V
  KDE Plasma : System Settings > Keyboard > Shortcuts > Add New > Command or Script.
               Plasma sudah memakai Meta+V untuk Klipper; hapus dulu shortcut itu.
  Sway       : bindsym \$mod+v exec $CMD
  Hyprland   : bind = SUPER, V, exec, $CMD
  i3         : bindsym \$mod+v exec --no-startup-id $CMD
EOF
}

if [ "$DO_KEY" = 1 ]; then
  case "$DESK" in
    *cinnamon*) command -v gsettings >/dev/null && setup_cinnamon || print_manual ;;
    *gnome*|*unity*|*pop*|*budgie*|*ubuntu*) command -v gsettings >/dev/null && setup_gnome || print_manual ;;
    *xfce*) command -v xfconf-query >/dev/null && setup_xfce || print_manual ;;
    *mate*) command -v gsettings >/dev/null && setup_mate || print_manual ;;
    *) print_manual ;;
  esac
fi

# ------------------------------------------------------------- jalankan
if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
  "$BIND" daemon >/dev/null 2>&1 &
  disown || true
  sleep 1
  say "Daemon berjalan. Mulai sekarang semua yang Anda salin akan tercatat."
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) warn "$BIN_DIR belum ada di PATH. Perintah 'copas' tetap bisa dipanggil dengan $BIN." ;;
esac

say "Selesai. Salin sesuatu (Ctrl+C), lalu tekan Super+V untuk membuka riwayat."
"$BIN" status || true
