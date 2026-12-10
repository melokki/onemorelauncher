#!/bin/sh
# Local, per-user installation. No root privileges or network requests.
set -eu
umask 022
fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$#" -eq 1 ] || fail 'Usage: install-desktop.sh RELEASE_DIRECTORY'
case ${HOME:-} in /*) ;; *) fail 'HOME must be absolute';; esac
release=$1
launcher=oml
manager=oml-manager
legacy_launcher=one-more-launcher
legacy_manager=one-more-launcher-manager
for name in "$launcher" "$manager"; do
    [ -f "$release/$name" ] && [ -x "$release/$name" ] || fail "Missing release executable: $release/$name"
done
# Uses the same private instance locks as the real applications. No GUI is opened.
"$release/$manager" --check-stopped || fail 'Close Manager and quit the launcher before installing.'
platform=$(uname -s)
bin=$HOME/.local/bin
app=$HOME/Applications/One\ More\ Launcher.app
manager_app=$HOME/Applications/One\ More\ Launcher\ Manager.app
macos=$app/Contents/MacOS
embedded_manager=$app/Contents/Helpers/One\ More\ Launcher\ Manager.app
manager_macos=$embedded_manager/Contents/MacOS
legacy_manager_macos=$manager_app/Contents/MacOS
branding=$(cd "$(dirname "$0")/../assets/branding/generated" && pwd)
case $platform in Darwin|Linux) ;; *) fail "Unsupported platform: $platform";; esac
# Refuse unrelated files at the new short CLI names. Old names are reserved by
# previous versions; keep them as compatibility links for login and shortcuts.
for name in "$launcher" "$manager" "$legacy_launcher" "$legacy_manager"; do
    path=$bin/$name
    case $name in
        "$launcher"|"$legacy_launcher") canonical=$launcher; legacy=$legacy_launcher;;
        *) canonical=$manager; legacy=$legacy_manager;;
    esac
    if [ -L "$path" ]; then
        target=$(readlink "$path")
        if [ "$name" = "$legacy" ] && [ "$target" = "$canonical" ]; then
            : # compatibility link from a previous short-name install
        elif [ "$platform" = Darwin ] && { [ "$target" = "$macos/$name" ] || { [ "$canonical" = "$manager" ] && { [ "$target" = "$manager_macos/$name" ] || [ "$target" = "$legacy_manager_macos/$name" ]; }; }; }; then
            : # known app layout
        else
            fail "Unexpected symlink: $path"
        fi
    elif [ -e "$path" ]; then
        [ -f "$path" ] || fail "Not a regular file: $path"
        if [ "$name" = "$canonical" ]; then
            # A previous Linux install publishes this relative compatibility link.
            [ "$platform" = Linux ] && [ -L "$bin/$legacy" ] && [ "$(readlink "$bin/$legacy")" = "$canonical" ] || fail "Refusing to overwrite an unrelated executable: $path"
        fi
    fi
done
if [ "$platform" = Darwin ]; then
    for bundle in "$app" "$manager_app"; do
        if [ -e "$bundle" ] || [ -L "$bundle" ]; then
            [ ! -L "$bundle" ] && [ -d "$bundle" ] && [ -f "$bundle/Contents/Resources/oml-local-install" ] && [ ! -L "$bundle/Contents/Resources/oml-local-install" ] || fail "Not an installer-managed bundle: $bundle"
            [ "$(cat "$bundle/Contents/Resources/oml-local-install")" = 'one-more-launcher-local-v1' ] || fail "Unknown bundle ownership marker: $bundle"
        fi
    done
    [ -s "$branding/app-icon.icns" ] || fail 'Missing generated macOS icon.'
else
    case ${XDG_DATA_HOME:-} in /*) data=$XDG_DATA_HOME;; *) data=$HOME/.local/share;; esac
    desktop=$data/applications/local.one-more-launcher.desktop
    desktop_icon=$data/applications/local.one-more-launcher.png
    [ -s "$branding/app-icon.png" ] || fail 'Missing generated desktop icon.'
    # Same conservative path policy as the existing XDG login entry.
    if ! printf '%s\n' "$bin" | LC_ALL=C grep -Eq '^[ -~]+$' || printf '%s' "$bin" | LC_ALL=C grep -q '["\\$`%]' || [ "$(printf '%s' "$bin" | LC_ALL=C tr -d '[:cntrl:]')" != "$bin" ]; then
        fail 'Linux desktop entry requires an ASCII executable path without control characters, quotes, backslashes, dollar signs, backticks or percent signs.'
    fi
    if [ -e "$desktop" ] || [ -L "$desktop" ]; then
        [ ! -L "$desktop" ] && [ -f "$desktop" ] && grep -qx 'X-OneMoreLauncher-Managed=true' "$desktop" || fail "Not an installer-managed desktop entry: $desktop"
    fi
    if [ -e "$desktop_icon" ] || [ -L "$desktop_icon" ]; then
        [ ! -L "$desktop_icon" ] && [ -f "$desktop_icon" ] && [ -f "$desktop" ] || fail "Not an installer-managed icon: $desktop_icon"
    fi
    # Icon is an absolute path in the desktop file; reject escapes/newlines.
    case $desktop_icon in *\\*) fail 'Unsupported icon path';; esac
    [ "$(printf '%s' "$desktop_icon" | LC_ALL=C tr -d '[:cntrl:]')" = "$desktop_icon" ] || fail 'Unsupported icon path'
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
manager_touched=false
desktop_touched=false
icon_touched=false
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ "$committed" != true ]; then
        set +e
        rollback_failed=false
        if [ "$cli_touched" = true ]; then
            for name in "$launcher" "$manager" "$legacy_launcher" "$legacy_manager"; do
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
        if [ "$manager_touched" = true ]; then
            if [ -d "$app_stage/previous-manager.app" ]; then
                rm -rf "$manager_app" && mv "$app_stage/previous-manager.app" "$manager_app" || rollback_failed=true
            elif [ -f "$app_stage/manager-absent" ]; then
                rm -rf "$manager_app" || rollback_failed=true
            fi
        fi
        if [ "$icon_touched" = true ]; then
            if [ -f "$desktop_stage/previous-icon" ]; then
                mv -f "$desktop_stage/previous-icon" "$desktop_icon" || rollback_failed=true
            elif [ -f "$desktop_stage/icon-absent" ]; then
                rm -f "$desktop_icon" || rollback_failed=true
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
    new_manager=$new_app/Contents/Helpers/One\ More\ Launcher\ Manager.app
    for name in "$launcher" "$manager"; do
        if [ "$name" = "$launcher" ]; then
            bundle=$new_app; plist=Launcher-Info.plist; destination=$macos
        else
            bundle=$new_manager; plist=Manager-Info.plist; destination=$manager_macos
        fi
        mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
        install -m 644 "$(dirname "$0")/$plist" "$bundle/Contents/Info.plist"
        install -m 644 "$branding/app-icon.icns" "$bundle/Contents/Resources/app-icon.icns"
        printf '%s\n' 'one-more-launcher-local-v1' > "$bundle/Contents/Resources/oml-local-install"
        install -m 755 "$release/$name" "$bundle/Contents/MacOS/$name"
        ln -s "$destination/$name" "$stage/$name"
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
Exec="$bin/$launcher" open
Icon=$desktop_icon
Terminal=false
Categories=Utility;
Actions=Preferences;Extensions;
X-OneMoreLauncher-Managed=true

[Desktop Action Preferences]
Name=Preferences
Exec="$bin/$launcher" settings

[Desktop Action Extensions]
Name=Extensions
Exec="$bin/$launcher" marketplace
DESKTOP
    chmod 644 "$desktop_stage/new"
    install -m 644 "$branding/app-icon.png" "$desktop_stage/new-icon"
    if command -v desktop-file-validate >/dev/null 2>&1; then
        mv "$desktop_stage/new" "$desktop_stage/new.desktop"
        desktop-file-validate "$desktop_stage/new.desktop"
        mv "$desktop_stage/new.desktop" "$desktop_stage/new"
    fi
fi
# Keep the old paths working without duplicating executable files.
ln -s "$launcher" "$stage/$legacy_launcher"
ln -s "$manager" "$stage/$legacy_manager"
# Save originals before any public path is replaced.
for name in "$launcher" "$manager" "$legacy_launcher" "$legacy_manager"; do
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
    manager_touched=true
    if [ -d "$manager_app" ]; then
        mv "$manager_app" "$app_stage/previous-manager.app"
    else
        : > "$app_stage/manager-absent"
    fi
    # The new Manager is already part of the published launcher bundle.
else
    if [ -f "$desktop" ]; then
        cp -p "$desktop" "$desktop_stage/previous"
    else
        : > "$desktop_stage/absent"
    fi
    if [ -f "$desktop_icon" ]; then
        cp -p "$desktop_icon" "$desktop_stage/previous-icon"
    else
        : > "$desktop_stage/icon-absent"
    fi
    desktop_touched=true
    mv -f "$desktop_stage/new" "$desktop"
    icon_touched=true
    mv -f "$desktop_stage/new-icon" "$desktop_icon"
fi
cli_touched=true
for name in "$launcher" "$manager" "$legacy_launcher" "$legacy_manager"; do
    mv -f "$stage/$name" "$bin/$name"
done
committed=true
if [ "$platform" = Darwin ]; then
    printf 'Installed %s\nOpen One More Launcher from Finder, then Preferences or Extensions from its menu bar.\n' "$app"
else
    printf 'Installed %s\nOpen One More Launcher from the application menu.\n' "$desktop"
fi
printf 'Existing login entries, preferences and CLI paths have been preserved.\n'
