# One More Launcher

A small, local-first, keyboard-driven desktop launcher. Rust + Iced, with software rendering and no webview, cloud account or plugin runtime.

**0.1.0 foundation prototype** — fixture search, not yet a real application launcher.

## Run

Install current stable Rust (including rustfmt and clippy). `just` is optional. On Debian/Ubuntu/Pop!_OS, the native development packages below cover common X11/Wayland/font build requirements:

```sh
sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libfontconfig1-dev
```

On macOS, install the Xcode command line tools if needed (`xcode-select --install`). Launch from a terminal:

```sh
cargo run -p one-more-launcher
# or
just run
```

Use Up/Down to select, Enter or click to log a fixture selection and close the window, and Escape to dismiss. The daemon stays alive. In the launching terminal, type `open`, `close`, `toggle`, `dark`, `light`, `help` or `quit` followed by Enter. End-of-file exits the prototype. Ctrl+C also stops it. The terminal is a temporary development control path, **not** the intended production interface. Batch 2 replaces it with real activation and single-instance IPC. Do not start it as a login item yet.

## Themes

`themes/forgejo-dark.toml` is the default (based on the Forgejo Dark — Code Forge Refined editor palette). `themes/forgejo-light.toml` is a provisional light companion. All named colors are validated and converted centrally in `theme.rs`; widget layouts never contain hardcoded RGB colors. Both defaults are embedded for distribution. To change the theme without editing Rust or recompiling an already-built binary, pass a theme file:

```sh
cargo run -p one-more-launcher -- --theme light
cargo run -p one-more-launcher -- --theme themes/forgejo-dark.toml
```

Copy either file, retain all named fields, edit the hex values and start with `--theme /path/to/your-theme.toml`. Invalid, missing or unknown fields fail with a diagnostic. Theme changes via the console select built-in themes; external file edits require restarting with the chosen file. No persistence or theme UI in this batch.

## Development

```sh
cargo fmt --all
just check
just test
just lint
just build
```

The archive has no generated Cargo.lock because dependency resolution requires Cargo and access to crates.io. The first Cargo command generates it; commit it to version control as an application lockfile. CI is configured for Linux and macOS but has not been run on this archive.

## Performance baseline

```sh
just bench
```

In the console, use `close` and `open` repeatedly. Metrics report the time from the open task request to its completion (not time to first paint) and fixture filtering time (not fuzzy search or end-to-end rendering). They contain no search text. The program itself has no periodic polling or network calls; underlying window-system and Iced activity should be profiled separately.

To measure build time and size, in a normal shell:

```sh
time cargo build --release -p one-more-launcher
ls -lh target/release/one-more-launcher
```

For an isolated clean compile measurement, use a fresh target directory: `time cargo build --release -p one-more-launcher --target-dir target/baseline-clean`. Re-run in the same target directory for an unchanged build; make a small source edit and rebuild for incremental timing. Report Rust version, OS, CPU and cache state. Do not clear the global Cargo cache.

For idle and visible memory/CPU, in a second terminal find the PID with `pgrep -f 'target/release/one-more-launcher'` and use `ps -o pid,rss,%cpu,comm -p PID`. RSS is reported in KiB on both platforms; divide by 1024 for MiB. Compare samples after the window settles, after dismissal and after several reopen cycles. CPU from `ps` is not a precise instantaneous idle measurement; use `top` or Activity Monitor as appropriate. On Linux, RSS includes shared pages; on macOS, inspect physical footprint in Activity Monitor as well. On Wayland, window centering, always-on-top and focus are compositor-controlled. Real native behavior needs manual testing.

Initial targets (not measurements): idle <=25 MB, active <=50 MB, warm visible opening <=50 ms, cached application search <=5 ms, release binary <=15 MB. The current fixture metrics cannot prove these targets. `just deps` shows resolved features; verify no WGPU renderer was selected. Avoid introducing further features until the foundation is measured.

## Structure

- `oml-core`: dependency-free result and selection logic (substring matching for fixtures only).
- `oml-platform`: dependency-free temporary development control commands.
- `one-more-launcher`: Iced daemon, lifecycle, views, and theme adapter.
- `themes/`: semantic palettes.

Next: single-instance IPC, desktop activation, global shortcuts, focus behavior; then application discovery and real fuzzy matching. No SQLite, clipboard monitoring, background indexing, or plugin infrastructure yet.
