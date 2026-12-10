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
    cargo build --release -p one-more-launcher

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

# Companion Manager commands (available after Batch 8).
settings:
    ./target/release/one-more-launcher settings

marketplace:
    ./target/release/one-more-launcher marketplace
