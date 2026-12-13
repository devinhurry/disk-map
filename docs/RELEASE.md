# Release, Signing & Homebrew Setup

## Local signing with macOS Keychain

Use this path to keep the Developer ID private key and App Store Connect credentials on the signing Mac. It requires Xcode command line tools, `gh`, `jq`, a Developer ID Application identity and a saved `notarytool` profile.

1. Update the workspace version, the three workspace entries in `Cargo.lock`, `package.json` and `src-tauri/tauri.conf.json`. Push to `main` and check CI.
2. Run the Release workflow manually on `main`. This builds both architectures without publishing. Check that the run succeeded and its commit matches the local checkout before signing.

```bash
gh workflow run release.yml --ref main
gh run list --workflow release.yml --event workflow_dispatch
```

3. Download the artifacts into a fresh directory. The script signs the apps and CLIs, submits them together, checks all four code hashes against Apple's ticket, and staples both apps. Keep the submission and log private. Only publish files in the printed `out` directory.

```bash
set -e
run=...  # ID from the previous step
gh run watch "$run" --exit-status
test "$(gh run view "$run" --json headSha -q .headSha)" = "$(git rev-parse HEAD)"
artifacts=$(mktemp -d)
gh run download "$run" --pattern 'release-assets-*' --dir "$artifacts"
scripts/sign-macos.sh "$artifacts" --check-only
SIGNING_IDENTITY='Developer ID Application: …' NOTARY_PROFILE='…' \
  scripts/sign-macos.sh "$artifacts"
```

4. Verify the archives and CLI version. Publish the four archives and `SHA256SUMS.txt` against the verified commit using a **numeric tag** such as `0.3.1`. Update the tap's Cask and Formula with that tag and the new checksums. Test both installs.

Do not push a `v*` tag for a local release. That triggers a separate build which may publish unsigned files.

## Alternative CI signing

Pushing a `v*` tag triggers [.github/workflows/release.yml](../.github/workflows/release.yml) to build macOS `arm64` and `x64` packages, publish GitHub Release assets, and optionally update `fancive/homebrew-tap`.

### 1. Enable Developer ID Signing & Apple Notarization

Without these secrets, releases still build and upload unsigned. Adding them enables Gatekeeper-trusted Developer ID signing and automatic Apple notarization.

1. In [Apple Developer Certificates](https://developer.apple.com/account/resources/certificates/list), create a **Developer ID Application** certificate, install it into Keychain Access, and export the certificate + private key as `developer-id.p12`.
2. In [App Store Connect → Users and Access → Integrations → App Store Connect API](https://appstoreconnect.apple.com/access/integrations/api), generate an API key (`.p8`) and note its **Key ID** and **Issuer ID**.
3. Upload the secrets to `fancive/disk-map`:

```bash
base64 -i developer-id.p12 | pbcopy
gh secret set APPLE_CERTIFICATE -R fancive/disk-map

gh secret set APPLE_CERTIFICATE_PASSWORD -R fancive/disk-map
gh secret set APPLE_SIGNING_IDENTITY -R fancive/disk-map  # e.g. Developer ID Application: Your Name (TEAMID)

gh secret set APPLE_API_KEY -R fancive/disk-map           # Key ID
gh secret set APPLE_API_ISSUER -R fancive/disk-map        # Issuer UUID
base64 -i AuthKey_XXXXXX.p8 | gh secret set APPLE_API_KEY_P8 -R fancive/disk-map
```

### 2. Enable Automatic Homebrew Tap Updates

Create a fine-grained GitHub PAT with `Contents: Read and write` access to `fancive/homebrew-tap`, then store it as:

```bash
gh secret set HOMEBREW_TAP_TOKEN -R fancive/disk-map
```

### 3. Cut a Release

```bash
VERSION=$(plutil -extract version raw src-tauri/tauri.conf.json)
git tag -a "v${VERSION}" -m "Disk Map v${VERSION}"
git push origin main "refs/tags/v${VERSION}"
```
