#!/usr/bin/env bash
# Runs inside the KDE session started by run.sh.
set -u
export XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland QT_QPA_PLATFORM=wayland
dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE QT_QPA_PLATFORM
. /w/tests/desktop.sh
fake_menu fuzzel
busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true

# Nobody can accept KDE's dialog either: allowed ahead the first time, as KDE documents for headless use.
/usr/lib/xdg-permission-store >/dev/null 2>&1 & sleep 1
allow() { busctl --user call org.freedesktop.impl.portal.PermissionStore /org/freedesktop/impl/portal/PermissionStore \
  org.freedesktop.impl.portal.PermissionStore SetPermission sbssas kde-authorized true remote-desktop "" 1 "$1" >/dev/null; }

start_browser
echo "[$BROWSER_NAME, $LAYOUT keyboard]"
token=~/.local/state/waywarden/kde-token
fill 5; check "without permission: waits for the user" "$code $(cat "$tmp/log")" "124 ||0"
pkill -f xdg-desktop-portal; sleep 1 # closes the dialog
allow yes; fill
check "fills the form without submitting" "$(cat "$tmp/log")" "$filled"
check "recognises the domain" "$(head -n1 "$tmp/menus")" localhost:8765
check "keeps the permission private" "$(stat -c '%a' "$token" "${token%/*}" | xargs)" "600 700"
allow no; pkill -f xdg-desktop-portal; sleep 1
good=0; known=0; for _ in $(seq "${ROUNDS:-10}"); do empty; fill; [ "$(cat "$tmp/log")" = "$filled" ] && good=$((good + 1))
  grep -qx localhost:8765 "$tmp/menus" && known=$((known + 1)); done
check "permission remembered, same result every time" "$good" "${ROUNDS:-10}"
check "domain recognised every time" "$known" "${ROUNDS:-10}"
check "leaves no script behind" "$(ls "$XDG_RUNTIME_DIR" | grep -c 'waywarden.*js')" 0

# The browser window goes away while the menu is open.
echo 'workspace.activeWindow.minimized = true;' >"$tmp/hide.js"
cat >"$tmp/hide" <<'SH'
#!/bin/sh
kwin() { busctl --user call org.kde.KWin "$@"; }
id=$(kwin /Scripting org.kde.kwin.Scripting loadScript ss "$0.js" hide | cut -d' ' -f2)
kwin "/Scripting/Script$id" org.kde.kwin.Script run
SH
chmod +x "$tmp/hide"; empty; fill 10
check "window gone: types nothing" "$code $(cat "$tmp/log") $(grep -c 'window or site changed' "$tmp/err")" "1 ||0 1"
exit $fail
