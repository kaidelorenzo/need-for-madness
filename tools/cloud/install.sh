#!/bin/sh
# User-local setup for the managed Debian cloud image; no root/system writes.
set -eu
cd "$(dirname "$0")/../.."
export CARGO_HOME=/workspace/.cargo
export RUSTUP_HOME=/workspace/.rustup
export PATH="/workspace/.cargo/bin:$PATH"
rust_version=$(sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)
test -n "$rust_version"
if ! command -v rustup >/dev/null 2>&1; then
    curl --fail --show-error --silent --location https://sh.rustup.rs --output /tmp/nfm-rustup.sh
    sh /tmp/nfm-rustup.sh -y --no-modify-path --profile minimal --default-toolchain "$rust_version"
fi
rustup toolchain install "$rust_version" --profile minimal --component rustfmt,clippy
if ! command -v just >/dev/null 2>&1 || [ "$(just --version)" != "just $(cat tools/just-version)" ]; then
    cargo install just --version "$(cat tools/just-version)" --locked
fi
if [ ! -f /workspace/sysroot/usr/lib/x86_64-linux-gnu/libwayland-client.so ] ||
    [ ! -f /workspace/sysroot/usr/lib/x86_64-linux-gnu/libffi.so ] ||
    [ ! -f /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/libffi.pc ] ||
    [ ! -x /workspace/sysroot/usr/bin/weston ] ||
    [ ! -f /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/wayland-client.pc ] ||
    [ ! -x /workspace/sysroot/usr/bin/Xvfb ] ||
    [ ! -x /workspace/sysroot/usr/lib/jvm/java-21-openjdk-amd64/bin/javac ] ||
    [ ! -f /workspace/sysroot/usr/share/vulkan/icd.d/lvp_icd.json ] ||
    [ ! -f /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/alsa.pc ]; then
    mkdir -p /workspace/.apt/lists/partial /workspace/.apt/cache/archives/partial /workspace/.apt/downloads /workspace/sysroot
    cat > /workspace/.apt/sources.list <<'SOURCES'
deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://deb.debian.org/debian trixie main
deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] https://security.debian.org/debian-security trixie-security main
SOURCES
    apt_local() {
        apt-get -o Dir::Etc::sourcelist=/workspace/.apt/sources.list -o Dir::Etc::sourceparts=- -o Dir::State::lists=/workspace/.apt/lists -o Dir::Cache=/workspace/.apt/cache "$@"
    }
    apt_local update
    (
        cd /workspace/.apt/downloads
        apt_local download libwayland-dev libwayland-bin libwayland-client0 libwayland-server0 libwayland-cursor0 libwayland-egl1 libffi-dev libffi8 weston libweston-14-0 libasound2-dev libasound2t64 libasound2-data openjdk-21-jdk-headless xvfb xauth xserver-common libxfont2 libvulkan-dev mesa-vulkan-drivers libllvm19 libdrm-amdgpu1 libxcb-dri3-0 libxcb-present0 libxcb-sync1 libxshmfence1 libx11-dev libxkbcommon-dev libxi-dev libxrandr-dev libxcursor-dev libxinerama-dev
        for archive in ./*.deb; do dpkg-deb --extract "$archive" /workspace/sysroot; done
    )
fi
# Keep ALSA metadata pointed at the user-local libraries, without a global sysroot.
sed -i 's|^prefix=/usr$|prefix=/workspace/sysroot/usr|' /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/alsa.pc
for metadata in /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/wayland-*.pc /workspace/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig/libffi.pc; do
    sed -i 's|^prefix=/usr$|prefix=/workspace/sysroot/usr|' "$metadata"
done
. ./tools/cloud/env.sh
mkdir -p /workspace/.cache/mesa
if [ ! -d reference/multiplayer-java/.git ]; then
    mkdir -p reference
    git init reference/multiplayer-java
    git -C reference/multiplayer-java remote add origin https://github.com/catb0t/need-for-madness-source.git
    git -C reference/multiplayer-java fetch --depth 1 origin f0874f99c6630085da1d57a51874f68a712a8908
    git -C reference/multiplayer-java checkout --detach f0874f99c6630085da1d57a51874f68a712a8908
fi
test "$(git -C reference/multiplayer-java rev-parse HEAD)" = f0874f99c6630085da1d57a51874f68a712a8908
cargo fetch --locked
cargo build --locked -p nfm-game
cargo test --locked -p nfm-sim -p nfm-net -p nfm-content
cargo run --locked -p nfm-tools -- oracle
