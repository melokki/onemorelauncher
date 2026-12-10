# Independent desktop identities and SVG artwork

`just install-dev` and `just install-local` install both executables in one step.
On macOS the previous shared app is migrated to two adjacent app bundles:

| Bundle | Identity | Dock |
| --- | --- | --- |
| One More Launcher.app | local.one-more-launcher | hidden (LSUIElement) |
| One More Launcher Manager.app | local.one-more-launcher.manager | normal application |

Both stable CLI paths in `~/.local/bin` and the existing login registration are
preserved. The legacy Manager link into the launcher bundle is accepted for
migration. Installer-owned files are backed up on their respective filesystems
and restored on ordinary failures. No configuration or plugin data is moved.
Launch the Manager bundle from Finder to pin the correct icon to the Dock;
remove an obsolete pinned shortcut to the old combined bundle if present.

Companion discovery is relative to the current executable, resolving the named
adjacent app bundle on macOS or the sibling executable in development/Linux.
No PATH search, shell command, or new dependency is required. The Performance
Lab uses the same resolution as Manager startup and the launcher tray.

## Shutdown contract

- Close Manager or use its Dock Quit / Cmd+Q: Manager only.
- `one-more-launcher-manager quit`: request Manager-only shutdown through its own IPC endpoint.
- `one-more-launcher quit` or tray Quit: coordinated shutdown of both processes.
- Escape / `one-more-launcher close`: dismiss search, do not stop the daemon.

Manager's existing close path cancels an active build and waits for completion;
OS-driven termination during a build still requires native testing. The shared
IPC tests assert that a Manager-only shutdown leaves the launcher endpoint live.

## Artwork

The SVG originals are in `assets/branding/`: `logo.svg`, `app-icon.svg`, and
`tray-icon.svg`. App mark bounds are centered around (64,64); tray mark bounds
around (16,16). The macOS tray is a monochrome alpha template so the OS chooses
its appearance; Linux uses the same mask with the existing accent colour.
Committed PNG and ICNS assets are used by ordinary builds and installs.

To regenerate all artwork after editing the SVGs, run `just render-branding`
on macOS with Inkscape and Apple's `iconutil` on PATH. This is an optional
maintainer command only; no extra tool is needed to install or run the launcher.

## Native acceptance checks

1. Quit both existing processes, install, and open the new Manager bundle.
2. Confirm Dock hover says One More Launcher Manager and shows the icon.
3. Quit Manager using the Dock, then activate search with the global hotkey.
4. Open Manager again from the tray; test Cmd+Q and the window close button.
5. Open Manager again, then use the launcher tray Quit or CLI quit. Both exit.
6. Confirm `just test-packaging` passes and the Performance Lab can sample both executables.

Filesystem migration tests simulate macOS on Unix; they cannot validate actual
Dock/LaunchServices identity, native application termination or icon rendering.
