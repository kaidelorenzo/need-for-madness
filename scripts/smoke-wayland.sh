#!/bin/sh
# Render through a real Wayland compositor, without X11 or a physical display.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked -p nfm-game
nfm_runtime=$(mktemp -d /tmp/nfm-wayland.XXXXXX)
chmod 700 "$nfm_runtime"
export XDG_RUNTIME_DIR="$nfm_runtime"
export WAYLAND_DISPLAY=nfm-wayland
unset DISPLAY WAYLAND_SOCKET
"${NFM_WESTON:-weston}" --backend="${NFM_WESTON_BACKEND:-headless-backend.so}" \
    --shell="${NFM_WESTON_SHELL:-kiosk-shell.so}" --use-pixman \
    --width=1280 --height=720 --socket="$WAYLAND_DISPLAY" --idle-time=0 \
    --no-config --log="$nfm_runtime/weston.log" >"$nfm_runtime/stderr.log" 2>&1 &
nfm_compositor=$!
trap 'kill "$nfm_compositor" 2>/dev/null || true; wait "$nfm_compositor" 2>/dev/null || true; rm -rf "$nfm_runtime"' EXIT HUP INT TERM
nfm_attempt=0
while [ ! -S "$nfm_runtime/$WAYLAND_DISPLAY" ]; do
    nfm_attempt=$((nfm_attempt + 1))
    if [ "$nfm_attempt" -ge 60 ] || ! kill -0 "$nfm_compositor" 2>/dev/null; then
        cat "$nfm_runtime/stderr.log"
        cat "$nfm_runtime/weston.log" 2>/dev/null || true
        exit 1
    fi
    sleep 0.1
done
if [ "$#" -eq 0 ]; then set -- examples/races/smoke.toml; fi
timeout 90s target/debug/nfm-game "$@"
