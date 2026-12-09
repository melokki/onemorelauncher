# One More Launcher

A small, local-first, keyboard-driven desktop launcher. Rust + Iced, with software rendering and no webview, cloud account or plugin runtime.

**0.1.0 development — Batch 3:** real installed application discovery and launch, on top of desktop activation and single-instance IPC.

## Run

Install current stable Rust (including rustfmt and clippy). The standard-library file lock API requires Rust 1.89 or newer; resolved GUI dependencies may require a newer toolchain. `just` is optional. On Debian/Ubuntu/Pop!_OS:

```sh
sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libfontconfig1-dev libglib2.0-bin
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

Up/Down selects results (the six-row viewport follows selection); Enter or click requests the OS to open the selected application. A successful launch request dismisses the window; failure is reported in the window if still visible and in the terminal. Escape dismisses. Clicking another app after the launcher receives focus dismisses the window. Closing the window does not stop the daemon; the search is reset when it opens again.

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

Use `just toggle` to measure warm reopen without Cargo invocation. Metrics report open task completion, not first paint, and application filtering time, not end-to-end rendering or fuzzy search. Discovery timing includes worker scheduling and delivery of the completed catalogue. No search text is logged in metrics.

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

- `oml-core`: dependency-free application catalogue, ranked substring search and bounded selection viewport.
- `oml-platform`: standard-library IPC, application discovery and launch, plus macOS-only hotkey and plist integrations.
- `one-more-launcher`: Iced daemon, lifecycle, views, and theme adapter.
- `themes/`: semantic palettes.

Next: fuzzy matching and application icons. No SQLite, clipboard monitoring, background indexing, or plugin infrastructure yet.

## Application discovery (Batch 3)

- macOS: scans `~/Applications`, `/Applications`, `/System/Applications`, `/System/Library/CoreServices/Applications` and `/Network/Applications` (bounded depth; no recursive traversal inside app bundles). Reads XML and binary Info.plist using the macOS-only `plist` crate. Deduplicates bundle IDs, prioritizes user applications, excludes background-only and non-APPL bundles. Launches the exact discovered path with `/usr/bin/open -a`. This is not a full Launch Services or Spotlight catalogue; apps in other locations, Finder aliases and localized InfoPlist.strings are not covered yet.
- Linux: searches XDG application directories in precedence order, with Flatpak and Snap export directories as fallbacks. Handles desktop file IDs, Hidden, NoDisplay, OnlyShowIn, NotShowIn, TryExec, common locale fallback and basic desktop-entry escaping. Only Application entries with Exec or DBusActivatable are included. Launches via `gio launch /absolute/path.desktop` (GIO CLI, supplied by `libglib2.0-bin` on Pop!_OS). This deliberately delegates Exec field codes, quoting, terminal launch and D-Bus activation to GIO instead of building a shell command. Actual window activation depends on desktop/Wayland behavior. This is a limited metadata parser, not a complete freedesktop implementation.
- Startup performs one scan off the UI thread, including when started hidden. Reopening after 30 seconds triggers an asynchronous refresh; existing results remain available. No timer, polling, filesystem watcher or on-disk database. To force a fresh scan immediately, quit and restart. Missing directories are normal; unreadable entries/directories are counted in diagnostics.
- Search uses cached lowercase names and metadata. Exact names rank ahead of prefixes, then substrings, then metadata matches; no fuzzy typo tolerance yet. Blank search is alphabetical. Only six result widgets are constructed; arrow navigation wraps across the entire filtered list. Mouse wheel scrolling and icons are deferred. Search refresh preserves the query and selected application where possible.
- A launch runs on a short-lived worker; duplicate activation is blocked while pending. Success means the desktop launch helper accepted the request, not that the app finished starting. Search text is never evaluated or passed to a shell. Desktop entry files themselves are executable configuration and should come from trusted application installations.

### Batch 3 acceptance checks

1. Run `just fmt`, `just check`, `just test`, `just lint`, then `just bench`.
2. Verify the catalogue contains real installed applications and no Calculator/Clipboard/Settings fixtures (real installed apps with those names may still appear).
3. Search for Ghostty, Firefox or another installed app; verify Enter and clicking open the exact app. Test an app with spaces in its name.
4. Clear search and navigate beyond the first six items, including wrapping from last to first. Test no matches and Escape.
5. Reopen after 30 seconds to trigger a refresh; ensure filtering and selection remain responsive. Try installing an app and reopening after the refresh interval.
6. On Linux, test native and Flatpak entries if installed, and confirm `gio` is available. On macOS, test system and user-installed bundles.
7. Check the `application discovery` and `application filter` metrics and measure active/idle RSS using the printed PID while the daemon is still running. Compare release binary size with Batch 1 (5.3 MB on the user's Mac).

Tests cover core search ranking, selection preservation, bounded viewport and empty results; Linux desktop metadata and masking; macOS XML/binary plist parsing. Native launching is a manual check, not an automated test. This batch was prepared against Batch 2 plus the Control+Shift+Space patch. No Cargo.lock was generated here; regenerate locally and commit the updated lockfile.
