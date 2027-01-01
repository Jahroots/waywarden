#!/usr/bin/env bash
# Real browser, menu, KWin and portal in a container without network. Only rbw is simulated, with a made-up login.
# Needs a graphics card (/dev/dri): without one, Firefox believes its window is hidden.
# Usage: tests/kde/run.sh [firefox|chromium] [keyboard layout]. Needs podman; the image (3.6 GB) is built once.
set -eu
cd "$(dirname "$0")/../.."
cargo build -q
podman image exists waywarden-kde || podman build -t waywarden-kde tests/kde
exec podman run --rm --init --network none --device /dev/dri --shm-size 1g --timeout 110 -v "$PWD":/w:ro \
  -e BROWSER_NAME="${1:-firefox}" -e ROUNDS -e LAYOUT="${2:-fr}" waywarden-kde bash -c '
  export XDG_RUNTIME_DIR=$(mktemp -d); mkdir -p ~/.config
  printf "[Layout]\nLayoutList=%s\nUse=true\n" "$LAYOUT" >~/.config/kxkbrc
  printf "#!/bin/bash\nbash /w/tests/kde/inside.sh >/tmp/out 2>&1; echo \$? >/tmp/status\n" >/tmp/session; chmod +x /tmp/session
  dbus-run-session -- kwin_wayland --virtual --width 1000 --height 700 --no-lockscreen \
    --exit-with-session /tmp/session >/tmp/kwin.log 2>&1
  cat /tmp/out || tail -n 20 /tmp/kwin.log
  exit "$(cat /tmp/status || echo 1)"'
