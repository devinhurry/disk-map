#!/bin/zsh
set -e

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
cd "$(dirname "$0")"

# Use a repository-local Rust installation when present. Keep its rustup
# settings and Cargo cache separate from the user's global toolchain.
local_rust="$PWD/target/local-toolchain"
if [[ -x "$local_rust/cargo/bin/rustc" && -x "$local_rust/cargo/bin/cargo" ]]; then
  export RUSTUP_HOME="$local_rust/rustup"
  export CARGO_HOME="$local_rust/cargo"
  export PATH="$CARGO_HOME/bin:$PATH"
fi

if ! rustc --version --verbose >/dev/null || ! cargo --version >/dev/null; then
  print -u2 "Disk Map: Rust could not start. Install or repair a stable Rust toolchain before running this launcher."
  exit 1
fi

# Use the version declared by the project, even when Homebrew pnpm is older.
project_pnpm=$(node -p "require('./package.json').packageManager")
npx --yes "$project_pnpm" install --frozen-lockfile
exec npx --yes "$project_pnpm" tauri dev
