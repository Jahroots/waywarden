#!/usr/bin/env bash
# Real browsers, menu and wtype on Sway. Only rbw is simulated, with a made-up login.
# Usage: tests/e2e.sh [firefox zen brave chromium sanderling chrome-flatpak].
# In a session of its own, without disturbing yours: tests/headless.sh tests/e2e.sh firefox zen brave chromium sanderling
# PHISH=sanderling: runs the checks of other hosts and of Alt+m in that browser instead of Firefox.
# Run directly, it takes over the focus: hands off the keyboard and mouse.
# Enables accessibility for the duration of the test, then restores it.
set -u
bin=$(cd "$(dirname "$0")/.." && pwd)/target/debug/waywarden
tmp=$(mktemp -d); pids=(); fail=0
status=(org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled)
before=$(busctl --user get-property "${status[@]}" | cut -d' ' -f2)
gs=$(gsettings get org.gnome.desktop.interface toolkit-accessibility)
cleanup() {
  for p in "${pids[@]}"; do kill -- -"$p" 2>/dev/null; done
  busctl --user set-property "${status[@]}" b "$before"
  gsettings set org.gnome.desktop.interface toolkit-accessibility "$gs"
  sleep 1; rm -rf "$tmp"
}
trap cleanup EXIT

pass='Made-up-é€@#{}\1'
mkdir "$tmp/bin"
cat >"$tmp/bin/rbw" <<'SH'
#!/bin/sh
case $1 in
list) echo '[{"id":"1","name":"Local test","user":"alice@example.com","uris":["http://localhost:8765"],"type":"Login"},{"id":"2","name":"Other","user":"bob","uris":["https://example.org"],"type":"Login"}]' ;;
get) echo '{"data":{"username":"alice@example.com","password":"Made-up-é€@#{}\\1","totp":null,"uris":[{"uri":"http://localhost:8765","match_type":null}]}}' ;;
esac
SH
printf '#!/bin/sh\nexit 0\n' >"$tmp/bin/notify-send"
# Real fuzzel, with the messages it shows recorded.
printf '#!/bin/sh\nfor a; do :; done\necho "$a" >>"%s/menus"\nexec %s "$@"\n' "$tmp" "$(command -v fuzzel)" >"$tmp/bin/fuzzel"
chmod +x "$tmp/bin/"*
cat >"$tmp/server.py" <<'PY'
import http.server, sys, urllib.parse
PAGE = """<!doctype html><meta charset=utf-8><title>Login test</title>
<form onsubmit="fetch('/log?submit=1');return false"><input id=u autofocus><input id=p type=password><button>ok</button></form>
<script>oninput=()=>fetch('/log?'+new URLSearchParams({u:u.value,p:p.value}))</script>"""
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        q = urllib.parse.urlparse(self.path)
        if q.path == "/log":
            with open(sys.argv[1], "a") as f: f.write(repr(dict(urllib.parse.parse_qsl(q.query))) + "\n")
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(PAGE.encode())
    def log_message(self, *a): pass
http.server.HTTPServer(("127.0.0.1", 8765), H).serve_forever()
PY
setsid python3 -I "$tmp/server.py" "$tmp/log" & pids+=($!)
busctl --user set-property "${status[@]}" b true

check() { if [ "$2" = "$3" ]; then echo "  ok     $1"; else echo "  FAILED $1: got <$2>, expected <$3>; code $code; $(cat "$tmp/err")"; fail=1; fi; }
fill() { # keys sent to the menu, one per second
  : >"$tmp/log"; : >"$tmp/menus"
  swaymsg -q "[con_id=$con] focus"; sleep 0.3
  PATH="$tmp/bin:$PATH" timeout 12 "$bin" 2>"$tmp/err" & local p=$!
  for k in "$@"; do sleep 1; case $k in alt+*) wtype -M alt -k "${k#alt+}" -m alt ;; *) wtype -k "$k" ;; esac; done
  wait $p; code=$?; sleep 0.5
}
run() { # name, url, command...
  local name=$1 url=$2; shift 2
  setsid "$@" "$url" >/dev/null 2>&1 & pid=$!; pids+=("$pid")
  local end=$((SECONDS + 15))
  con=""
  while [ -z "$con" ] && (( SECONDS < end )); do
    sleep 0.5
    con=$(swaymsg -r -t get_tree | jq -r '[recurse(.nodes[]?,.floating_nodes[]?)|select(.pid!=null and ((.name//"")|startswith("Login test")))][0].id // empty')
  done
  [ -n "$con" ] || { echo "[$name] window never appeared"; fail=1; return 1; }
  swaymsg -q "[con_id=$con] focus"; sleep 2; echo "[$name]"
}
chr=(--no-first-run --no-default-browser-check --password-store=basic --force-renderer-accessibility)
for b in ${@:-firefox zen brave chromium sanderling chrome-flatpak}; do
  d="$tmp/$b"; mkdir "$d"
  case $b in
    firefox) cmd=(firefox --new-instance --profile "$d") ;;
    zen) cmd=(zen-browser --new-instance --profile "$d") ;;
    sanderling) cmd=(env XDG_CONFIG_HOME="$d" XDG_DATA_HOME="$d" XDG_CACHE_HOME="$d" XDG_STATE_HOME="$d" sanderling) ;;
    chrome-flatpak) cmd=(flatpak run com.google.Chrome --user-data-dir=/tmp/probe "${chr[@]}") ;;
    *) cmd=("$b" --user-data-dir="$d" "${chr[@]}") ;;
  esac
  if run "$b" http://localhost:8765/ "${cmd[@]}"; then
    fill Return
    check "fills the form" "$(tail -n1 "$tmp/log")" "$(python3 -c 'import sys; print(repr({"u":"alice@example.com","p":sys.argv[1]}))' "$pass")"
    check "recognises the domain" "$(head -n1 "$tmp/menus")" localhost:8765
    check "does not submit" "$(grep -c submit "$tmp/log")" 0
    [ $b != "${PHISH:-firefox}" ] || { fill alt+m; check "Alt+m: password only" "$code $(grep -c Made-up "$tmp/log" | sed 's/[1-9].*/yes/')" "0 yes"; }
    swaymsg -q "[con_id=$con] focus"; sleep 0.3; wtype -M ctrl -k l -m ctrl; sleep 0.5; fill
    check "refuses the address bar" "$code $(grep -c 'browser toolbar' "$tmp/err")" "1 1"
    if [ $b = "${PHISH:-firefox}" ]; then
      wtype "http://127.0.0.1:8765/" -k Return; sleep 1.5; fill Escape
      check "other host: warns" "$(head -n1 "$tmp/menus")" "⚠ No login for 127.0.0.1:8765"
      check "other host: types nothing" "$(cat "$tmp/log")" ""
    fi
  fi
  kill -- -"$pid" 2>/dev/null; [ $b = chrome-flatpak ] && flatpak kill com.google.Chrome 2>/dev/null; sleep 1
done
exit $fail
