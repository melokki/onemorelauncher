#!/bin/sh
# Filesystem-only regression tests; never touch the user's real desktop.
set -eu
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
trap 'exit 1' HUP INT TERM
installer=$(cd "$(dirname "$0")" && pwd)/install-desktop.sh
real_mv=$(command -v mv)
export real_mv
mkdir -p "$root/mock" "$root/release"
cat > "$root/mock/uname" <<'MOCK'
#!/bin/sh
printf '%s\n' "$TEST_PLATFORM"
MOCK
cat > "$root/mock/mv" <<'MOCK'
#!/bin/sh
# Fail only the publication of the new Manager CLI entry, not rollback.
if [ "${FAIL_PUBLICATION:-}" = yes ] && [ "$#" -eq 3 ] && [ "$1" = -f ]; then
    case $2 in */.oml-install.*/oml-manager) exit 99;; esac
fi
if [ "${FAIL_ALIAS_PUBLICATION:-}" = yes ] && [ "$#" -eq 3 ] && [ "$1" = -f ]; then
    case $2 in */.oml-install.*/one-more-launcher-manager) exit 99;; esac
fi
exec "$real_mv" "$@"
MOCK
chmod +x "$root/mock/uname" "$root/mock/mv"
export PATH="$root/mock:$PATH"
export HOME="$root/home with spaces"
export XDG_DATA_HOME="$root/xdg data"
mkdir -p "$HOME"
launcher=oml
manager=oml-manager
legacy_launcher=one-more-launcher
legacy_manager=one-more-launcher-manager
release=$root/release
make_binaries() {
    for name in "$launcher" "$manager"; do
        printf '#!/bin/sh\n# version %s\n[ "${TEST_RUNNING:-}" != yes ]\n' "$1" > "$release/$name"
        chmod +x "$release/$name"
    done
}
install_test() { sh "$installer" "$release"; }
expect_failure() {
    if install_test; then echo 'Expected installer failure' >&2; exit 1; fi
}
# Linux: clean install, XDG override, spaces in home, upgrade, failure rollback.
export TEST_PLATFORM=Linux
make_binaries 1
bin=$HOME/.local/bin
mkdir -p "$bin"
# Refuse a foreign short-name command before any publication.
printf 'foreign executable\n' > "$bin/$launcher"
expect_failure
grep -q 'foreign executable' "$bin/$launcher"
rm "$bin/$launcher"
# Simulate the former Linux CLI installation.
printf 'old launcher\n' > "$bin/$legacy_launcher"
printf 'old manager\n' > "$bin/$legacy_manager"
chmod +x "$bin/$legacy_launcher" "$bin/$legacy_manager"
install_test
[ "$(readlink "$bin/$legacy_launcher")" = "$launcher" ]
[ "$(readlink "$bin/$legacy_manager")" = "$manager" ]
cmp "$bin/$legacy_launcher" "$release/$launcher"
cmp "$bin/$legacy_manager" "$release/$manager"
desktop=$XDG_DATA_HOME/applications/local.one-more-launcher.desktop
[ -x "$bin/$launcher" ] && [ -x "$bin/$manager" ]
grep -Fx "Exec=\"$bin/$launcher\" settings" "$desktop"
grep -Fx "Exec=\"$bin/$launcher\" marketplace" "$desktop"
grep -Fx "Exec=\"$bin/$launcher\" open" "$desktop"
grep -Fx 'Name=One More Launcher' "$desktop"
icon=$XDG_DATA_HOME/applications/local.one-more-launcher.png
[ -s "$icon" ]
grep -Fx "Icon=$icon" "$desktop"
mkdir -p "$HOME/.config/autostart"
printf 'unchanged login entry\n' > "$HOME/.config/autostart/one-more-launcher.desktop"
make_binaries 2
install_test
grep -q 'version 2' "$bin/$launcher"
grep -q 'unchanged login entry' "$HOME/.config/autostart/one-more-launcher.desktop"
make_binaries 3
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
export FAIL_ALIAS_PUBLICATION=yes
expect_failure
unset FAIL_ALIAS_PUBLICATION
[ "$(readlink "$bin/$legacy_launcher")" = "$launcher" ]
[ "$(readlink "$bin/$legacy_manager")" = "$manager" ]
grep -q 'version 2' "$bin/$legacy_launcher"
grep -q 'version 2' "$bin/$legacy_manager"
grep -q 'version 2' "$bin/$launcher"
grep -q 'version 2' "$bin/$manager"
export TEST_RUNNING=yes
expect_failure
unset TEST_RUNNING
printf 'foreign desktop entry\n' > "$desktop"
expect_failure
grep -q 'foreign desktop entry' "$desktop"
grep -q 'version 2' "$bin/$launcher"
# macOS: migrate the previous separate binaries, upgrade symlinks, preserve login.
export TEST_PLATFORM=Darwin
export HOME="$root/mac home with spaces"
bin=$HOME/.local/bin
mkdir -p "$bin"
app=$HOME/Applications/One\ More\ Launcher.app
macos=$app/Contents/MacOS
standalone=$HOME/Applications/One\ More\ Launcher\ Manager.app
manager_app=$app/Contents/Helpers/One\ More\ Launcher\ Manager.app
manager_macos=$manager_app/Contents/MacOS
mkdir -p "$HOME/Library/LaunchAgents"
printf 'unchanged mac login\n' > "$HOME/Library/LaunchAgents/local.one-more-launcher.plist"
# Simulate Batch 20.10: existing embedded app with the long executable names.
for bundle in "$app" "$manager_app"; do
    mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
    printf '%s\n' 'one-more-launcher-local-v1' > "$bundle/Contents/Resources/oml-local-install"
done
printf 'old launcher\n' > "$macos/$legacy_launcher"
printf 'old manager\n' > "$manager_macos/$legacy_manager"
chmod +x "$macos/$legacy_launcher" "$manager_macos/$legacy_manager"
ln -s "$macos/$legacy_launcher" "$bin/$legacy_launcher"
ln -s "$manager_macos/$legacy_manager" "$bin/$legacy_manager"
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
[ ! -e "$bin/$launcher" ] && [ ! -e "$bin/$manager" ]
grep -q 'old launcher' "$bin/$legacy_launcher"
grep -q 'old manager' "$bin/$legacy_manager"
install_test
[ "$(readlink "$bin/$legacy_launcher")" = "$launcher" ]
[ "$(readlink "$bin/$legacy_manager")" = "$manager" ]
[ ! -e "$macos/$legacy_launcher" ] && [ ! -e "$manager_macos/$legacy_manager" ]
cmp "$bin/$legacy_launcher" "$release/$launcher"
cmp "$bin/$legacy_manager" "$release/$manager"
grep -F '<key>CFBundleExecutable</key><string>oml</string>' "$app/Contents/Info.plist"
grep -F '<key>CFBundleExecutable</key><string>oml-manager</string>' "$manager_app/Contents/Info.plist"
[ -L "$bin/$launcher" ] && [ -L "$bin/$manager" ]
[ "$(readlink "$bin/$manager")" = "$manager_macos/$manager" ]
[ -f "$app/Contents/Info.plist" ] && [ -f "$manager_app/Contents/Info.plist" ]
[ ! -e "$standalone" ]
grep -F '<key>LSUIElement</key><true/>' "$app/Contents/Info.plist"
if grep -q LSUIElement "$manager_app/Contents/Info.plist"; then exit 1; fi
grep -F '<key>CFBundleIdentifier</key><string>local.one-more-launcher</string>' "$app/Contents/Info.plist"
grep -F '<key>CFBundleIdentifier</key><string>local.one-more-launcher.manager</string>' "$manager_app/Contents/Info.plist"
[ -s "$app/Contents/Resources/app-icon.icns" ] && [ -s "$manager_app/Contents/Resources/app-icon.icns" ]
[ ! -e "$macos/$manager" ] && [ ! -e "$manager_macos/$launcher" ]
cmp "$bin/$launcher" "$release/$launcher"
grep -q 'unchanged mac login' "$HOME/Library/LaunchAgents/local.one-more-launcher.plist"
# Simulate the legacy combined app, then migrate it without changing CLI paths.
mv "$manager_macos/$manager" "$macos/$manager"
cp "$manager_app/Contents/Info.plist" "$app/Contents/Info.plist"
rm -rf "$manager_app"
rm "$bin/$manager"
ln -s "$macos/$manager" "$bin/$manager"
make_binaries 4
# A failed migration must restore the shared bundle and old CLI link.
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
[ ! -e "$manager_app" ]
[ "$(readlink "$bin/$manager")" = "$macos/$manager" ]
grep -q 'version 3' "$bin/$manager"
install_test
[ "$(readlink "$bin/$manager")" = "$manager_macos/$manager" ]
[ ! -e "$macos/$manager" ]
grep -q 'version 4' "$bin/$launcher"
grep -q 'version 4' "$bin/$manager"
make_binaries 5
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
[ -L "$bin/$launcher" ] && [ -L "$bin/$manager" ]
grep -q 'version 4' "$macos/$launcher"
grep -q 'version 4' "$bin/$manager"
# Simulate Batch 20.5 separate bundles and test migration with rollback.
mv "$manager_app" "$standalone"
rm "$bin/$manager"
ln -s "$standalone/Contents/MacOS/$manager" "$bin/$manager"
make_binaries 6
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
[ -d "$standalone" ] && [ ! -e "$manager_app" ]
[ "$(readlink "$bin/$manager")" = "$standalone/Contents/MacOS/$manager" ]
grep -q 'version 4' "$bin/$manager"
install_test
[ ! -e "$standalone" ] && [ -d "$manager_app" ]
[ "$(readlink "$bin/$manager")" = "$manager_macos/$manager" ]
grep -q 'version 6' "$bin/$manager"
# Reject a foreign standalone Manager bundle without touching either app.
mkdir "$standalone"
expect_failure
rmdir "$standalone"
grep -q 'version 6' "$bin/$manager"
# Reject unknown existing bundle without touching installed binaries.
rm "$app/Contents/Resources/oml-local-install"
expect_failure
grep -q 'version 6' "$bin/$launcher"
# Reject unexpected symlink even when it points at a real file.
rm "$bin/$manager"
ln -s "$release/$manager" "$bin/$manager"
expect_failure
[ "$(readlink "$bin/$manager")" = "$release/$manager" ]
printf 'Desktop packaging filesystem tests passed (Linux and simulated macOS).\n'
