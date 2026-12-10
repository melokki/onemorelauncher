default:
    @just --list

run *args:
    cargo run -p one-more-launcher -- {{args}}

check:
    cargo check --workspace --all-targets

test:
    cargo test --workspace

lint:
    cargo clippy --workspace --all-targets -- -D warnings

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

build:
    cargo build --release -p one-more-launcher -p one-more-launcher-manager

bench:
    cargo run --release -p one-more-launcher -- --metrics

deps:
    cargo tree -p one-more-launcher -e features

# Run only after `just build` or `just bench`.
toggle:
    ./target/release/one-more-launcher toggle

status:
    ./target/release/one-more-launcher status

quit:
    ./target/release/one-more-launcher quit

# Repeatable core-only search benchmark, independent of desktop rendering.
bench-search:
    cargo run --release -p oml-core --example search_bench

# Clear local usage history through the running daemon.
reset-history:
    ./target/release/one-more-launcher reset-history

# Validate and apply saved live preferences in the resident launcher.
reload-config:
    ./target/release/one-more-launcher reload-config

# Measure resident startup with no search window.
bench-hidden:
    cargo run --release -p one-more-launcher -- start --metrics

# Companion Manager commands (run just build first).
settings:
    ./target/release/one-more-launcher settings

marketplace:
    ./target/release/one-more-launcher marketplace

run-manager *args:
    cargo run -p one-more-launcher-manager -- {{args}}

bench-manager *args:
    cargo run --release -p one-more-launcher-manager -- {{args}}

# Assert the resident launcher and the on-demand Manager stay independent.
check-boundaries:
    cargo test -p one-more-launcher-manager --test boundaries

# Local development installation, with stable paths for desktop login startup.
# Quit BOTH installed and development instances before replacing binaries.
install-local: build
    install -d "$HOME/.local/bin"
    install -m 755 target/release/one-more-launcher "$HOME/.local/bin/one-more-launcher"
    install -m 755 target/release/one-more-launcher-manager "$HOME/.local/bin/one-more-launcher-manager"
    @echo 'Installed. Open ~/.local/bin/one-more-launcher-manager to complete setup.'

# GUI-independent protocol and manifest tests.
test-sdk:
    cargo test -p oml-plugin-sdk
