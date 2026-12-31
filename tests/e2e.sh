#!/usr/bin/env bash
# Test réel : navigateurs, fuzzel et wtype. Seul rbw est simulé, avec un identifiant fictif.
# Usage : tests/e2e.sh [firefox zen brave chromium chrome-flatpak]. Ne pas toucher au clavier pendant le test.
# Active l'accessibilité le temps du test, puis restaure son état.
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

pass='Fictif-é€@#{}\1'
mkdir "$tmp/bin"
cat >"$tmp/bin/rbw" <<'SH'
#!/bin/sh
case $1 in
list) echo '[{"id":"1","name":"Test local","user":"alice@example.com","uris":["http://localhost:8765"],"type":"Login"},{"id":"2","name":"Autre","user":"bob","uris":["https://example.org"],"type":"Login"}]' ;;
get) echo '{"data":{"username":"alice@example.com","password":"Fictif-é€@#{}\\1","totp":null,"uris":[{"uri":"http://localhost:8765","match_type":null}]}}' ;;
esac
SH
printf '#!/bin/sh\nexit 0\n' >"$tmp/bin/notify-send"
# Vrai fuzzel, dont on note les messages affichés.
printf '#!/bin/sh\nfor a; do :; done\necho "$a" >>"%s/menus"\nexec %s "$@"\n' "$tmp" "$(command -v fuzzel)" >"$tmp/bin/fuzzel"
chmod +x "$tmp/bin/"*
cat >"$tmp/server.py" <<'PY'
import http.server, sys, urllib.parse
PAGE = """<!doctype html><meta charset=utf-8><title>Connexion test</title>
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

check() { if [ "$2" = "$3" ]; then echo "  ok     $1"; else echo "  ECHEC  $1 : obtenu <$2>, attendu <$3> ; code $code ; $(cat "$tmp/err")"; fail=1; fi; }
fill() { # touches envoyées à fuzzel, une par seconde
  : >"$tmp/log"; : >"$tmp/menus"
  swaymsg -q "[con_id=$con] focus"; sleep 0.3
  PATH="$tmp/bin:$PATH" timeout 12 "$bin" 2>"$tmp/err" & local p=$!
  for k in "$@"; do sleep 1; case $k in alt+*) wtype -M alt -k "${k#alt+}" -m alt ;; *) wtype -k "$k" ;; esac; done
  wait $p; code=$?; sleep 0.5
}
run() { # nom, url, commande...
  local name=$1 url=$2; shift 2
  setsid "$@" "$url" >/dev/null 2>&1 & pid=$!; pids+=("$pid")
  local end=$((SECONDS + 15))
  con=""
  while [ -z "$con" ] && (( SECONDS < end )); do
    sleep 0.5
    con=$(swaymsg -r -t get_tree | jq -r '[recurse(.nodes[]?,.floating_nodes[]?)|select(.pid!=null and ((.name//"")|startswith("Connexion test")))][0].id // empty')
  done
  [ -n "$con" ] || { echo "[$name] fenêtre jamais apparue"; fail=1; return 1; }
  swaymsg -q "[con_id=$con] focus"; sleep 2; echo "[$name]"
}
chr=(--no-first-run --no-default-browser-check --password-store=basic --force-renderer-accessibility)
for b in ${@:-firefox zen brave chromium chrome-flatpak}; do
  d="$tmp/$b"; mkdir "$d"
  case $b in
    firefox) cmd=(firefox --new-instance --profile "$d") ;;
    zen) cmd=(zen-browser --new-instance --profile "$d") ;;
    chrome-flatpak) cmd=(flatpak run com.google.Chrome --user-data-dir=/tmp/probe "${chr[@]}") ;;
    *) cmd=("$b" --user-data-dir="$d" "${chr[@]}") ;;
  esac
  if run "$b" http://localhost:8765/ "${cmd[@]}"; then
    fill Return
    check "remplissage" "$(tail -n1 "$tmp/log")" "$(python3 -c 'import sys; print(repr({"u":"alice@example.com","p":sys.argv[1]}))' "$pass")"
    check "domaine reconnu" "$(head -n1 "$tmp/menus")" localhost:8765
    check "formulaire non envoyé" "$(grep -c submit "$tmp/log")" 0
    [ $b != firefox ] || { fill alt+m; check "Alt+m : mot de passe seul" "$code $(grep -c Fictif "$tmp/log" | sed 's/[1-9].*/oui/')" "0 oui"; }
    swaymsg -q "[con_id=$con] focus"; sleep 0.3; wtype -M ctrl -k l -m ctrl; sleep 0.5; fill
    check "refus dans la barre d'adresse" "$code $(grep -c 'barre du navigateur' "$tmp/err")" "1 1"
    if [ $b = "${PHISH:-firefox}" ]; then
      wtype "http://127.0.0.1:8765/" -k Return; sleep 1.5; fill Escape
      check "autre hôte : alerte" "$(head -n1 "$tmp/menus")" "⚠ Aucun identifiant pour 127.0.0.1:8765"
      check "autre hôte : rien saisi" "$(cat "$tmp/log")" ""
    fi
  fi
  kill -- -"$pid" 2>/dev/null; [ $b = chrome-flatpak ] && flatpak kill com.google.Chrome 2>/dev/null; sleep 1
done
exit $fail
