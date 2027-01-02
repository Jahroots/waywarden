#!/bin/sh
# Tries waywarden on a Mac with a made-up vault: the real rbw is never called.
# Serves a login page on localhost, then waits for Control+Option+P until Ctrl+C.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked
dir=$(mktemp -d)
mkdir "$dir/bin"
cat > "$dir/bin/rbw" <<'RBW'
#!/bin/sh
site=http://localhost:8765
case $1 in
list) echo '[{"id":"1","name":"Made-up site","user":"alice é€@example.com","uris":["'$site'"],"type":"Login"},
  {"id":"2","name":"Other site","user":"bob","uris":["https://example.org"],"type":"Login"}]' ;;
get) [ "$3" = 1 ] && uri=$site || uri=https://example.org
  echo '{"data":{"username":"alice é€@example.com","password":"Made-up-é€@#{}$<>","totp":"x","uris":[{"uri":"'$uri'","match_type":null}]}}' ;;
code) echo 123456 ;;
esac
RBW
chmod +x "$dir/bin/rbw"
cat > "$dir/index.html" <<'HTML'
<!doctype html><meta charset=utf-8><title>waywarden test</title>
<h2>Made-up login</h2>
<p><input id=u size=40 placeholder="username: click here"> <p><input id=p type=password size=40 placeholder=password>
<p><input id=c size=40 placeholder="2FA code">
<p>Username: <b id=ru>empty</b> <p>Password: <b id=rp>empty</b> <p>Code: <b id=rc>empty</b>
<script>
const watch = (field, out, wanted) => field.oninput = () =>
  out.textContent = field.value === wanted ? 'CORRECT' : `not right yet (${field.value.length} characters)`;
watch(u, ru, 'alice é€@example.com'); watch(p, rp, 'Made-up-é€@#{}$<>'); watch(c, rc, '123456');
</script>
HTML
python3 -m http.server 8765 --bind 127.0.0.1 --directory "$dir" >/dev/null 2>&1 &
server=$!
trap 'kill $server; rm -r "$dir"' EXIT
trap 'exit 1' INT TERM
echo "Open http://localhost:8765 (known) and http://127.0.0.1:8765 (not in the vault) in each browser."
PATH="$dir/bin:$PATH" target/release/waywarden serve
