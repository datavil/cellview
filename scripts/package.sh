#!/usr/bin/env bash
# Builds what a Mac with Apple silicon downloads: dist/cellview-<version>-macos-arm64.dmg and its
# checksum. Run by the release workflow, and by hand:
#
#   scripts/package.sh
#
# The app has `uv` inside, the one found on the PATH, so nothing else has to be installed.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target=aarch64-apple-darwin
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
# The oldest macOS there are engine packages for.
export MACOSX_DEPLOYMENT_TARGET=12.0

uv=$(command -v uv) || { echo "uv is not on the PATH" >&2; exit 1; }
# Not a script that starts another, and for the right machine.
file -L "$uv" | grep -q 'Mach-O 64-bit executable arm64' ||
    { echo "$uv is not a program for Apple silicon" >&2; exit 1; }

cargo build --release --locked --target "$target"
built="${CARGO_TARGET_DIR:-target}/$target/release/cellview"

dist="$root/dist"
stage="$dist/stage"
rm -rf "$stage"
app="$stage/cellview.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/licenses"
cp "$built" "$app/Contents/MacOS/cellview"
# As a plain copy: what the system noted about the file here is of no use elsewhere.
cat "$uv" >"$app/Contents/MacOS/uv"
chmod 755 "$app/Contents/MacOS/uv"
cp assets/cellview.icns "$app/Contents/Resources/cellview.icns"
cp assets/document.icns "$app/Contents/Resources/document.icns"
cp LICENSE "$app/Contents/Resources/licenses/cellview-LICENSE"
cp assets/licenses/uv-LICENSE assets/fonts/*-LICENSE "$app/Contents/Resources/licenses/"
# Finder opens cpx, h5ad and h5 files with the app by the types below. A zarr is a folder, and stays
# one: declared as a type it could no longer be looked into. A cpx and an h5ad carry the mark of
# cellview; an h5 is given none, as it can be from any program.
cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>cellview</string>
    <key>CFBundleDisplayName</key><string>cellview</string>
    <key>CFBundleIdentifier</key><string>org.datavil.cellview</string>
    <key>CFBundleExecutable</key><string>cellview</string>
    <key>CFBundleIconFile</key><string>cellview.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.education</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>MIT License</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Cytoplex store</string>
            <key>CFBundleTypeIconFile</key><string>document.icns</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key><array><string>org.datavil.cpx</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>AnnData file</string>
            <key>CFBundleTypeIconFile</key><string>document.icns</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>org.scverse.h5ad</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>HDF5 file</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>org.hdfgroup.hdf5</string></array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>org.datavil.cpx</string>
            <key>UTTypeDescription</key><string>Cytoplex store</string>
            <key>UTTypeIconFile</key><string>document.icns</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>cpx</string></array></dict>
        </dict>
    </array>
    <key>UTImportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>org.scverse.h5ad</string>
            <key>UTTypeDescription</key><string>AnnData file</string>
            <key>UTTypeIconFile</key><string>document.icns</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>h5ad</string></array></dict>
        </dict>
        <dict>
            <key>UTTypeIdentifier</key><string>org.hdfgroup.hdf5</string>
            <key>UTTypeDescription</key><string>HDF5 file</string>
            <key>UTTypeConformsTo</key><array><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict><key>public.filename-extension</key><array><string>h5</string></array></dict>
        </dict>
    </array>
</dict>
</plist>
EOF
# Ad hoc, which is enough to run on Apple silicon once the user allows it. Without that question
# needs a Developer ID. Not `--deep`: uv keeps the signature of those who made it.
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"

ln -s /Applications "$stage/Applications"
name="cellview-$version-macos-arm64.dmg"
rm -f "$dist/$name"
hdiutil create -quiet -volname cellview -srcfolder "$stage" -format UDZO "$dist/$name"
rm -rf "$stage"
cd "$dist"
shasum -a 256 "$name" | tee "$name.sha256"
