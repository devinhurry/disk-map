#!/bin/zsh
set -e

export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")"

pnpm install --frozen-lockfile
exec pnpm tauri dev
