# Open the menu, or launch a race directly when a config is supplied.
run config="":
    cargo run --locked -p nfm-game -- {{ if config == "" { "" } else { quote(config) } }}

# Run simulation and cooperative rollback tests without graphics or networking.
test-sim:
    cargo test --locked -p nfm-sim

# Camera, scene, display and graphics settings tests without networking.
test-rendering:
    cargo test --locked -p nfm-game -- presentation:: display:: menu::settings:: settings_modal_preserves_preview fullscreen_settings resolution_uses_physical

# Opt in on hosts with IPv4/IPv6 loopback, localhost resolution and local sockets.
test-game-network:
    cargo test --locked -p nfm-game -- --ignored ::network_ --test-threads=1

# Start the configured number of clients in separate terminals.
server config="examples/races/multiplayer.toml":
    cargo run --locked -p nfm-server -- {{quote(config)}}

join config="examples/races/client.toml":
    cargo run --locked -p nfm-game -- {{quote(config)}}

test:
    cargo test --locked --workspace

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace

oracle:
    cargo run --locked -p nfm-tools -- oracle

# Refresh compatible resolutions. Pinned manifest/toolchain upgrades need review.
update:
    cargo update

# Physics regression checks, including checked-in Java fixtures and real assets.
physics-check:
    cargo test --locked -p nfm-sim -p nfm-content --features nfm-sim/legacy-oracle --no-fail-fast --quiet

# Optional measurements. A different endpoint across rates is not a test failure.
# Pass an exact report/module name for an existing contact or rough-road investigation.
physics-report filter="rate_reports":
    cargo test --locked -p nfm-sim --features nfm-sim/legacy-oracle --lib {{quote(filter)}} -- --ignored --nocapture --test-threads=1
