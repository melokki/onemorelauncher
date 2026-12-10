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
    case $2 in */.oml-install.*/one-more-launcher-manager) exit 99;; esac
fi
exec "$real_mv" "$@"
MOCK
chmod +x "$root/mock/uname" "$root/mock/mv"
export PATH="$root/mock:$PATH"
export HOME="$root/home with spaces"
export XDG_DATA_HOME="$root/xdg data"
mkdir -p "$HOME"
launcher=one-more-launcher
manager=one-more-launcher-manager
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
install_test
bin=$HOME/.local/bin
desktop=$XDG_DATA_HOME/applications/local.one-more-launcher.desktop
[ -x "$bin/$launcher" ] && [ -x "$bin/$manager" ]
grep -Fx "Exec=\"$bin/$manager\"" "$desktop"
grep -Fx "Exec=\"$bin/$launcher\" open" "$desktop"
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
grep -q 'version 2' "$bin/$launcher"
grep -q 'version 2' "$bin/$manager"
export TEST_RUNNING=yes
expect_failure
unset TEST_RUNNING
printf 'foreign desktop entry\n' > "$desktop"
expect_failure
grep -q 'foreign desktop entry' "$desktop"
grep -q 'version 2' "$bin/$launcher"
# macOS: migrate the older regular binaries, upgrade symlinks, preserve login.
export TEST_PLATFORM=Darwin
app=$HOME/Applications/One\ More\ Launcher.app
macos=$app/Contents/MacOS
mkdir -p "$HOME/Library/LaunchAgents"
printf 'unchanged mac login\n' > "$HOME/Library/LaunchAgents/local.one-more-launcher.plist"
install_test
[ -L "$bin/$launcher" ] && [ -L "$bin/$manager" ]
[ "$(readlink "$bin/$manager")" = "$macos/$manager" ]
[ -f "$app/Contents/Info.plist" ]
cmp "$bin/$launcher" "$release/$launcher"
grep -q 'unchanged mac login' "$HOME/Library/LaunchAgents/local.one-more-launcher.plist"
make_binaries 4
install_test
grep -q 'version 4' "$bin/$launcher"
grep -q 'version 4' "$bin/$manager"
make_binaries 5
export FAIL_PUBLICATION=yes
expect_failure
unset FAIL_PUBLICATION
[ -L "$bin/$launcher" ] && [ -L "$bin/$manager" ]
grep -q 'version 4' "$macos/$launcher"
grep -q 'version 4' "$bin/$manager"
# Reject unknown existing bundle without touching installed binaries.
rm "$app/Contents/Resources/oml-local-install"
expect_failure
grep -q 'version 4' "$bin/$launcher"
# Reject unexpected symlink even when it points at a real file.
rm "$bin/$manager"
ln -s "$release/$manager" "$bin/$manager"
expect_failure
[ "$(readlink "$bin/$manager")" = "$release/$manager" ]
printf 'Desktop packaging filesystem tests passed (Linux and simulated macOS).\n'
