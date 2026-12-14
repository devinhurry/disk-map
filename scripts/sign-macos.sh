#!/bin/bash
# Sign the two release-assets-* artifacts from a main-branch workflow dispatch.
set -euo pipefail
trap 'echo "Disk Map release check failed on line $LINENO" >&2' ERR
cd "$(dirname "$0")/.."
input=${1:?Pass the directory containing the downloaded artifacts}
case ${2:-} in
  --check-only) ;;
  "")
    : "${SIGNING_IDENTITY:?Set SIGNING_IDENTITY to a Developer ID Application identity}"
    : "${NOTARY_PROFILE:?Set NOTARY_PROFILE to the local notarytool Keychain profile}"
    ;;
  *) echo "Expected --check-only or no second argument" >&2; exit 2 ;;
esac
version=$(plutil -extract version raw src-tauri/tauri.conf.json)
work=$(mktemp -d "$input/sign.XXXXXX")
echo "Working directory: $work"

for arch in arm64 x64; do
  src="$input/release-assets-$arch"
  dst="$work/payload/$arch"
  mkdir -p "$dst"
  ditto -x -k "$src/Disk-Map-main-macos-$arch.app.zip" "$dst"
  tar -xzf "$src/disk-map-cli-main-macos-$arch.tar.gz" -C "$dst" disk-map
  app="$dst/Disk Map.app"
  info="$app/Contents/Info.plist"
  test "$(plutil -extract CFBundleIdentifier raw "$info")" = com.fancive.disk-map
  test "$(plutil -extract CFBundleShortVersionString raw "$info")" = "$version"
  cpu=$arch
  if [[ $arch == x64 ]]; then cpu=x86_64; fi
  test "$(lipo -archs "$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$info")")" = "$cpu"
  test "$(lipo -archs "$dst/disk-map")" = "$cpu"
  echo "Checked Disk Map $version and CLI architecture for $cpu"
done
if [[ ${2:-} == --check-only ]]; then exit 0; fi

for arch in arm64 x64; do
  dst="$work/payload/$arch"
  codesign --force --options runtime --timestamp --sign "$SIGNING_IDENTITY" \
    --entitlements src-tauri/entitlements.plist "$dst/Disk Map.app"
  codesign --force --options runtime --timestamp --sign "$SIGNING_IDENTITY" \
    --identifier com.fancive.disk-map.cli "$dst/disk-map"
  codesign --verify --deep --strict "$dst/Disk Map.app"
  codesign --verify --strict "$dst/disk-map"
done

ditto -c -k --norsrc --noextattr "$work/payload" "$work/submission.zip"
xcrun notarytool submit "$work/submission.zip" --keychain-profile "$NOTARY_PROFILE" \
  --wait --output-format json | tee "$work/result.json"
id=$(jq -er .id "$work/result.json")
xcrun notarytool log "$id" --keychain-profile "$NOTARY_PROFILE" "$work/notary-log.json"
jq -e --arg sha "$(shasum -a 256 "$work/submission.zip" | cut -d' ' -f1)" \
  '.status == "Accepted" and .sha256 == $sha' "$work/notary-log.json"

mkdir "$work/out"
for arch in arm64 x64; do
  dst="$work/payload/$arch"
  app="$dst/Disk Map.app"
  for file in "$app" "$dst/disk-map"; do
    hash=$(codesign -dvvv "$file" 2>&1 | sed -n 's/^CDHash=//p')
    jq -e --arg hash "$hash" 'any(.ticketContents[]; .cdhash == $hash)' "$work/notary-log.json"
  done
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  spctl --assess --type execute --verbose=2 "$app"
  ditto -c -k --keepParent --norsrc --noextattr "$app" \
    "$work/out/Disk-Map-v$version-macos-$arch.app.zip"
  COPYFILE_DISABLE=1 tar -czf "$work/out/disk-map-cli-v$version-macos-$arch.tar.gz" -C "$dst" disk-map
done

cd "$work/out"
shasum -a 256 -- *.app.zip *.tar.gz > SHA256SUMS.txt
echo "Verified assets: $PWD"
