# Run directly into the race. No menus.
run config="race.toml":
    cargo run --locked -p nfm-game -- {{quote(config)}}

# Run simulation and cooperative rollback tests without graphics or networking.
test-sim:
    cargo test --locked -p nfm-sim

# Start the configured number of clients in separate terminals.
server config="configs/multiplayer.toml":
    cargo run --locked -p nfm-server -- {{quote(config)}}

join config="configs/multiplayer.toml":
    cargo run --locked -p nfm-game -- {{quote(config)}}

test:
    cargo test --locked --workspace

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace

oracle:
    cargo run --locked -p nfm-tools -- oracle

# The managed cloud image uses user-local graphics/runtime libraries.
cloud-smoke:
    sh tools/cloud/smoke.sh

# Render via native Wayland in the managed cloud environment.
cloud-smoke-wayland:
    sh tools/cloud/smoke-wayland.sh

# Refresh compatible resolutions. Pinned manifest/toolchain upgrades need review.
update:
    cargo update
