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
    cargo run --release -p oml-core --features dev-tools --example search_bench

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

# User-local desktop installation with stable CLI/login paths.
# Close Manager and quit the launcher before replacing either executable.
install-local: build
    sh packaging/install-desktop.sh target/release

# Desktop packaging smoke tests with fake binaries and a temporary HOME.
test-packaging:
    sh packaging/test-install-desktop.sh

# GUI-independent protocol and manifest tests.
test-sdk:
    cargo test -p oml-plugin-sdk

# Native process/protocol tests; fixture is never installed.
test-runtime:
    cargo test -p oml-plugin-runtime --features test-peer

# Launcher search and static activation tests (does not install plugins).
test-plugin-search:
    cargo test -p one-more-launcher plugins::tests
    cargo test -p one-more-launcher activation::tests

# Developer-only native peer for manual UI smoke tests.
build-plugin-fixture:
    cargo build -p oml-plugin-runtime --features test-peer --bin oml-runtime-test-peer

# Optimized developer tools, isolated from normal release build artifacts.
build-dev:
    cargo build --release --target-dir target/dev-tools -p one-more-launcher -p one-more-launcher-manager --features one-more-launcher/dev-tools,one-more-launcher-manager/dev-tools

# Installs developer binaries to the usual paths. Close both apps first.
install-dev: build-dev
    sh packaging/install-desktop.sh target/dev-tools/release

check-dev:
    cargo check --workspace --all-targets --features one-more-launcher/dev-tools,one-more-launcher-manager/dev-tools
    cargo test --workspace --features one-more-launcher/dev-tools,one-more-launcher-manager/dev-tools
    cargo clippy --workspace --all-targets --features one-more-launcher/dev-tools,one-more-launcher-manager/dev-tools -- -D warnings

# Static schema and private settings persistence.
test-plugin-settings:
    cargo test -p oml-plugin-sdk -p oml-plugin-config

# Local package lifecycle without GUI or plugin execution.
test-plugin-management:
    cargo test -p one-more-launcher-manager local_plugins::tests

# Validate source catalogue parsing and cancellation without contacting GitHub.
test-marketplace:
    cargo test -p one-more-launcher-manager marketplace::tests

# Artwork authors only. Normal installs use the committed generated assets.
render-branding:
    sh packaging/render-branding.sh
