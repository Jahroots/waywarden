#!/usr/bin/env bash
# Runs a command in a headless Sway, isolated from your session (temporary D-Bus, HOME and runtime directory).
# Usage: tests/headless.sh command [args...]. Prints its output and returns its exit status.
set -eu
dir=$(mktemp -d); trap 'pkill -f -- "$dir" || true; rm -rf "$dir"' EXIT
mkdir -m700 "$dir/run" "$dir/home"
{ printf 'cd %q\n' "$PWD"; printf '%q ' "$@"; printf '>%q 2>&1\necho $? >%q\nswaymsg exit\n' "$dir/log" "$dir/status"; } >"$dir/cmd"
cat >"$dir/sway.conf" <<CONF
output HEADLESS-1 resolution 960x600 bg #2b303b solid_color
default_border none
# Without a permanent keyboard, the first simulated keys get lost.
exec wtype -s 600000 -k Shift_L
exec bash "$dir/cmd"
CONF
env -u WAYLAND_DISPLAY -u DISPLAY -u SWAYSOCK -u DBUS_SESSION_BUS_ADDRESS HOME="$dir/home" XDG_RUNTIME_DIR="$dir/run" \
  XDG_CONFIG_HOME="$dir/home/.config" XDG_DATA_HOME="$dir/home/.local/share" XDG_CACHE_HOME="$dir/home/.cache" \
  WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman MOZ_ENABLE_WAYLAND=1 \
  timeout "${HEADLESS_TIMEOUT:-110}" dbus-run-session -- sway -c "$dir/sway.conf" >"$dir/sway.log" 2>&1 || true
cat "$dir/log" 2>/dev/null || tail -n 20 "$dir/sway.log"
exit "$(cat "$dir/status" 2>/dev/null || echo 1)"
