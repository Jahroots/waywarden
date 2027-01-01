#!/usr/bin/env bash
# Runs inside the container started by run.sh, on a session bus of its own.
set -u
export XDG_RUNTIME_DIR=$(mktemp -d) XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland
# GNOME Shell also wants a system bus: an empty one will do.
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/system-bus
dbus-daemon --session --address=$DBUS_SYSTEM_BUS_ADDRESS --fork
dbus-update-activation-environment XDG_RUNTIME_DIR DBUS_SYSTEM_BUS_ADDRESS XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
uuid=waywarden@jahroots.github.io
mkdir -p ~/.local/share/gnome-shell/extensions; cp -r /w/assets/gnome-extension ~/.local/share/gnome-shell/extensions/$uuid
gsettings set org.gnome.desktop.input-sources sources "[('xkb','$LAYOUT')]"
gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
gnome-shell --headless --virtual-monitor 1000x700 --wayland-display wayland-9 >/tmp/shell.log 2>&1 &
shell() { busctl --user "$1" org.gnome.Shell /org/gnome/Shell org.gnome.Shell "${@:2}"; }
for _ in $(seq 60); do shell get-property ShellVersion >/dev/null 2>&1 && break; sleep 0.25; done; sleep 2
export WAYLAND_DISPLAY=wayland-9 DISPLAY=:0 XAUTHORITY=$(echo "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth*)
busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true

. /w/tests/desktop.sh
fake_menu rofi
start_browser
shell set-property OverviewActive b false; sleep 1
echo "[$BROWSER_NAME, $LAYOUT keyboard, $(shell get-property ShellVersion)]"
fill 5; check "without the extension: says so, types nothing" "$code $(cat "$tmp/log") $(grep -c 'turn on the Waywarden extension' "$tmp/err")" "1 ||0 1"
gnome-extensions enable $uuid; sleep 1
fill
check "fills the form without submitting" "$(cat "$tmp/log")" "$filled"
check "recognises the domain" "$(head -n1 "$tmp/menus")" localhost:8765
good=0; known=0; for _ in $(seq "${ROUNDS:-10}"); do empty; fill; [ "$(cat "$tmp/log")" = "$filled" ] && good=$((good + 1))
  grep -qx localhost:8765 "$tmp/menus" && known=$((known + 1)); done
check "same result every time" "$good" "${ROUNDS:-10}"
check "domain recognised every time" "$known" "${ROUNDS:-10}"
empty text; fill 10
check "next field is not a password field: keeps the password" "$code $(cat "$tmp/log") $(grep -c 'not a password field' "$tmp/err")" "1 alice@example.com||0 1"

# Another window takes the focus while the menu is open, and keeps it.
printf '#!/bin/sh\nzenity --info --text=other >/dev/null 2>&1 &\nsleep 1\n' >"$tmp/hide"; chmod +x "$tmp/hide"; empty; fill 10
check "window changed: types nothing" "$code $(cat "$tmp/log") $(grep -c 'window or site changed' "$tmp/err")" "1 ||0 1"
pkill zenity; rm "$tmp/hide"

# The usual ones want systemd, which the container does not have.
python3 /w/tests/gnome/terminal.py bash -c "read -rsN 18 x; printf %s \"\$x\" >$tmp/terminal" >/tmp/terminal.log 2>&1 &
sleep 3; fill 1; sleep 0.5
check "terminal: password only" "$(cat "$tmp/terminal" 2>&1)" 'Made-up-é€@#{}\1Ж中'
[ $fail = 0 ] || grep -iE 'waywarden|JS ERROR' /tmp/shell.log | tail -5
exit $fail
