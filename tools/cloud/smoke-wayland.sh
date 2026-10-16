#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
. ./tools/cloud/env.sh
export NFM_WESTON=/workspace/sysroot/usr/bin/weston
export WESTON_MODULE_MAP="headless-backend.so=/workspace/sysroot/usr/lib/x86_64-linux-gnu/libweston-14/headless-backend.so;kiosk-shell.so=/workspace/sysroot/usr/lib/x86_64-linux-gnu/weston/kiosk-shell.so;"
export LD_LIBRARY_PATH="/workspace/sysroot/usr/lib/x86_64-linux-gnu/weston:$LD_LIBRARY_PATH"
exec sh tools/smoke-wayland.sh "$@"
