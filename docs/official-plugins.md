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
Extensions → Installation, paste the absolute path to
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


## Official source Marketplace (Batch 18)

1. Open Manager → Extensions → Discover → Refresh official catalogue.
2. Select Calculator → Review & install. Review the commit, manifest and build command.
3. Choose Build & install disabled. The Manager fetches the exact core revision
   from the registry, then invokes `cargo build --release --locked -p <package>
   --bin <binary> --target-dir <managed cache>` without a shell. Cargo must be
   available with its native build toolchain. Git must support the repository's
   object format (full SHA-1 or SHA-256 IDs).
4. From Installed, explicitly enable Calculator and grant the declared capability.
5. Query `128*32` or `calc 128*32` with Calculator 0.1.1 and Batch 19.
   If 0.1.0 is installed, disable and uninstall it first (settings are retained),
   refresh Discover, then install and enable 0.1.1. Automatic replacement is deferred.

The registry at `registry/sources.json` has schema version 1, kind
`source-catalogue`, one pinned `core_revision` and a list of plugins containing
ID, version, protocol, Cargo package and relative manifest path. Both source
repositories are fixed to the official GitHub URLs in this batch. The plugins
checkout is detached at the reviewed commit; manifest identity is verified
before installation. The existing installer refuses replacement. The build
runs outside the GUI thread with a bounded log tail, cancellation and timeouts;
closing Manager requests cancellation and waits for worker completion. A native
build can execute arbitrary code with user permissions. Process-group cleanup
is best effort, not a sandbox; programs can escape the group. No network activity
occurs until explicitly refreshing or installing.

Cache: `~/Library/Caches/one-more-launcher/marketplace` on macOS, or
`$XDG_CACHE_HOME/one-more-launcher/marketplace` (default `~/.cache`) on Linux.
Temporary source checkouts are removed on normal Manager exit or refresh.
The shared `builds` target directory persists and can be cleared from Discover.
Cargo's global registry cache is not deleted. A force-killed Manager can leave
an abandoned checkout. Provenance is stored separately in `plugin-sources/`
under the application state directory after successful installation; it is
informational RON, not a signature, and may remain after uninstall. Developer
resource sampling includes apparent build-cache file bytes, installed executable
sizes and the last recorded source build duration. Source update,
rollback, custom Git repositories and precompiled distribution are deferred.
