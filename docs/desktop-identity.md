# Independent desktop identities and SVG artwork

`just install-dev` and `just install-local` install both executables in one step.
On macOS a single public `One More Launcher.app` contains the Manager at
`Contents/Helpers/One More Launcher Manager.app`. Both retain independent
bundle identifiers (`local.one-more-launcher` and `local.one-more-launcher.manager`)
and executables. Only Manager has a normal Dock presence.

The canonical executable names are `oml` and `oml-manager`. The old long CLI
names in `~/.local/bin` remain relative compatibility symlinks, not additional
binaries. Existing login registration is preserved; new registrations use `oml`.
Cargo package names, bundle identifiers and configuration directories are unchanged. The installer accepts the older combined-bundle link and the former
standalone Manager link; the standalone app is removed only as part of a
successful migration. Installer-owned files are backed up and restored on
ordinary failures. No configuration or plugin data is moved.

Open the launcher from Finder, then Preferences or Extensions from its menu
bar. Remove any obsolete Dock pin to the standalone Manager. The installed
launcher uses LaunchServices to open the embedded Manager and sends page
requests directly over IPC if it is already running. Development and Linux
retain sibling executables. Linux exposes one public launcher desktop entry.
The internal Manager CLI remains available for diagnostics and compatibility.

## Shutdown contract

- Close Manager or use its Dock Quit / Cmd+Q: Manager only.
- `oml-manager quit`: request Manager-only shutdown through its own IPC endpoint.
- `oml quit` or tray Quit: coordinated shutdown of both processes.
- Escape / `oml close`: dismiss search, do not stop the daemon.

Manager's existing close path cancels an active build and waits for completion;
OS-driven termination during a build still requires native testing. The shared
IPC tests assert that a Manager-only shutdown leaves the launcher endpoint live.

## Artwork

The SVG originals are in `assets/branding/`: `logo.svg`, `app-icon.svg`, and
`tray-icon.svg`. App mark bounds are centered around (64,64); tray mark bounds
around (16,16). The macOS tray is a monochrome alpha template so the OS chooses
its appearance; Linux uses the same mask with the existing accent colour.
Committed PNG and ICNS assets are used by ordinary builds and installs. The boxed tray uses a black/transparent mask; macOS chooses contrast independent of the app theme. ICNS remains a static Dock fallback; custom Tahoe dark/clear/tinted variants need Apple asset compilation and are not provided by this batch.

To regenerate all artwork after editing the SVGs, run `just render-branding`
on macOS with Inkscape and Apple's `iconutil` on PATH. This is an optional
maintainer command only; no extra tool is needed to install or run the launcher.

## Native acceptance checks

1. Quit both existing processes, install, open One More Launcher.app and choose Preferences from the tray.
2. Confirm Dock hover says One More Launcher Manager and shows the icon.
3. Quit Manager using the Dock, then activate search with the global hotkey.
4. Open Manager again from the tray; test Cmd+Q and the window close button.
5. Open Manager again, then use the launcher tray Quit or CLI quit. Both exit.
6. Confirm `just test-packaging` passes and the Performance Lab can sample both executables.

Filesystem migration tests simulate macOS on Unix; they cannot validate actual
Dock/LaunchServices identity, native application termination or icon rendering.
