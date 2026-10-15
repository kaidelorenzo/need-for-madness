# Run directly into the race. No menus.
run players="2":
    cargo run --locked -p nfm-game -- --players {{players}}

# Run simulation and cooperative rollback tests without graphics or networking.
test-sim:
    cargo test --locked -p nfm-sim

# Start the configured number of clients in separate terminals.
server address="127.0.0.1:3456" players="2" route="relay":
    cargo run --locked -p nfm-server -- {{address}} --players {{players}} --route {{route}}

join address="127.0.0.1:3456":
    cargo run --locked -p nfm-game -- --connect {{address}}

test:
    cargo test --locked -p nfm-sim -p nfm-net -p nfm-content

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo test --locked --workspace

oracle:
    cargo run --locked -p nfm-tools -- oracle

# The managed cloud image uses user-local graphics/runtime libraries.
cloud-smoke:
    sh tools/cloud/smoke.sh

# Refresh compatible resolutions. Pinned manifest/toolchain upgrades need review.
update:
    cargo update
