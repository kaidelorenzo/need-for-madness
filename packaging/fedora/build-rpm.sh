#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
out="$PWD/target/fedora"
mkdir -p "$out/SOURCES"
cargo build --locked --release --target-dir target -p nfm-nearby --features wifi-direct-helper --bin nfm-wifi-direct
cp target/release/nfm-wifi-direct LICENSE packaging/fedora/*.{service,conf,policy} "$out/SOURCES/"
rpmbuild -bb --define "_topdir $out" packaging/fedora/nfm-wifi-direct.spec
