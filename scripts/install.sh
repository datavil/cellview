#!/bin/sh
# Installs the latest cellview on a Mac with Apple silicon, or updates it:
#
#   curl -LsSf https://raw.githubusercontent.com/datavil/cellview/main/scripts/install.sh | sh
#
# It goes in /Applications, or in ~/Applications for a user who may not write there. No sudo.
# CELLVIEW_APP_DIR=<folder> puts it elsewhere.
set -eu

releases="https://github.com/datavil/cellview/releases"

say() { printf '%s\n' "$*" >&2; }
fail() {
    say "error: $*"
    exit 1
}

not_open() {
    ! pgrep -qf "^$app/Contents/MacOS/cellview" || fail "cellview is open: quit it, then run this again"
}

clean_up() {
    [ ! -d "$work/image" ] || hdiutil detach -quiet "$work/image" 2>/dev/null || true
    rm -rf "$work"
    [ -z "$new" ] || rm -rf "$new"
}

# All in a function that is called on the last line, so that half a download of this runs nothing.
main() {
    [ "$(uname -s)" = Darwin ] || fail "cellview is for macOS only, for now"
    # Not `uname -m`, which says x86_64 in a terminal under Rosetta.
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ] ||
        fail "cellview needs a Mac with Apple silicon (M1 or later)"
    system=$(sw_vers -productVersion)
    [ "${system%%.*}" -ge 12 ] || fail "cellview needs macOS 12 or later, this is $system"

    folder=${CELLVIEW_APP_DIR:-/Applications}
    if [ -z "${CELLVIEW_APP_DIR:-}" ] && [ ! -w "$folder" ]; then
        folder="$HOME/Applications"
    fi
    mkdir -p "$folder"
    app="$folder/cellview.app"
    not_open

    # The page of the latest release leads to that of its tag, which has the version.
    page=$(curl -LsSf --retry 3 -o /dev/null -w '%{url_effective}' "$releases/latest") ||
        fail "could not reach $releases"
    version=${page##*/v}
    [ "$version" != "$page" ] || fail "found no version at $page"
    image="cellview-$version-macos-arm64.dmg"

    new=""
    work=$(mktemp -d)
    trap clean_up EXIT
    trap 'exit 1' HUP INT TERM

    say "Downloading cellview $version"
    curl -LSf --retry 3 --progress-bar -o "$work/$image" "$releases/download/v$version/$image" ||
        fail "could not download $image"
    curl -LsSf --retry 3 -o "$work/$image.sha256" "$releases/download/v$version/$image.sha256" ||
        fail "could not download the checksum of $image"
    (cd "$work" && shasum -a 256 -c "$image.sha256" >/dev/null 2>&1) ||
        fail "the download is damaged (its checksum differs), run this again"

    mkdir "$work/image"
    hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$work/$image" ||
        fail "could not open $image"
    # Copied beside its place and moved there when whole, so what was installed stays if this fails.
    new="$folder/.cellview-new.app"
    rm -rf "$new"
    ditto "$work/image/cellview.app" "$new" || fail "could not write to $folder"
    codesign --verify --strict --deep "$new" || fail "the copy in $folder is not whole, run this again"
    # Again, as it may have been opened during the download.
    not_open
    rm -rf "$app" || fail "could not replace $app: delete it, then run this again"
    mv "$new" "$app"

    say "Installed $app"
    say "The first file you open takes a few minutes, as Python and its packages are downloaded."
}

main "$@"
