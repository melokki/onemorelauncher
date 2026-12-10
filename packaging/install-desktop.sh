#!/bin/sh
# Local, per-user installation. No root privileges or network requests.
set -eu
umask 022
fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$#" -eq 1 ] || fail 'Usage: install-desktop.sh RELEASE_DIRECTORY'
case ${HOME:-} in /*) ;; *) fail 'HOME must be absolute';; esac
release=$1
launcher=one-more-launcher
manager=one-more-launcher-manager
for name in "$launcher" "$manager"; do
    [ -f "$release/$name" ] && [ -x "$release/$name" ] || fail "Missing release executable: $release/$name"
done
# Uses the same private instance locks as the real applications. No GUI is opened.
"$release/$manager" --check-stopped || fail 'Close Manager and quit the launcher before installing.'
platform=$(uname -s)
bin=$HOME/.local/bin
app=$HOME/Applications/One\ More\ Launcher.app
macos=$app/Contents/MacOS
case $platform in Darwin|Linux) ;; *) fail "Unsupported platform: $platform";; esac
# Refuse unexpected directories or symlinks at our two reserved CLI paths.
for name in "$launcher" "$manager"; do
    path=$bin/$name
    if [ -L "$path" ]; then
        [ "$platform" = Darwin ] && [ "$(readlink "$path")" = "$macos/$name" ] || fail "Unexpected symlink: $path"
    elif [ -e "$path" ] && [ ! -f "$path" ]; then
        fail "Not a regular file: $path"
    fi
done
if [ "$platform" = Darwin ]; then
    if [ -e "$app" ] || [ -L "$app" ]; then
        [ ! -L "$app" ] && [ -d "$app" ] && [ -f "$app/Contents/Resources/oml-local-install" ] && [ ! -L "$app/Contents/Resources/oml-local-install" ] || fail "Not an installer-managed bundle: $app"
        [ "$(cat "$app/Contents/Resources/oml-local-install")" = 'one-more-launcher-local-v1' ] || fail "Unknown bundle ownership marker: $app"
    fi
else
    case ${XDG_DATA_HOME:-} in /*) data=$XDG_DATA_HOME;; *) data=$HOME/.local/share;; esac
    desktop=$data/applications/local.one-more-launcher.desktop
    # Same conservative path policy as the existing XDG login entry.
    if ! printf '%s\n' "$bin" | LC_ALL=C grep -Eq '^[ -~]+$' || printf '%s' "$bin" | LC_ALL=C grep -q '["\\$`%]' || [ "$(printf '%s' "$bin" | LC_ALL=C tr -d '[:cntrl:]')" != "$bin" ]; then
        fail 'Linux desktop entry requires an ASCII executable path without control characters, quotes, backslashes, dollar signs, backticks or percent signs.'
    fi
    if [ -e "$desktop" ] || [ -L "$desktop" ]; then
        [ ! -L "$desktop" ] && [ -f "$desktop" ] && grep -qx 'X-OneMoreLauncher-Managed=true' "$desktop" || fail "Not an installer-managed desktop entry: $desktop"
    fi
fi
mkdir -p "$bin"
stage=$(mktemp -d "$bin/.oml-install.XXXXXXXX")
app_stage=
desktop_stage=
# Back up old entries on their own filesystems, and restore on ordinary errors.
# SIGKILL/power loss is not a transactional update; retained backups can be recovered.
committed=false
cli_touched=false
app_touched=false
desktop_touched=false
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ "$committed" != true ]; then
        set +e
        rollback_failed=false
        if [ "$cli_touched" = true ]; then
            for name in "$launcher" "$manager"; do
                if [ -e "$stage/old-$name" ] || [ -L "$stage/old-$name" ]; then
                    mv -f "$stage/old-$name" "$bin/$name" || rollback_failed=true
                elif [ -f "$stage/absent-$name" ]; then
                    rm -f "$bin/$name" || rollback_failed=true
                fi
            done
        fi
        if [ "$app_touched" = true ]; then
            if [ -d "$app_stage/previous.app" ]; then
                rm -rf "$app" && mv "$app_stage/previous.app" "$app" || rollback_failed=true
            elif [ -f "$app_stage/absent" ]; then
                rm -rf "$app" || rollback_failed=true
            fi
        fi
        if [ "$desktop_touched" = true ]; then
            if [ -f "$desktop_stage/previous" ]; then
                mv -f "$desktop_stage/previous" "$desktop" || rollback_failed=true
            elif [ -f "$desktop_stage/absent" ]; then
                rm -f "$desktop" || rollback_failed=true
            fi
        fi
        if [ "$rollback_failed" = true ]; then
            printf 'Rollback incomplete; backups retained: %s %s %s\n' "$stage" "$app_stage" "$desktop_stage" >&2
            exit 1
        fi
    fi
    rm -rf "$stage"
    [ -z "$app_stage" ] || rm -rf "$app_stage"
    [ -z "$desktop_stage" ] || rm -rf "$desktop_stage"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
# Stage every new artifact before modifying the installation.
if [ "$platform" = Darwin ]; then
    mkdir -p "$HOME/Applications"
    app_stage=$(mktemp -d "$HOME/Applications/.oml-install.XXXXXXXX")
    new_app=$app_stage/new.app
    mkdir -p "$new_app/Contents/MacOS" "$new_app/Contents/Resources"
    install -m 644 "$(dirname "$0")/Info.plist" "$new_app/Contents/Info.plist"
    printf '%s\n' 'one-more-launcher-local-v1' > "$new_app/Contents/Resources/oml-local-install"
    for name in "$launcher" "$manager"; do
        install -m 755 "$release/$name" "$new_app/Contents/MacOS/$name"
        ln -s "$macos/$name" "$stage/$name"
    done
else
    mkdir -p "$data/applications"
    desktop_stage=$(mktemp -d "$data/applications/.oml-install.XXXXXXXX")
    for name in "$launcher" "$manager"; do
        install -m 755 "$release/$name" "$stage/$name"
    done
    cat > "$desktop_stage/new" <<DESKTOP
[Desktop Entry]
Type=Application
Name=One More Launcher
Comment=Search applications and manage launcher preferences
Exec="$bin/$manager"
Icon=system-search
Terminal=false
Categories=Utility;
Actions=Search;
X-OneMoreLauncher-Managed=true

[Desktop Action Search]
Name=Open Launcher Search
Exec="$bin/$launcher" open
DESKTOP
    chmod 644 "$desktop_stage/new"
    if command -v desktop-file-validate >/dev/null 2>&1; then
        mv "$desktop_stage/new" "$desktop_stage/new.desktop"
        desktop-file-validate "$desktop_stage/new.desktop"
        mv "$desktop_stage/new.desktop" "$desktop_stage/new"
    fi
fi
# Save originals before any public path is replaced.
for name in "$launcher" "$manager"; do
    if [ -L "$bin/$name" ]; then
        ln -s "$(readlink "$bin/$name")" "$stage/old-$name"
    elif [ -e "$bin/$name" ]; then
        cp -p "$bin/$name" "$stage/old-$name"
    else
        : > "$stage/absent-$name"
    fi
done
if [ "$platform" = Darwin ]; then
    app_touched=true
    if [ -d "$app" ]; then
        mv "$app" "$app_stage/previous.app"
    else
        : > "$app_stage/absent"
    fi
    mv "$new_app" "$app"
else
    if [ -f "$desktop" ]; then
        cp -p "$desktop" "$desktop_stage/previous"
    else
        : > "$desktop_stage/absent"
    fi
    desktop_touched=true
    mv -f "$desktop_stage/new" "$desktop"
fi
cli_touched=true
for name in "$launcher" "$manager"; do
    mv -f "$stage/$name" "$bin/$name"
done
committed=true
if [ "$platform" = Darwin ]; then
    printf 'Installed %s\nOpen it from Finder (Go > Home > Applications).\n' "$app"
else
    printf 'Installed %s\nOpen One More Launcher from the application menu.\n' "$desktop"
fi
printf 'Existing login entries, preferences and CLI paths have been preserved.\n'
