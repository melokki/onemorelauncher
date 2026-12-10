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
| `quit` | Stop launcher and Manager |

Only open/toggle/start can create an instance. A command acknowledgement means it was queued, not that painting or shutdown has completed. Since Batch 20, `quit` waits for both instance locks to release (bounded timeouts). A failed acknowledgement may mean the outcome is unknown; do not blindly retry toggle. `just toggle`, `just status` and `just quit` are shortcuts for the release binary. Startup flags are accepted only when creating a daemon; quit before changing them.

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

`themes/forgejo-dark.ron` is the default (Forgejo Dark — Code Forge Refined). `themes/forgejo-light.ron` is a provisional light companion. Colors are validated and converted centrally in `theme.rs`; widget layouts do not contain RGB literals. Defaults are embedded. Start a new instance with:

```sh
./target/release/one-more-launcher --theme light
./target/release/one-more-launcher --theme themes/forgejo-dark.ron
```

Copy either file, retain all named fields, edit the hex values and start with `--theme /path/to/your-theme.ron`. Invalid, missing or unknown fields fail with a diagnostic. Runtime `dark`/`light` commands select built-in themes; external file edits require restarting with the chosen file. Persistent preferences can now be edited in config.ron; see Batch 6 below.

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

Use `just toggle` to measure warm reopen without Cargo invocation. Metrics report open task completion, not first paint, and application filtering time (including fuzzy matching), not end-to-end rendering. Discovery timing includes worker scheduling and delivery of the completed catalogue. No search text is logged in metrics.

```sh
time cargo build --release -p one-more-launcher
ls -lh target/release/one-more-launcher
just deps
```

For a clean compile benchmark use a fresh target directory: `time cargo build --release -p one-more-launcher --target-dir target/baseline-clean`. Re-run in the same directory for an unchanged build; make a small source edit and rebuild for incremental timing. Record OS, Rust version, CPU and cache state. Don't clear the global Cargo cache.

Targets (not verified for Batch 4): idle memory <=25 MiB, active memory <=50 MiB (macOS physical footprint via `vmmap -summary PID`; Linux RSS/PSS recorded separately), warm opening <=50 ms (ultimately first paint), cached search <=5 ms, release binary <=15 MiB. Verify WGPU isn't enabled.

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

- `oml-core`: application catalogue, nucleo fuzzy matching, grapheme-aware match highlighting and bounded selection viewport.
- `oml-platform`: standard-library IPC, application discovery and launch, plus macOS-only hotkey and plist integrations.
- `one-more-launcher`: Iced daemon, lifecycle, views, and theme adapter.
- `themes/`: semantic palettes.

Next: inline calculator. No SQLite, clipboard monitoring, background indexing, or plugin infrastructure yet.

## Application discovery (Batch 3)

- macOS: scans `~/Applications`, `/Applications`, `/System/Applications`, `/System/Library/CoreServices/Applications` and `/Network/Applications` (bounded depth; no recursive traversal inside app bundles). Reads XML and binary Info.plist using the macOS-only `plist` crate. Deduplicates bundle IDs, prioritizes user applications, excludes background-only and non-APPL bundles. Launches the exact discovered path with `/usr/bin/open -a`. This is not a full Launch Services or Spotlight catalogue; apps in other locations, Finder aliases and localized InfoPlist.strings are not covered yet.
- Linux: searches XDG application directories in precedence order, with Flatpak and Snap export directories as fallbacks. Handles desktop file IDs, Hidden, NoDisplay, OnlyShowIn, NotShowIn, TryExec, common locale fallback and basic desktop-entry escaping. Only Application entries with Exec or DBusActivatable are included. Launches via `gio launch /absolute/path.desktop` (GIO CLI, supplied by `libglib2.0-bin` on Pop!_OS). This deliberately delegates Exec field codes, quoting, terminal launch and D-Bus activation to GIO instead of building a shell command. Actual window activation depends on desktop/Wayland behavior. This is a limited metadata parser, not a complete freedesktop implementation.
- Startup performs one scan off the UI thread, including when started hidden. Reopening after 30 seconds triggers an asynchronous refresh; existing results remain available. No timer, polling, filesystem watcher or on-disk database. To force a fresh scan immediately, quit and restart. Missing directories are normal; unreadable entries/directories are counted in diagnostics.
- Search refresh preserves the query and selected application where possible. Batch 4 extends search and result rendering as described below.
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


## Search and application icons (Batch 4)

- `nucleo-matcher` ranks non-contiguous name matches. Exact names, name prefixes and contiguous name matches stay ahead of fuzzy names; keyword/description matches remain available below name matches. Input is treated as ordinary text, not a query DSL. Matching is not spell correction. Blank search is alphabetical until the first recorded launch; Batch 5 adds local usage ranking.
- Matching name fragments are highlighted in the existing Forgejo bright-accent color. Highlighting uses grapheme boundaries; text is truncated safely. Metadata-only matches have no name highlights. Native icons occupy 30 logical pixels, with a two-line result layout. The window is now 620×448 logical pixels to fit six rows.
- Mouse wheel and trackpad gestures move the selection and bounded viewport; wheel navigation clamps at the ends. Arrow keys still wrap. No scrollbar or list of hundreds of widgets. Scroll events anywhere in the launcher window navigate results.
- macOS icons: NSWorkspace's iconForFile on a short-lived worker, with a local autorelease pool, native 64×64 bitmap drawing and small PNG decoding. Linux icons: the main desktop entry's Icon field, GTK settings when available, freedesktop lookup and export fallbacks. PNG is decoded directly; SVG is optional via the system `rsvg-convert` (`sudo apt install librsvg2-bin` if desired on Pop!_OS). XPM and unusual icon formats, complete COSMIC theme detection and live icon updates are not implemented. Missing or unsupported icons render a themed initial placeholder. Icon failures are nonfatal.
- Only visible results request icons, never a full catalogue preload. At most one icon worker processes one path at a time; the selected result has priority and each icon is delivered immediately. Results are associated with their exact application path, including if the query changes while loading. A 48-entry LRU retains RGBA thumbnails at no more than 64×64 pixels, including negative entries. Maximum raw retained pixel payload: 48 × 64 × 64 × 4 = 786432 bytes (0.75 MiB); this excludes renderer copies, OS caches, matcher state and temporary decoding allocations. Cache entries remain until eviction or daemon restart. No persistent icon cache, new background service, or polling timer.
- Iced uses `image-without-codecs` with software rendering. Only PNG codecs are directly enabled on each target; no default image codecs or WGPU requested. AppKit bindings are macOS-only; freedesktop lookup is Linux-only. The narrowly scoped native macOS icon bridge is the only unsafe-code exception.

### Batch 4 validation

```sh
just fmt
just check
just test
just lint
just bench-search
just bench
```

1. Search for `gsty` (Ghostty), `ffx` (Firefox) or `vsc` (Visual Studio Code) if installed; check name match highlights and ranking. Exact names should beat fuzzy ones. Try metadata search, empty search and no matches.
2. Scroll over the list, navigate using arrows, and activate via Enter or click. Quickly change the query while icons are loading; verify icons and launches correspond to the displayed app. Test light/dark commands and reopen repeatedly.
3. Check `[metrics] icon cache` never exceeds 48 and distinguish loaded from unavailable entries; inspect the per-icon load duration; inspect the `application filter` duration. Run `just bench-search` for 900 synthetic samples across 256 apps, independent of GUI timing. This is not a benchmark of actual installed applications or first paint.
4. On macOS, use `vmmap -summary <printed PID>` in a separate terminal while visible, then dismissed. On Linux, compare RSS and PSS if available. Compare release size with 5.8 MB and previously measured macOS physical footprint 9.64 MiB (prior run, window state not established). The cache payload bound is not a total-memory guarantee.
5. Missing Linux SVG conversion falls back to initial placeholders. To test SVG support, install `librsvg2-bin` if needed and restart the daemon. Do not install any extra package on macOS.

This patch was generated against the original Batch 3 source. Compilation, native icon rendering and performance have not been verified in the artifact creation environment. Update and commit Cargo.lock after local checks.

## Batch 4.1 — Icon rendering regression

Replaces the full-resolution multi-representation TIFF export on macOS with a fixed 64×64 native bitmap, then decodes only that small PNG. The AppKit bridge is the only location permitted to use unsafe code. Icons are delivered individually; the current query determines the next request. The 48-entry cache remains unchanged.

Stop the old daemon before rebuilding (`just quit`), run `just fmt`, `just check`, `just test`, `just lint`, then `just bench`. Search for several apps, including Finder, and check `[metrics] icon ... loaded` versus `unavailable`. Inspect the new process with `vmmap -summary <PID>` before and after searching. Peak physical footprint is a lifetime high-water mark, so restart between comparisons. The native integration test checks Finder's thumbnail has visible pixels and correct dimensions on macOS. No measured improvement is claimed until the patch is run on the target machine.


## Batch 5 — Local application ranking

- Blank search orders installed applications by a bounded usage score; unused and fully decayed applications retain alphabetical order. No applications outside the existing catalogue appear. The same score (0–24 points) is added to fuzzy relevance within each existing match tier, never across exact/prefix/substring/fuzzy/metadata tiers. The score combines up to 14 recency points (losing two per elapsed day) and up to 10 frequency points (the effective launch count halves for each full week since last launch). Each recorded launch updates the decayed count, capped at 64. No clock-dependent background worker: score is recalculated when filtering or reopening.
- The daemon records a launch only when the OS launch helper returns success. This is acceptance of the launch request, not proof the application finished starting. Launches outside One More Launcher are not monitored. Successful late results after a window closes still count, unless the history was reset while the launch was pending. A launch completion does not reorder the current visible selection; the next query or reopen uses the updated history.
- History is keyed by the exact installed application path (not name). Moving an application can lose its old ranking. Non-UTF-8 paths can be launched but are not recorded. Up to 512 paths are retained; oldest last-used entry is evicted at capacity. No stored search terms, clipboard content, network calls, extra daemon threads, or new external crates (the core now uses existing workspace serde).
- macOS: `~/Library/Application Support/one-more-launcher/usage.ron`. Linux: `$XDG_STATE_HOME/one-more-launcher/usage.ron` or `~/.local/state/one-more-launcher/usage.ron`. The directory must be private and non-symlink (0700); files are created with 0600 permissions. A versioned RON file is read once at startup (maximum 4 MiB). Each accepted launch writes a small snapshot synchronously using a same-directory temporary file, file sync and atomic rename. The primary daemon is the only writer. A sudden power loss can still lose the last update; the directory is not synced. Failed writes are reported on the terminal; session ranking remains available. Invalid or unsupported history is preserved and persistence is disabled until explicit reset; no silent overwrite.
- `just reset-history` or `one-more-launcher reset-history` sends the running daemon a reset request. IPC acknowledgement means accepted for processing; check daemon output for confirmation. Reset clears the in-memory history and writes an empty snapshot; persistence failure is reported separately. An explicit reset may replace a malformed or newer history file. The command requires the daemon to be running. Do not delete the data file while the daemon is active.
- The result counter now uses the existing semantic `secondary` color, resolving the unused palette field warning while retaining custom theme compatibility. The window layout, shortcut and icon cache are unchanged.

### Batch 5 validation

1. Stop the old daemon (`just quit`), apply the patch, run `just fmt`, `just check`, `just test`, `just lint` and `just bench-search`. The core-only benchmark now seeds usage history for 128 of 256 synthetic applications before measuring 900 searches.
2. Start `just bench`, launch two different apps several times (e.g. Ghostty and Firefox), then reopen the launcher. Blank search should prefer recently/frequently launched apps. An exact typed match must still win over a popular fuzzy result. Confirm Enter and click launch the selected application.
3. Quit and restart; check the same suggestions remain and `[metrics] usage history` reports saved entries. On macOS, inspect the TOML file at the path above if desired.
4. From another terminal, run `just reset-history`, wait for `Usage history cleared.` in daemon output, and reopen. Ranking must return to alphabetical. Quit/restart and check the reset persisted.
5. Measure `vmmap -summary <PID> | grep 'Physical footprint'` after searching on a fresh process, and check the release binary. The Batch 4.1 baseline is 6.6 MB; the previous icon memory peak still needs fresh-process verification. Compilation and native measurements are not verified in the artifact creation environment.

## Batch 6 — Shared configuration and RON migration

`oml-config` is a GUI-independent shared crate for the future Manager and launcher. It owns versioned preferences, the theme schema, paths, bounded reads and atomic writes. No change to layout, icon loading, activation keys or default ranking. No Manager or tray integration yet.

### Paths

- macOS preferences: `~/Library/Application Support/one-more-launcher/config.ron`.
- Linux preferences: `${XDG_CONFIG_HOME:-$HOME/.config}/one-more-launcher/config.ron`.
- macOS usage: `~/Library/Application Support/one-more-launcher/usage.ron`.
- Linux usage: `${XDG_STATE_HOME:-$HOME/.local/state}/one-more-launcher/usage.ron`.

Only absolute XDG paths are accepted; relative values fall back to HOME. The app creates private directories (0700) and files (0600). Existing configuration/state files must be private regular files. Atomic replacement uses a same-directory temporary file, file sync and rename; directory sync is not performed. Concurrent arbitrary manual editors are not coordinated; Manager write coordination is deferred.

Preferences are created on first daemon startup, and malformed or unsupported files cause a startup error without being replaced. Example:

```ron
(
    version: 1,
    general: (
        launch_at_login: false,
        show_tray_icon: true,
        dismiss_on_focus_loss: true,
        onboarding_completed: false,
    ),
    appearance: (theme: "forgejo-dark"),
    shortcuts: (toggle_launcher: "ctrl+shift+space"),
    search: (personalized_ranking: true),
)
```

Edit the file without changing its private permissions, then `just reload-config` in a second terminal. The running daemon validates preferences and the selected theme before applying theme, focus-loss behaviour and ranking together. Disabling personalized ranking also stops recording new launches; existing usage is kept until `just reset-history`. A shortcut change takes effect on restart (native validation happens on registration); launch-at-login and onboarding fields are reserved until later batches; tray visibility is live since Batch 7. `--theme`, `--hotkey` and `--no-hotkey` remain startup overrides; reload restores the saved theme, not the startup theme override. The `dark`/`light` commands remain session-only. The existing private two-byte desktop IPC is retained, with a new reload opcode that waits for application validation; timeout means the outcome is unknown, not necessarily rejected. Future plugin IPC remains versioned JSON.

### Migration

On startup, if no `usage.ron` exists, valid private `usage.toml` is migrated once. The original remains as a backup. RON takes precedence, including when malformed (no fallback to stale TOML). Explicit reset clears both RON history and the legacy backup. Existing history is not scanned from other locations. Built-in RON themes have identical colors to their TOML predecessors; the old examples remain for compatibility. Custom `.toml` themes can still be loaded with `--theme` or an absolute config theme path. To convert a custom theme without overwriting its original or an existing `.ron`:

```sh
./target/release/one-more-launcher migrate-theme /absolute/path/custom.toml
```

Select the resulting RON file by absolute path in `config.ron`. TOML remains linked for legacy migration and can be removed after the compatibility period. No new runtime or background worker is required. Measure binary size and physical footprint again after building.


## Batch 7 — Native desktop tray

The launcher owns the tray for its process lifetime. macOS uses a template icon and accessory activation policy (no permanent Dock icon); Linux uses the StatusNotifierItem/KSNI backend without GTK or AppIndicator. Linux requires a desktop panel that hosts StatusNotifierItems; use the panel context menu (typically right click). The KSNI backend maintains a D-Bus service worker while the tray exists; our code adds no timer or polling loop. Shortcut and CLI activation still work if tray creation fails. macOS activation and focus need native testing, especially with other fullscreen apps.

The native menu offers Open Launcher, Settings, Marketplace, Reload Configuration and Quit. Settings and Marketplace are disabled until an executable `one-more-launcher-manager` exists beside the launcher. Restart the launcher after installing the companion to refresh those menu entries. The Manager UI and its own single-instance routing are Batch 8, not included here. `one-more-launcher settings` and `one-more-launcher marketplace` resolve the same sibling executable, pass an allowlisted page argument and report missing executables or nonzero exits. These CLI commands work even with the launcher stopped and wait for the Manager invocation to exit. Tray requests use a worker that waits and reaps the child, never blocking Iced; it exists only for the lifetime of that invocation. No shell, PATH lookup, marketplace dependencies or placeholder manager.

`show_tray_icon` in config.ron can be changed and applied using `just reload-config`. Turning it off drops the tray; turning it on registers it again. Native creation failure rejects live reload and retains the previous applied preferences. The saved file is not rolled back; edit it and retry. A missing desktop host may hide a successfully registered Linux item; use CLI activation. Menu bar appearance is native, not themed by the Iced palette. The Linux icon uses a small orange double-chevron; macOS recolours a monochrome template automatically. No assets or icon fonts needed.

### Desktop smoke test

1. Stop the old daemon, format/check/test/lint, then `just build`.
2. Start hidden with `./target/release/one-more-launcher start --metrics`. Verify the tray appears without opening search. On macOS check Dock absence and use Ctrl+Shift+Space to open search, including after switching apps. On Linux check panel integration and the desktop shortcut invoking `toggle`.
3. Choose Open Launcher, type and launch an application, then reopen. Check Escape and focus-loss dismissal. Repeat several times.
4. Change `show_tray_icon: false` in config.ron and execute `just reload-config` from a second terminal. Check the tray disappears but shortcut/IPC remain usable. Restore `true`, reload and repeat; ensure no duplicate items. Check invalid theme reload does not alter tray visibility.
5. The Manager items are disabled before Batch 8; `./target/release/one-more-launcher settings` should report the missing sibling instead of launching a placeholder. Quit using the native menu and check the process exits, tray disappears and a new daemon starts normally.
6. Measure binary size and physical footprint (macOS `vmmap -summary PID | grep 'Physical footprint'`) with the tray enabled and disabled on fresh processes. On Linux compare PSS in `/proc/PID/smaps_rollup`. Compare search benchmark and warm-open task time with Batch 5. No claims of performance improvements until measured.

## Batch 8 — Manager foundation

One More Launcher Manager is a separate, normal resizable desktop window with native decorations. Its process exits when the window closes. The resident launcher continues independently. Both binaries use the shared `oml-design-system` palette and `oml-config` RON preferences. The Manager depends on `oml-ipc`, not the launcher, search core or desktop/tray crate. No new external dependencies, fonts, SVG renderer, networking or installer are introduced.

The existing two-byte local desktop IPC is retained. Manager owns a distinct `manager.lock` / `mgr.sock` in the same private directory; launcher retains `instance.lock` / `oml.sock`. Reopening Manager routes a typed page command to the existing instance and requests window focus. Manager commands are rejected by the launcher endpoint and vice versa. Acknowledgements for Manager navigation mean accepted for processing, not that focus was granted by the OS. Future plugin IPC remains JSON. The existing tray launch worker waits and reaps the child while Manager is open; it does not block the search UI. The manager's socket worker terminates with the process.

### Run and test

1. Stop the old daemon (if running). Apply the patch and run `just fmt`, `just check`, `just test`, `just lint`, `just bench-search`. The dependency-boundary test runs `cargo tree --offline` against both binaries; it can also be run with `just check-boundaries`.
2. `just build` builds both release siblings. Start `just bench-hidden` so the tray sees the newly built Manager. Select Settings or Marketplace in the tray. Direct CLI equivalents are `just settings` and `just marketplace` (the first invocation waits until the Manager closes). The Manager can also run independently: `just bench-manager settings` or `just bench-manager marketplace`.
3. Navigate Preferences / Extensions / System. General, Appearance, Shortcuts and Search display saved preferences (not live active values if CLI overrides are present). Appearance offers a temporary Manager-only preview of the two bundled Forgejo themes and a restore action. No settings are written in this batch. Invalid configuration is shown as an error without replacing the file. Discover, Installed, Installation and Updates explicitly describe deferred functionality; no fake listings or downloads. Diagnostics displays the local configuration path, PID, renderer and snapshot of the launcher IPC connection. Refresh rereads settings and checks connection without polling.
4. Open Settings a second time, then Marketplace; only one Manager process should exist and its selected page should change. Minimize it and repeat. Close the native window, verify the Manager process exits and the tray / launcher remain responsive. Repeat with the launcher stopped; the Manager shows an offline status. Native foreground activation and Dock behaviour require testing on the target desktop.
5. Measure both executables separately (`ls -lh target/release/one-more-launcher{,-manager}` in Bash, or list each explicitly in fish). On macOS use the Manager PID from Diagnostics and the launcher PID from its startup log with `vmmap -summary PID | grep 'Physical footprint'`. Compare launcher footprint before, during and after Manager use. Closing Manager should terminate its process; the resident launcher may retain OS caches or allocator resources. No runtime measurements are claimed yet.

Batch 9 adds actual preference editing, live application, validation and rollback. Batch 10 handles onboarding and startup. Marketplace and plugin runtime follow later. The previous Batch 7 instructions about disabled Manager menu entries apply only if the companion executable is missing.

## Batch 9 — Functional preferences

Build and restart **both** release executables after updating. Manager now saves changes to the existing versioned `config.ron` and requests acknowledged live application via the private socket. Tray visibility, focus-loss dismissal, personalized ranking and bundled/custom themes are editable. Custom theme input accepts an absolute file path. On macOS, the Shortcuts page accepts a typed combination (such as `ctrl+shift+space`) and requests native registration; the replacement is registered before the old shortcut is unregistered. CLI `--hotkey` or `--no-hotkey` overrides intentionally prevent changing the live shortcut from Manager; restart without them first. Linux continues to use the desktop environment's shortcut binding to `one-more-launcher toggle`. Launch-at-login is intentionally read-only until Batch 10. No new external dependencies or resident polling are introduced.

Each edit is a short-lived Manager worker. It validates the configuration and theme, checks for a stale snapshot, atomically writes the candidate, then requests application. Explicit rejection restores the previous file (including original formatting) if the candidate is still on disk. A timeout or transport failure is ambiguous: the candidate is retained and the Manager reports that live state is unconfirmed. Reload or restart to reconcile. The new Manager-only opcodes 13 and 14 ensure older daemons cannot accidentally acknowledge these new operations. Do not edit the file concurrently with Manager or run different versions of the binaries; checks for external edits are best-effort, not a cross-process file transaction. Ordinary successful saves serialize the file with Serde/RON, so comments and manual formatting may not be retained. Offline settings edits are saved for next start, except macOS shortcut edits and history reset, which require the live daemon. Invalid RON is not silently replaced. A valid config with a missing custom theme can be repaired by selecting a bundled theme.

The Search page includes a two-step confirmation for clearing usage history. The daemon owns the history files and acknowledges successful persistent reset (including legacy TOML cleanup). Disabling ranking alone does not erase existing history. While a save/reset is active, controls and refresh are disabled and the Manager waits for completion before exiting on a close request. This is not a background management service.

### Batch 9 smoke test

1. Close Manager and quit the old daemon; apply changes, run `just fmt`, `just check`, `just test`, `just lint`, `just check-boundaries`, and `just build`. Start `just bench-hidden` and choose Settings from the tray.
2. Switch between bundled themes; verify the launcher updates immediately, and both retain the selected theme after restarting. Try an invalid custom path and confirm the old saved theme remains. Try an existing valid custom RON path.
3. Toggle tray visibility off, then back on from the still-open Manager. If closed with the tray disabled, use `just settings`. Toggle focus-loss dismissal and verify actual behaviour. Toggle ranking and verify history isn't recorded while disabled.
4. On macOS, assign an available alternative shortcut; verify the new shortcut opens search, the old one no longer does, and an invalid or occupied combination is rejected without replacing the working shortcut. Return to your preferred shortcut. On Linux, verify the external desktop shortcut still works.
5. Clear usage history only if you intend to delete it. Confirm the reset and verify the result survives restart. Close Manager and confirm its process exits while launcher remains active. Test offline theme changes separately.
6. Compare resident binary size and memory with Batch 7/8; run `just bench-search`. These are native smoke tests, not measurements supplied with this patch.

### Batch 10 — Local setup and login startup

Build and install both executables under a stable, user-owned path with `just install-local`. Quit both Manager and launcher first, including any running development instance. This is a local developer installation, not the final signed macOS application bundle or Linux package. No sudo is required. The recipe replaces the two named installed executables; it does not reset settings, themes, or usage history.

Open `~/.local/bin/one-more-launcher-manager` to begin first-run setup. It appears on the first successful General settings load when `onboarding_completed` is false, including existing development installs. The four steps cover welcome, activation shortcut, theme and desktop login. Skip and Finish persist completion, and General > Replay setup is available later. Closing mid-setup does not mark completion; changes already made remain saved. Opening Marketplace directly does not force onboarding. The daemon never automatically opens onboarding at desktop login.

Use the explicit Start launcher button to start the hidden companion (or `~/.local/bin/one-more-launcher start` from a terminal for debugging). The manager can be closed afterward. Linux global activation still requires a desktop shortcut pointing to the absolute installed executable path with the `toggle` argument. macOS shortcut editing requires a responsive launcher.

Launch at login creates a per-user entry for the installed launcher only: `~/Library/LaunchAgents/local.one-more-launcher.plist` on macOS, or `${XDG_CONFIG_HOME:-$HOME/.config}/autostart/one-more-launcher.desktop` on Linux. No KeepAlive, immediate launchctl bootstrap, root access, or Manager autostart. Removal takes effect at the next sign-in and does not kill the running daemon. OS-level permission and actual startup are not verified merely by entry presence. An externally modified entry is reported and never overwritten/deleted; review it manually. The Linux backend deliberately rejects unusual executable path characters rather than misquoting them.

The Manager owns the two setup-only preferences; it does not need to reload the daemon to change them. Entry changes are rolled back if preference saving fails where possible. If saved state and entry diverge, General shows a repair action. External concurrent edits and OS-level startup restrictions are not fully transactional.

Before removing a local installation, disable launch at login in Manager, close Manager, quit the launcher, then remove the two installed binaries. Configuration is retained. Test next-login behaviour on the actual desktop; Linux desktop support and macOS Login Items permissions may affect startup.

### Batch 11: plugin SDK foundation

The GUI-independent `oml-plugin-sdk` crate defines static RON manifests and versioned, bounded JSON-line IPC. It is not linked into either desktop executable yet. See [the protocol contract](docs/plugin-protocol-v1.md) and run `just test-sdk` for its regression tests. No plugins are installed or started in this batch.

To start the installed daemon without keeping a terminal attached, open the Manager and use **Start launcher**, or run `nohup ~/.local/bin/one-more-launcher start >/dev/null 2>&1 &` and `disown` in fish. Quit via the menu bar or `~/.local/bin/one-more-launcher quit`. Batch 11.1 adds the desktop entry points described below.


### Batch 11.1 — Desktop installation

Close Manager and quit the running launcher first (menu bar > Quit, or `~/.local/bin/one-more-launcher quit`). Then run `just install-local`. The installer builds both release binaries, checks the two instance locks, stages files before publication, and replaces only the named local installation artifacts. Do not start either application during the update. No root privileges or network requests are needed by the installer itself (Cargo may fetch build dependencies). Existing preferences, history, themes, and login entries are untouched.

- **macOS:** Finder > Go > Home > Applications > One More Launcher. The local bundle lives at `~/Applications/One More Launcher.app` (not the system-wide `/Applications`). The bundle's main executable is Manager; both binaries are stored in `Contents/MacOS`, and the two previous `~/.local/bin` paths become symlinks. This preserves existing LaunchAgent paths and CLI commands without installing duplicate binaries. Keep the bundle in its installed location. The Manager opens normally with a Dock presence, while the launcher retains its existing accessory-mode policy. Local signing/notarization and final public distribution are not provided here.
- **Linux:** open **One More Launcher** from the desktop application menu. Its entry is installed in `$XDG_DATA_HOME/applications` or `~/.local/share/applications`, with an absolute executable path and `Terminal=false`. A desktop action called Open Launcher Search is available where the shell supports desktop actions. The two binaries remain in `~/.local/bin`. A desktop-configured shortcut still needs the absolute launcher path plus `toggle`; tray visibility depends on the desktop environment.

A fresh Manager process opened without arguments automatically attempts to start the launcher hidden if it is offline and the saved configuration is valid. The existing first-run flow and Start launcher control remain available. Closing Manager leaves the launcher running. Explicit `one-more-launcher-manager settings` and `marketplace` invocations retain offline editing, and an already-open Manager is simply focused/navigated by another invocation. Use the Start launcher button if that existing Manager is offline. The launcher CLI's `settings` and `marketplace` commands now return after spawning their detached companion; successful spawn does not prove that the window appeared. Development `start` and `open` still run in the foreground when they create a primary daemon, for logs.

No existing desktop login file is rewritten: `~/.local/bin/one-more-launcher start` remains valid. The installer refuses a foreign app bundle, foreign desktop entry, or unexpected symlink at the reserved executable paths. It restores previous files after ordinary publication failures; abrupt termination or power loss is not a transactional update. If rollback cannot complete, it prints the backup directories and retains them for manual recovery. Generic platform icons are used for now.

Run `just test-packaging` for filesystem regression tests with fake binaries, temporary homes, and simulated macOS/Linux layouts. Actual desktop activation, Dock behaviour, session startup, and running without a terminal need native tests. Run `just check`, `just test`, `just lint`, and `just check-boundaries` before installing.

To remove a local installation: first disable Launch at login in Manager, close Manager, and quit launcher. On macOS, remove the two CLI symlinks and the installer-managed app from your home Applications directory. On Linux, remove the two installed binaries and the installer-managed `local.one-more-launcher.desktop` entry. Configuration is retained. Do not remove any foreign desktop or startup file.

### Batch 12 — Native plugin runtime

The GUI-independent `oml-plugin-runtime` crate adds explicit local package discovery, process handshakes, bounded protocol exchanges, cancellation, stale-action rejection and host-effect authorization. It is not linked into either desktop executable until search integration, so normal daily launcher behaviour is unchanged. See [runtime design and tests](docs/plugin-runtime.md). Run `just test-runtime` for native process tests. Background plugins, installation and the graphical plugin search remain future work.

### Batch 13: explicit plugin search

The launcher supports `@plugin-id query` and `open --plugin ID` with optional
mode, query and context arguments. Plugins require a manually approved local
package; normal app search remains independent. See [plugin search and the
optional developer fixture](docs/plugin-search.md). No plugin is installed or
enabled automatically.

### Batch 14 — Contextual actions and developer tools

Press **Alt+Enter** (Option+Return on macOS) on a selected result, or click
**Actions** in the footer. Enter invokes the selected action, arrows or the
mouse wheel navigate, and Escape returns to the original search. Ordinary Enter
still invokes the primary result action. Application actions are Open and Copy
application path; plugins supply their own action list. Native HTTP(S) URL effects
require an explicit plugin grant and additional host validation. The test peer
includes a secondary action that finishes without copying.

For optimized development builds use `just install-dev`. The **System → Developer**
page offers manual resource snapshots, live launcher timing counters, the existing
synthetic search benchmark, and copyable reports. `just install-local` installs the
ordinary version without developer UI or IPC. See [developer tools](docs/developer-tools.md).

### Batch 15 — Declarative plugin settings

Manager → Extensions → Installed inspects local plugin manifests and renders
boolean, integer, select and text settings without running plugins. Settings
are stored separately from package files and applied on the next explicit
query. No plugins are installed or enabled automatically. See
[plugin settings](docs/plugin-settings.md) and run `just test-plugin-settings`.

## Official plugins

See [official plugin development](docs/official-plugins.md) for the separate workspace and Calculator reference plugin.

## Batch 20 — Extensions and coordinated shutdown

Extensions automatically loads its last catalogue and refreshes on entry when stale.
Use All / Installed / Updates, choose Install or Update, and open Settings for a
dedicated plugin page. Build & enable combines installation and explicit approval.
Updates retain one previous package for rollback; incompatible settings reject the
replacement and new capabilities require explicit approval. See
[official plugin documentation](docs/official-plugins.md) for the workflow and
filesystem recovery limitations. System → Storage & caches manages build artifacts.
CLI and tray Quit now close both applications without killing processes by name.
