#!/usr/bin/env bash
# Runs inside the KDE session started by run.sh.
set -u
export XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland QT_QPA_PLATFORM=wayland
dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE QT_QPA_PLATFORM
bin=/w/target/debug/waywarden; tmp=$(mktemp -d); fail=0
mkdir "$tmp/bin"
cat >"$tmp/bin/rbw" <<'SH'
#!/bin/sh
case $1 in
list) echo '[{"id":"1","name":"Local test","user":"alice@example.com","uris":["http://localhost:8765"],"type":"Login"}]' ;;
get) echo '{"data":{"username":"alice@example.com","password":"Made-up-é€@#{}\\1Ж中","totp":null,"uris":[{"uri":"http://localhost:8765","match_type":null}]}}' ;;
esac
SH
# The real fuzzel takes the focus, then the first login is chosen for it: nobody is there to press Enter.
cat >"$tmp/bin/fuzzel" <<SH
#!/bin/sh
for a; do :; done
echo "\$a" >>$tmp/menus
[ ! -e $tmp/hide ] || $tmp/hide
timeout 0.7 /usr/bin/fuzzel "\$@" >/dev/null
echo 0
SH
printf '#!/bin/sh\nexit 0\n' >"$tmp/bin/notify-send"
chmod +x "$tmp/bin/"*
cat >"$tmp/server.py" <<'PY'
import http.server, os, sys, threading, urllib.parse
PAGE = """<!doctype html><meta charset=utf-8><title>Login test</title>
<form onsubmit="s=1;return false"><input id=u autofocus><input id=p type=password><button>ok</button></form>
<script>let n=0,s=0,old='';setInterval(()=>{const v=u.value+'|'+p.value+'|'+s;if(v!==old){old=v;fetch('/log?'+new URLSearchParams({n:++n,v}))}},100);
// Ready for the next round as soon as the fields are asked to be empty.
setInterval(async()=>{if(await(await fetch('/reset')).text()==='1'){u.value=p.value='';s=0;u.focus()}},200)</script>"""
lock, last, path = threading.Lock(), 0, sys.argv[1]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global last
        q = urllib.parse.urlparse(self.path); body = PAGE
        if q.path == "/log":
            a = dict(urllib.parse.parse_qsl(q.query)); body = ""
            with lock:  # requests can arrive out of order
                if int(a["n"]) > last:
                    last = int(a["n"])
                    with open(path + ".new", "w") as f: f.write(a["v"])
                    os.replace(path + ".new", path)
        if q.path == "/reset":
            body = "1" if os.path.exists(path + ".reset") else "0"
            if body == "1": os.remove(path + ".reset")
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(body.encode())
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", 8765), H).serve_forever()
PY
python3 -I "$tmp/server.py" "$tmp/log" &
busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true

# Nobody can accept KDE's dialog either: allowed ahead the first time, as KDE documents for headless use.
/usr/lib/xdg-permission-store >/dev/null 2>&1 & sleep 1
allow() { busctl --user call org.freedesktop.impl.portal.PermissionStore /org/freedesktop/impl/portal/PermissionStore \
  org.freedesktop.impl.portal.PermissionStore SetPermission sbssas kde-authorized true remote-desktop "" 1 "$1" >/dev/null; }

case $BROWSER_NAME in
  firefox) mkdir "$tmp/p"; cmd=(firefox --profile "$tmp/p") ;;
  # No sandbox: the container does not let it start.
  *) cmd=("$BROWSER_NAME" --no-sandbox --ozone-platform=wayland --user-data-dir="$tmp/p" --no-first-run --password-store=basic --force-renderer-accessibility) ;;
esac
"${cmd[@]}" http://localhost:8765/ >"$tmp/browser.log" 2>&1 &
for _ in $(seq 60); do [ -e "$tmp/log" ] && break; sleep 0.5; done; sleep 3

check() { if [ "$2" = "$3" ]; then echo "  ok     $1"; else echo "  FAILED $1: got <$2>, expected <$3>; code $code; $(cat "$tmp/err")"; fail=1; fi; }
filled='alice@example.com|Made-up-é€@#{}\1Ж中|0'
empty() { touch "$tmp/log.reset"; for _ in $(seq 50); do [ "$(cat "$tmp/log")" = "||0" ] && break; sleep 0.1; done; }
fill() {
  : >"$tmp/menus"; PATH="$tmp/bin:$PATH" timeout 12 "$bin" 2>"$tmp/err"; code=$?
  # The page reports late: wait for the expected value, 5 s at most.
  for _ in $(seq "${1:-50}"); do [ "$(cat "$tmp/log")" = "$filled" ] && break; sleep 0.1; done
}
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
