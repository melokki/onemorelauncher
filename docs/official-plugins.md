# Official plugins (Batch 16)

The official plugins live in a separate `one-more-launcher-plugins` Cargo
workspace. Calculator is its first native reference implementation. The desktop
binaries do not link or install official plugins automatically.

Use sibling checkouts during development. The external workspace consumes the
Batch 15 SDK via `../one-more-launcher/crates/plugin-sdk`; the real runtime is a
test-only dependency. Pin the core revision in CI. A published versioned SDK or
immutable Git dependency will replace the local path before source distribution.

Build, stage and register Calculator by following the plugin repository README.
It uses protocol 1, ID `org.onemorelauncher.calculator`, version 0.1.0, OnDemand
lifecycle, Explicit activation and ClipboardWrite permission. Settings are
inspected by Manager from its static RON manifest and read per explicit query.
Use `@org.onemorelauncher.calculator 128*32` to test; Enter copies the result and
Alt+Enter shows the other actions. Automatic calculator detection and short
aliases are not yet implemented. Installation and approval remain manual.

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
for manual inspection. Downloads, source builds in Manager, package signatures,
and automatic activation are separate future batches.
