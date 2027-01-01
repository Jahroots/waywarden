#!/usr/bin/env bash
# Real browser, menu, GNOME Shell and extension in a container without network. Only rbw is simulated, with a made-up login.
# Needs a graphics card (/dev/dri).
# Usage: tests/gnome/run.sh [firefox|chromium] [keyboard layout]. Needs podman; the image (3.3 GB) is built once.
set -eu
cd "$(dirname "$0")/../.."
cargo build -q
podman image exists waywarden-gnome || podman build -t waywarden-gnome tests/gnome
exec podman run --rm --init --network none --device /dev/dri --shm-size 1g --timeout 110 -v "$PWD":/w:ro -e ROUNDS \
  -e LANG=C.UTF-8 -e BROWSER_NAME="${1:-firefox}" -e LAYOUT="${2:-fr}" waywarden-gnome \
  dbus-run-session -- bash /w/tests/gnome/inside.sh 2>/dev/null
