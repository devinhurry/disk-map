#!/bin/zsh
# One-click: merge upstream/main into ours, then build the .app.
set -e
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
cd "$(dirname "$0")"

local_rust="$PWD/target/local-toolchain"
if [[ -x "$local_rust/cargo/bin/rustc" && -x "$local_rust/cargo/bin/cargo" ]]; then
  export RUSTUP_HOME="$local_rust/rustup"
  export CARGO_HOME="$local_rust/cargo"
  export PATH="$CARGO_HOME/bin:$PATH"
fi

git remote get-url upstream >/dev/null 2>&1 || git remote add upstream https://github.com/fancive/disk-map.git

# Stash local changes so the merge can run; restore them afterwards.
stashed=0
if [[ -n "$(git status --porcelain)" ]]; then
  git stash push -u -m "build.command auto-stash $(date +%Y%m%d-%H%M%S)"
  stashed=1
fi

git fetch upstream main
if ! git merge --no-edit upstream/main; then
  print -u2 "Disk Map: merge conflict with upstream/main. Resolve conflicts, commit, then rerun."
  [[ $stashed == 1 ]] && print -u2 "Your local changes are in the stash (git stash list)."
  exit 1
fi

if [[ $stashed == 1 ]]; then
  git stash pop || print -u2 "Disk Map: stash pop conflicted; resolve manually (git stash list)."
fi

project_pnpm=$(node -p "require('./package.json').packageManager")
npx --yes "$project_pnpm" install --frozen-lockfile
npx --yes "$project_pnpm" tauri build

app=$(find src-tauri/target/release/bundle/macos target/release/bundle/macos -maxdepth 1 -name "*.app" 2>/dev/null | head -1)
if [[ -n "$app" ]]; then
  print "Built: $PWD/$app"
  open "$app"
else
  print -u2 "Disk Map: build finished but no .app found under bundle/macos."
  exit 1
fi
