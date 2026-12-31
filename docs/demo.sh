#!/usr/bin/env bash
# Records docs/demo.gif in a headless Sway, isolated from your session (temporary D-Bus and HOME).
# Usage: docs/demo.sh [output.gif]. Set WAYWARDEN_MENU=rofi to record with rofi.
# Real Firefox, menu and wtype; rbw is simulated with made-up credentials.
# Needs sway, firefox, fuzzel, wtype, wf-recorder, ffmpeg, jq, python3.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
if [ "${1:-}" != --inside ]; then
  out=$(realpath -m "${1:-$root/docs/demo.gif}")
  cargo build -q --release --manifest-path "$root/Cargo.toml"
  tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
  mkdir -m700 "$tmp/run" "$tmp/home"
  cat >"$tmp/sway.conf" <<CONF
output HEADLESS-1 resolution 960x600 bg #2b303b solid_color
default_border none
exec "$root/docs/demo.sh" --inside "$tmp" >"$tmp/log" 2>&1; swaymsg exit
CONF
  env -u WAYLAND_DISPLAY -u DISPLAY -u SWAYSOCK -u DBUS_SESSION_BUS_ADDRESS HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" \
    XDG_CONFIG_HOME="$tmp/home/.config" XDG_DATA_HOME="$tmp/home/.local/share" XDG_CACHE_HOME="$tmp/home/.cache" \
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    timeout 45 dbus-run-session -- sway -c "$tmp/sway.conf" >"$tmp/sway.log" 2>&1 || true
  pkill -f -- "--inside $tmp" || true
  [ -s "$tmp/demo.mkv" ] && [ -f "$tmp/captions" ] || { cat "$tmp/log"; tail -n 20 "$tmp/sway.log"; exit 1; }
  # Captions: "from to text", in seconds since the recording started.
  filter=""
  while read -r from to text; do
    filter+="drawtext=text='$text':font=sans:fontsize=22:fontcolor=white:box=1:boxcolor=0x175DDC:boxborderw=12:x=(w-tw)/2:y=h-60:enable='between(t,$from,$to)',"
  done <"$tmp/captions"
  ffmpeg -v error -y -i "$tmp/demo.mkv" \
    -vf "${filter}fps=8,split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle" \
    "$out"
  cat "$tmp/log"; ls -lh "$out"; exit
fi

tmp=$2; mkdir "$tmp/bin" "$tmp/profile" "$tmp/www"
cat >"$tmp/bin/rbw" <<'SH'
#!/bin/sh
case $1 in
list) echo '[{"id":"1","name":"Example Shop","user":"alice@example.com","uris":["http://localhost:8766"],"type":"Login"},
{"id":"2","name":"Example Shop (work)","user":"alice@work.example","uris":["http://localhost:8766"],"type":"Login"},
{"id":"3","name":"Forum","user":"alice","uris":["https://forum.example"],"type":"Login"},
{"id":"4","name":"Mail","user":"alice@example.com","uris":["https://mail.example"],"type":"Login"}]' ;;
get) [ "$3" = 1 ] && u=alice@example.com || u=alice@work.example
  echo '{"data":{"username":"'$u'","password":"made-up-password","totp":null,"uris":[{"uri":"http://localhost:8766","match_type":null}]}}' ;;
esac
SH
# No notification daemon here: errors go to the log.
printf '#!/bin/sh\necho "notification: $*"\n' >"$tmp/bin/notify-send"
chmod +x "$tmp/bin/"*
cat >"$tmp/www/index.html" <<'HTML'
<!doctype html><meta charset=utf-8><title>Example Shop</title>
<style>body{font:18px sans-serif;background:#eef1f6;display:grid;place-items:center;height:80vh;margin:0}
form{background:#fff;padding:28px 36px;border-radius:12px;width:320px;box-shadow:0 2px 12px #0002}
h1{font-size:22px;margin:0 0 16px}label{display:block;margin:12px 0 4px;font-size:15px}
input{font-size:17px;width:100%;box-sizing:border-box;padding:8px}button{margin-top:18px;font-size:17px;padding:8px 16px}</style>
<form onsubmit="return false"><h1>Example Shop</h1><label>Username</label><input autofocus>
<label>Password</label><input type=password><button>Sign in</button></form>
HTML
cat >"$tmp/profile/user.js" <<'JS'
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("signon.rememberSignons", false);
user_pref("security.insecure_field_warning.contextual.enabled", false);
user_pref("browser.toolbars.bookmarks.visibility", "never");
user_pref("browser.urlbar.suggest.topsites", false);
user_pref("browser.urlbar.suggest.trending", false);
user_pref("browser.urlbar.trending.featureGate", false);
user_pref("browser.search.suggest.enabled", false);
user_pref("intl.accept_languages", "en");
JS
export PATH="$tmp/bin:$PATH" MOZ_ENABLE_WAYLAND=1
python3 -I -m http.server 8766 --bind 127.0.0.1 -d "$tmp/www" >/dev/null 2>&1 & server=$!
trap 'kill $server $browser $recorder $keyboard 2>/dev/null || true' EXIT
busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
firefox --new-instance --profile "$tmp/profile" http://localhost:8766/ >/dev/null 2>&1 & browser=$!
for _ in $(seq 40); do
  swaymsg -r -t get_tree | jq -e 'any(recurse(.nodes[]?); (.name//"")|startswith("Example Shop"))' >/dev/null && break
  sleep 0.5
done
# Without a permanent keyboard, the first simulated keys get lost.
wtype -s 60000 -k Shift_L & keyboard=$!
key() { wtype -s 200 "$@"; }
sleep 3
wf-recorder -y -D -c libx264 -x yuv420p -p crf=12 -f "$tmp/demo.mkv" >/dev/null 2>&1 & recorder=$!
sleep 1; start=$(date +%s.%N)
now() { LC_ALL=C awk -v a="$(date +%s.%N)" -v b="$start" 'BEGIN{printf "%.1f", a-b+0.8}'; }
caption() { local from; from=$(now); sleep "$1"; echo "$from $(now) $2" >>"$tmp/captions.tmp"; }

caption 2 "Click the field, press Super+Shift+P"
"$root/target/release/waywarden" & app=$!
caption 3 "Only logins for this site are offered"
key -k Return; wait $app || echo "filling failed"
caption 2.5 "Filled in, you press Enter"
key -M ctrl -k l -m ctrl; sleep 0.3; key "http://127.0.0.1:8766/" -k Return; sleep 1.5
caption 2 "Same page, different address"
"$root/target/release/waywarden" & app=$!
caption 3.5 "Unknown address\: a warning"
key -k Escape; wait $app || echo "warning failed"
sleep 0.5; kill -INT $recorder; wait $recorder || true
mv "$tmp/captions.tmp" "$tmp/captions"
