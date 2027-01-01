# Shared by kde/inside.sh and gnome/inside.sh: simulated rbw with a made-up login, login page, browser, checks.
bin=/w/target/debug/waywarden; tmp=$(mktemp -d); fail=0
mkdir "$tmp/bin"
cat >"$tmp/bin/rbw" <<'SH'
#!/bin/sh
case $1 in
list) echo '[{"id":"1","name":"Local test","user":"alice@example.com","uris":["http://localhost:8765"],"type":"Login"}]' ;;
get) echo '{"data":{"username":"alice@example.com","password":"Made-up-é€@#{}\\1Ж中","totp":null,"uris":[{"uri":"http://localhost:8765","match_type":null}]}}' ;;
esac
SH
printf '#!/bin/sh\nexit 0\n' >"$tmp/bin/notify-send"
chmod +x "$tmp/bin/"*
# The real menu takes the focus, then the first login is chosen for it: nobody is there to press Enter.
fake_menu() { # program
  cat >"$tmp/bin/$1" <<SH
#!/bin/sh
for a; do case \$a in *Enter:*) echo "\$a" >>$tmp/menus ;; esac; done
[ ! -e $tmp/hide ] || $tmp/hide
timeout 0.7 /usr/bin/$1 "\$@" >/dev/null
echo 0
SH
  chmod +x "$tmp/bin/$1"
}
cat >"$tmp/server.py" <<'PY'
import http.server, os, sys, threading, urllib.parse
PAGE = """<!doctype html><meta charset=utf-8><title>Login test</title>
<form onsubmit="s=1;return false"><input id=u autofocus><input id=p type=password><button>ok</button></form>
<script>let n=0,s=0,old='';setInterval(()=>{const v=u.value+'|'+document.getElementById('p').value+'|'+s;if(v!==old){old=v;fetch('/log?'+new URLSearchParams({n:++n,v}))}},100);
// Empties the fields for the next round. The second one is replaced, since Chromium treats a field that has
// been a password field as one for good.
setInterval(async()=>{const t=await(await fetch('/reset')).text();if(t){const q=document.createElement('input');q.id='p';q.type=t;document.getElementById('p').replaceWith(q);u.value='';s=0;u.focus()}},200)</script>"""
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
            body = open(path + ".reset").read() if os.path.exists(path + ".reset") else ""
            if body: os.remove(path + ".reset")
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(body.encode())
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", 8765), H).serve_forever()
PY
python3 -I "$tmp/server.py" "$tmp/log" &

start_browser() {
  case $BROWSER_NAME in
    firefox) mkdir "$tmp/p"; cmd=(firefox --profile "$tmp/p") ;;
    # No sandbox: the container does not let it start.
    *) cmd=("$BROWSER_NAME" --no-sandbox --ozone-platform=wayland --user-data-dir="$tmp/p" --no-first-run --password-store=basic --force-renderer-accessibility) ;;
  esac
  "${cmd[@]}" http://localhost:8765/ >"$tmp/browser.log" 2>&1 &
  for _ in $(seq 60); do [ -e "$tmp/log" ] && break; sleep 0.5; done; sleep 3
}
check() { if [ "$2" = "$3" ]; then echo "  ok     $1"; else echo "  FAILED $1: got <$2>, expected <$3>; code $code; $(cat "$tmp/err")"; fail=1; fi; }
filled='alice@example.com|Made-up-é€@#{}\1Ж中|0'
empty() { # type of the second field
  printf %s "${1:-password}" >"$tmp/reset"; mv "$tmp/reset" "$tmp/log.reset"
  for _ in 1 2 3 4 5 6 7 8 9 10; do [ -e "$tmp/log.reset" ] || break; sleep 0.1; done
  for _ in $(seq 50); do [ "$(cat "$tmp/log")" = "||0" ] && break; sleep 0.1; done; }
fill() {
  : >"$tmp/menus"; PATH="$tmp/bin:$PATH" timeout 12 "$bin" 2>"$tmp/err"; code=$?
  # The page reports late: wait for the expected value, 5 s at most.
  for _ in $(seq "${1:-50}"); do [ "$(cat "$tmp/log")" = "$filled" ] && break; sleep 0.1; done
}
