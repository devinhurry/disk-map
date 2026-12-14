#!/bin/zsh
set -e

export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")"

# Use the version declared by the project, even when Homebrew pnpm is older.
project_pnpm=$(node -p "require('./package.json').packageManager")
npx --yes "$project_pnpm" install --frozen-lockfile
exec npx --yes "$project_pnpm" tauri dev
