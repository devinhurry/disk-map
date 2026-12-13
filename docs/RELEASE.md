# macOS releases

## Direct downloads

Use the [local release script](https://github.com/fancive/homebrew-tap#release-from-the-signing-mac) from a sibling checkout of `fancive/homebrew-tap`. Keep both signing and notary credentials in Keychain.

1. Update `Cargo.toml`, the three workspace entries in `Cargo.lock`, `package.json`, and `src-tauri/tauri.conf.json`. Push the reviewed change to main and wait for CI.
2. Set `NOTARY_PROFILE` to your local notarytool profile. Write release notes outside the checkout.
3. Run `python3 ../homebrew-tap/scripts/release.py disk-map --publish ~/disk-map-notes.md`. Omit `--publish` and the notes path for a rehearsal.

This dispatches [release.yml](../.github/workflows/release.yml) on main, verifies its commit and signs both architectures locally. The script checks Apple's ticket for both apps and both CLIs, staples the apps, verifies the archives and publishes a numeric GitHub tag. It updates both Homebrew recipes after matching the published checksums.

Avoid pushing a `v*` tag. The legacy workflow publishes those tags independently and can publish unsigned files.

## Mac App Store

The [folder-only edition](../store/README.md) has an independent build, bundle identifier and version. It is not included in the direct download workflow.
