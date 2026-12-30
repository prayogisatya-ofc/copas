#!/usr/bin/env bash
# Hapus Copas. Riwayat tetap disimpan kecuali memakai --purge.
#   ./uninstall.sh           hapus aplikasi, autostart, dan shortcut
#   ./uninstall.sh --purge   juga hapus seluruh riwayat clipboard
set -uo pipefail

DATA="${XDG_DATA_HOME:-$HOME/.local/share}/copas"
BIN="$HOME/.local/bin/copas"
PURGE=0
[ "${1:-}" = "--purge" ] && PURGE=1
say() { printf '\033[1;32m==>\033[0m %s\n' "$*"; }

# Buang satu entri dari daftar gsettings seperti "['a', 'b']".
remove_entry() { # $1 daftar, $2 entri
  local out="" item
  local body="${1#@as }"; body="${body#[}"; body="${body%]}"
  IFS=',' read -ra parts <<< "$body"
  for item in "${parts[@]}"; do
    item="$(printf '%s' "$item" | sed "s/^ *//; s/ *$//")"
    [ -z "$item" ] || [ "$item" = "'$2'" ] && continue
    out="${out:+$out, }$item"
  done
  printf '[%s]\n' "$out"
}

pkill -x copasd 2>/dev/null && say "Daemon dihentikan."
pkill -f "wl-paste --watch .*copas" 2>/dev/null

if command -v gsettings >/dev/null; then
  # GNOME / Budgie / Pop!_OS
  schema=org.gnome.settings-daemon.plugins.media-keys
  path=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/copas/
  if gsettings list-schemas 2>/dev/null | grep -qx $schema; then
    cur="$(gsettings get $schema custom-keybindings)"
    new="$(remove_entry "$cur" "$path")"
    gsettings set $schema custom-keybindings "$new"
    gsettings reset-recursively "$schema.custom-keybinding:$path" 2>/dev/null
    if [ -f "$DATA/gnome-message-tray.bak" ]; then
      gsettings set org.gnome.shell.keybindings toggle-message-tray "$(cat "$DATA/gnome-message-tray.bak")"
      rm -f "$DATA/gnome-message-tray.bak"
      say "Super+V dikembalikan ke daftar notifikasi GNOME."
    fi
  fi
  # Cinnamon
  if gsettings list-schemas 2>/dev/null | grep -qx org.cinnamon.desktop.keybindings; then
    cur="$(gsettings get org.cinnamon.desktop.keybindings custom-list)"
    new="$(remove_entry "$cur" copas)"
    gsettings set org.cinnamon.desktop.keybindings custom-list "$new"
  fi
  # MATE
  if gsettings get org.mate.Marco.keybinding-commands command-9 2>/dev/null | grep -q "copas"; then
    gsettings reset org.mate.Marco.keybinding-commands command-9
    gsettings reset org.mate.Marco.global-keybindings run-command-9
  fi
fi
# XFCE
if [ -f "$DATA/xfce-key" ] && command -v xfconf-query >/dev/null; then
  xfconf-query -c xfce4-keyboard-shortcuts -p "/commands/custom/$(cat "$DATA/xfce-key")" -r 2>/dev/null
  rm -f "$DATA/xfce-key"
fi

rm -f "$BIN" "$HOME/.local/bin/copasd" \
      "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/copas-daemon.desktop" \
      "${XDG_DATA_HOME:-$HOME/.local/share}/applications/copas.desktop"
say "Copas dihapus."

if [ "$PURGE" = 1 ]; then
  rm -rf "$DATA" "${XDG_CONFIG_HOME:-$HOME/.config}/copas" "${XDG_CACHE_HOME:-$HOME/.cache}/copas"
  say "Riwayat clipboard dan pengaturan juga dihapus."
else
  say "Riwayat masih ada di $DATA (hapus dengan ./uninstall.sh --purge)."
fi
