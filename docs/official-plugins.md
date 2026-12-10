# Official plugins (Batch 16)

The official plugins live in a separate `one-more-launcher-plugins` Cargo
workspace. Calculator is its first native reference implementation. The desktop
binaries do not link or install official plugins automatically.

Use sibling checkouts during development. The external workspace consumes the
Batch 15 SDK via `../one-more-launcher/crates/plugin-sdk`; the real runtime is a
test-only dependency. Manager and CI supply an immutable core checkout at that sibling path, pinned
by the source registry. SDK publication is not required.

Build, stage and register Calculator by following the plugin repository README.
It uses protocol 1, ID `org.onemorelauncher.calculator`, version 0.1.1, OnDemand
lifecycle, Explicit, Prefix("calc") and MathExpression activation and ClipboardWrite permission. Settings are
inspected by Manager from its static RON manifest and read per query.
Use `@org.onemorelauncher.calculator 128*32` to test; Enter copies the result and
Alt+Enter shows the other actions. With Batch 19, type `calc 128*32` or just `128*32`. Automatic math detection
can be disabled in the Calculator settings. Installation and approval are
available through Manager.

## Local installation (Batch 17)

Official source repository: https://github.com/melokki/onemorelauncher-plugins

From the plugins checkout, run `just stage-calculator` (requires the Rust
build toolchain and compatible sibling SDK checkout). In Manager, open
Extensions → Install local…, paste the absolute path to
`target/packages/org.onemorelauncher.calculator` within that checkout, inspect
and choose Install disabled. In Installed, select Calculator and explicitly
approve Enable. Query `@org.onemorelauncher.calculator 128*32`.

Install and enable are separate. The Manager never executes a package while
inspecting or copying it. Local packages are not cryptographically verified;
version-specific approvals are not signatures or a sandbox. Only install files
you trust. The installer copies only the manifest and executable, rejects
symlinks, refuses existing destinations, and stages before renaming. It is not
a transaction against concurrent external filesystem writers. Disable revokes
future queries and checks before invocation; dismiss any active plugin view to
cancel the existing interaction. Uninstall retains settings and refuses packages
containing unexpected files. Failed cleanup can leave a hidden removal directory
for manual inspection. Package signatures are a separate future batch.


## Official source Marketplace (Batch 20)

1. Open Manager → Extensions. All / Installed / Updates are filters over one list.
   The catalogue loads from disk immediately when present and automatically refreshes
   when first entering Extensions if absent or older than one hour. Reentering
   Extensions or pressing Refresh checks again as appropriate. No daemon networking
   or periodic timer is used. On failure, the last catalogue remains visible.
2. Select Install, review source trust and requested capabilities, and choose
   Build & enable or Install disabled. Source compilation can execute arbitrary
   code with your account permissions. Git and a native Rust toolchain are required.
3. Query `128*32` or `calc 128*32` with Calculator 0.1.1. If Calculator 0.1.0 is
   installed, use Update; no uninstall is required. Settings opens a dedicated page.

The registry at `registry/sources.json` specifies the official source catalogue,
plugin manifests and pinned core revision. Build invokes `cargo build --release
--locked -p <package> --bin <binary> --target-dir <cache>` without a shell.
Cached metadata is not an executable checkout: before building from it the Manager
fetches the repository again and refuses if the reviewed revisions or offers changed.

Updates compare semantic versions, not repository commits. Builds finish before
replacing the local package. A single previous package is retained in the hidden
`.rollback-<plugin-id>` directory beside the installed package. The version-specific
grant is carried forward only when it covers all new requested capabilities;
otherwise the new version is disabled. Settings overrides must validate against
the destination schema before replacement. Rollback swaps the previous and current
packages and validates settings and grants again. Uninstall removes both packages
but preserves settings. Update all processes reviewed offers sequentially, stops on
first failure or cancellation, and retains successfully completed updates.

Replacement uses staged copies, filesystem renames and an atomic approvals write.
It restores previous state on ordinary errors where filesystem operations succeed,
but is not a crash-atomic multi-file transaction. A forced termination during
replacement can require manual recovery from hidden staging/rollback directories;
never delete those directories without inspecting them. Concurrent external writes
are unsupported. Plugins run with user permissions; grants are not a sandbox.

The compilation cache is under `~/Library/Caches/one-more-launcher/marketplace`
on macOS or `$XDG_CACHE_HOME/one-more-launcher/marketplace` (default `~/.cache`)
on Linux. System → Storage & caches clears only the managed build target directory.
The catalogue metadata survives normal Manager closure; source checkouts are
removed on normal closure or refresh. Developer builds show source and SDK revisions
under System → Developer. Source provenance records the last successful source build,
not a cryptographic signature or necessarily the currently installed rollback version.

CLI `one-more-launcher quit` stops both Manager and launcher, including when only
Manager is running. It waits for the instance locks to release, with bounded timeouts.
Tray Quit also requests Manager shutdown. Manager cancels active Marketplace work
and waits for completion; process-group termination remains best effort. Closing the
Manager window alone leaves the launcher running. Escape only dismisses the launcher.

Binary distribution, custom Git repositories and same-version source rebuilds are
not included in this batch. The local package action remains available from Extensions.

### Manager interaction refinements (Batch 20.1)

- Initial loading, empty, search, update and unavailable-catalogue states have
  theme-aware illustrations. Refreshing existing data leaves the list visible.
- Click an installed extension row to open its preferences; return to the original
  list filter. Manual local installation and cache management are under the overflow action.
- Boolean, choice and small-range integer changes save on selection, with validated
  atomic persistence. Text and large-range integer inputs use Apply/Enter or Discard;
  unapplied text is discarded on leaving the page. Other settings are temporarily
  disabled while a text draft is pending. Restore defaults saves immediately.
- Source builds retain the list and show the actual current operation stage; expand
  Details for bounded logs. There is no estimated compilation percentage. Successful
  builds keep the current page; ordinary success messages expire after five seconds.
  Warnings/errors remain visible. Build measurements remain in the developer lab.
- Artwork is generated and cached in Manager using the existing RGBA image widget,
  with no additional renderer feature or package dependency. Calculator has a built-in
  presentation icon; other plugins use the generic package icon until icon metadata
  is defined. The resident launcher and plugin protocol are unchanged.

### Plugin-owned icons

Optional `icon.png` sits beside `plugin.ron` in the source directory and staged
package. No SDK or manifest field is required, so existing pinned SDK revisions
continue to work. Use a transparent 128 × 128 PNG (up to 256 × 256 and 32 KiB).
Manager decodes a bounded PNG and uses generic artwork if it is missing or invalid.
The catalogue has a 128 KiB total icon budget; additional icons use the fallback.
The icon is copied into installed packages and follows updates and rollback.
Existing installed plugins can obtain their icon by updating to a new version.
