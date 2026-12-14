#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p ../target/store
work=$(mktemp -d ../target/store/build.XXXXXX)
app="$work/Disk Map Store.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/DiskMap.iconset"
swiftc -parse-as-library -warnings-as-errors Sources/Scan.swift Tests/ScanTests.swift -o "$work/tests"
"$work/tests"
for arch in arm64 x86_64; do
  swiftc -swift-version 5 -target "$arch-apple-macos13.0" -O -warnings-as-errors \
    -parse-as-library Sources/*.swift -o "$work/$arch"
done
lipo -create "$work/arm64" "$work/x86_64" -output "$app/Contents/MacOS/DiskMap"
cp Info.plist "$app/Contents/"
cp PrivacyInfo.xcprivacy "$app/Contents/Resources/"
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ "$scale" == 2 ]]; then suffix="@2x"; fi
    sips -Z "$((size*scale))" ../src-tauri/icons/icon.png --out \
      "$work/DiskMap.iconset/icon_${size}x${size}${suffix}.png" >/dev/null
  done
done
iconutil -c icns "$work/DiskMap.iconset" -o "$app/Contents/Resources/DiskMap.icns"
info="$app/Contents/Info.plist"
plutil -insert DTSDKName -string "macosx$(xcrun --show-sdk-version)" "$info"
plutil -insert DTPlatformName -string macosx "$info"
plutil -insert DTSDKBuild -string "$(xcrun --show-sdk-build-version)" "$info"
cp Store.entitlements "$work/entitlements.plist"
if [[ -n "${STORE_PROFILE:-}" ]]; then
  : "${STORE_APP_IDENTITY:?Missing Mac App Distribution identity}"
  : "${STORE_INSTALLER_IDENTITY:?Missing Mac Installer Distribution identity}"
  security cms -D -i "$STORE_PROFILE" -o "$work/profile.plist"
  team=$(plutil -extract TeamIdentifier.0 raw "$work/profile.plist")
  identifier=$(plutil -extract CFBundleIdentifier raw "$info")
  actual=$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.application-identifier' "$work/profile.plist")
  test "$actual" = "$team.$identifier"
  # Embed the verified CMS bytes without Finder download metadata.
  cat "$STORE_PROFILE" > "$app/Contents/embedded.provisionprofile"
  cmp "$STORE_PROFILE" "$app/Contents/embedded.provisionprofile"
  if xattr -r "$app" | grep -q 'com.apple.quarantine'; then
    echo "Unexpected download metadata in the bundle" >&2
    exit 1
  fi
  /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $actual" "$work/entitlements.plist"
  /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $team" "$work/entitlements.plist"
else
  STORE_APP_IDENTITY=-
fi
codesign --force --options runtime --entitlements "$work/entitlements.plist" --sign "$STORE_APP_IDENTITY" "$app"
codesign --verify --deep --strict --all-architectures "$app"
if [[ -n "${STORE_PROFILE:-}" ]]; then
  productbuild --component "$app" /Applications --sign "$STORE_INSTALLER_IDENTITY" "$work/DiskMap.pkg"
  pkgutil --check-signature "$work/DiskMap.pkg"
fi
echo "Output: $work"
