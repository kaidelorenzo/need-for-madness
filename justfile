# Run directly into the race. No menus.
run config="":
    cargo run --locked -p nfm-game -- {{ if config == "" { "" } else { quote(config) } }}

# Run simulation and cooperative rollback tests without graphics or networking.
test-sim:
    cargo test --locked -p nfm-sim

# Start the configured number of clients in separate terminals.
server config="examples/races/multiplayer.toml":
    cargo run --locked -p nfm-server -- {{quote(config)}}

join config="examples/races/multiplayer.toml":
    cargo run --locked -p nfm-game -- {{quote(config)}}

test:
    cargo test --locked --workspace

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace

oracle:
    cargo run --locked -p nfm-tools -- oracle

# Render through a temporary native Wayland compositor on Linux.
smoke:
    sh scripts/smoke-wayland.sh

# Refresh compatible resolutions. Pinned manifest/toolchain upgrades need review.
update:
    cargo update
