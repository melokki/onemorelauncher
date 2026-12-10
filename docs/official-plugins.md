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
