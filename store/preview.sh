#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
dst=../target/store
mkdir -p "$dst"
swiftc -D PREVIEW -parse-as-library -warnings-as-errors Sources/*.swift Tests/Preview.swift -o "$dst/preview"
for lang in en zh-Hans; do
  "$dst/preview" "$dst/$lang.png" -AppleLanguages "($lang)"
done
