#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
. ./tools/cloud/env.sh
cargo build --locked -p nfm-game
smoke_dir=$(mktemp -d /tmp/nfm-display.XXXXXX)
/workspace/sysroot/usr/bin/Xvfb -displayfd 3 -screen 0 1280x720x24 -nolisten tcp -ac 3>"$smoke_dir/display" >"$smoke_dir/xvfb.log" 2>&1 &
smoke_display_pid=$!
trap 'kill "$smoke_display_pid" 2>/dev/null || true; rm -rf "$smoke_dir"' EXIT HUP INT TERM
smoke_attempt=0
while [ ! -s "$smoke_dir/display" ]; do
    smoke_attempt=$((smoke_attempt + 1))
    if [ "$smoke_attempt" -ge 50 ]; then cat "$smoke_dir/xvfb.log"; exit 1; fi
    sleep 0.1
done
export DISPLAY=":$(cat "$smoke_dir/display")"
if [ "$#" -eq 0 ]; then set -- configs/smoke.toml; fi
timeout 90s target/debug/nfm-game "$@"
