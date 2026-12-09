# One More Launcher

A small, local-first, keyboard-driven desktop launcher. Rust + Iced, with software rendering and no webview, cloud account or plugin runtime.

**0.1.0 development — Batch 2:** desktop activation and single-instance IPC. Search entries are still fixtures; no real applications are launched.

## Run

Install current stable Rust (including rustfmt and clippy). The standard-library file lock API requires Rust 1.89 or newer; resolved GUI dependencies may require a newer toolchain. `just` is optional. On Debian/Ubuntu/Pop!_OS:

```sh
sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libfontconfig1-dev
```

On macOS, install Xcode command line tools if needed (`xcode-select --install`).

```sh
cargo fmt --all
just check
just test
just lint
just build
./target/release/one-more-launcher
```

Up/Down selects results; Enter or click logs a fixture selection and dismisses. Escape dismisses. Clicking another app after the launcher receives focus dismisses the window. Closing the window does not stop the daemon; the search is reset when it opens again.

Use a **second** terminal for control commands (do not enter these into the first process's stdin):

```sh
./target/release/one-more-launcher toggle
./target/release/one-more-launcher status
./target/release/one-more-launcher quit
```

The first process runs in the foreground for development logs but does not read stdin. The daemon can also be started hidden:

```sh
./target/release/one-more-launcher start
```

| Command | Behavior |
| --- | --- |
| `open` (default) | Start visible or open/focus existing instance |
| `toggle` | Start visible or toggle current instance |
| `start` | Start hidden; existing instance unchanged |
| `close` | Dismiss without terminating |
| `status` | Check IPC response, not window visibility |
| `dark` / `light` | Select a built-in theme in the running process |
| `quit` | Request daemon shutdown |

Only open/toggle/start can create an instance. A command acknowledgement means it was queued, not that painting or shutdown has completed. After `quit`, wait for the first process to exit before restarting. A failed acknowledgement may mean the outcome is unknown; do not blindly retry toggle. `just toggle`, `just status` and `just quit` are shortcuts for the release binary. Startup flags are accepted only when creating a daemon; quit before changing them.

## Global activation

### macOS

Default shortcut: **Control+Shift+Space**. The first instance registers a native hotkey using `global-hotkey` on the GUI thread. If registration fails (for example another launcher owns it), the command interface remains available and a diagnostic is printed. Change the shortcut or disable it:

```sh
./target/release/one-more-launcher start --hotkey 'ctrl+space'
./target/release/one-more-launcher start --no-hotkey
```

These are alternative startup commands, not commands to run consecutively. Press/release events are debounced without polling. A finished `.app` bundle, accessory/Dock policy, and login-item integration are deferred; development binaries are not packaged applications. OS focus behavior, hotkey delivery when hidden and focus restoration must be tested on a real Mac.

### Linux (including Wayland)

Use a custom shortcut in your desktop's keyboard settings, executing the **absolute path** to the built executable followed by `toggle`. For example:

```text
/home/your-user/projects/one-more-launcher/target/release/one-more-launcher toggle
```

Choose a free shortcut (for example Control+Shift+Space if available). No X11 key grab, polling daemon, compositor-specific extension or portal dependency is added. XDG portal integration and packaging may be evaluated later. Placement, always-on-top and focus are compositor-controlled. The fallback is intentionally explicit; this batch does not promise native shortcut registration on Linux.

## Themes

`themes/forgejo-dark.toml` is the default (Forgejo Dark — Code Forge Refined). `themes/forgejo-light.toml` is a provisional light companion. Colors are validated and converted centrally in `theme.rs`; widget layouts do not contain RGB literals. Defaults are embedded. Start a new instance with:

```sh
./target/release/one-more-launcher --theme light
./target/release/one-more-launcher --theme themes/forgejo-dark.toml
```

Copy either file, retain all named fields, edit the hex values and start with `--theme /path/to/your-theme.toml`. Invalid, missing or unknown fields fail with a diagnostic. Runtime `dark`/`light` commands select built-in themes; external file edits require restarting with the chosen file. No persistence or theme UI yet.

## IPC and lifecycle

- Unix socket and kernel-backed advisory file lock. The lock is held for the complete daemon lifetime; stale sockets are removed only while holding it. The lock file is never deleted by the app.
- Private directory (0700), `~/Library/Caches/one-more-launcher` on macOS, `$XDG_RUNTIME_DIR/one-more-launcher` on Linux, falling back to `~/.cache/one-more-launcher`. Instances must use the same environment/runtime directory. This is local single-user IPC, not a network service or a security boundary against other processes of the same user.
- Socket path length is limited by the OS. Unusually long home/runtime paths may fail to bind with an OS error. Do not remove the socket or lock while the daemon is active.
- One blocking worker, a bounded GUI command queue, versioned fixed-size requests and acknowledgements. Invalid commands are rejected. No shell execution, periodic polling or network calls.
- Client retries connection during startup only; it never resends an already-written request.

## Performance baseline

```sh
just bench
```

Keep this first process running. It prints its PID. Open a second terminal and use the exact PID from that line (example PID below; replace it):

```sh
ps -o pid,rss,%cpu,comm -p 12345
```

Measure visible and dismissed states after settling; do not quit before measuring. RSS is in KiB; divide by 1024 for MiB. On macOS also check physical footprint using Activity Monitor. Use `top` or Activity Monitor for CPU over time. Compare after several reopen cycles.

Use `just toggle` to measure warm reopen without Cargo invocation. Metrics report open task completion, not first paint, and fixture filtering time, not end-to-end rendering or fuzzy search. No search text is logged in metrics.

```sh
time cargo build --release -p one-more-launcher
ls -lh target/release/one-more-launcher
just deps
```

For a clean compile benchmark use a fresh target directory: `time cargo build --release -p one-more-launcher --target-dir target/baseline-clean`. Re-run in the same directory for an unchanged build; make a small source edit and rebuild for incremental timing. Record OS, Rust version, CPU and cache state. Don't clear the global Cargo cache.

Targets (not verified): idle RSS <=25 MiB, active RSS <=50 MiB, warm opening <=50 ms (ultimately first paint), cached search <=5 ms, release binary <=15 MiB. Verify WGPU isn't enabled.

## Manual acceptance checks

1. Start visible, then press the shortcut or run `toggle` to close and reopen repeatedly.
2. Start a second invocation with no flags. It opens/focuses the existing window; no second daemon is started.
3. Type a search, press Escape, reopen, check that the search is empty and immediately accepts typing.
4. Click another application, check that the launcher dismisses after it had focus. Reopen from another application, check that typing reaches the search input.
5. Run `status`, `light`, `dark`, `close`, and `quit` from another terminal. Confirm first process exits on quit.
6. Start hidden and open via the shortcut or `toggle`. Confirm it does not depend on stdin.
7. Optional crash recovery: terminate only the test daemon's PID with `kill -KILL`, then launch again. Do not delete the lock or socket manually.

CI is configured for Linux and macOS. New platform tests cover command encoding, real Unix socket acknowledgement, lock exclusion, stale socket recovery and rejection of invalid input. Neither compilation nor desktop behavior has been verified in the artifact creation environment. Commit the Cargo-generated lockfile.

## Structure

- `oml-core`: dependency-free result and selection logic (substring matching for fixtures only).
- `oml-platform`: standard-library IPC and macOS-only hotkey integration.
- `one-more-launcher`: Iced daemon, lifecycle, views, and theme adapter.
- `themes/`: semantic palettes.

Next: real application discovery and launch. No SQLite, clipboard monitoring, background indexing, or plugin infrastructure yet.
