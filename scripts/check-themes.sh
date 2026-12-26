#!/bin/bash
# Check that the text of every theme can be read on its surfaces.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p macos/.build
swiftc -parse-as-library -o macos/.build/check-themes scripts/check-themes.swift macos/Sources/Found/Themes/*.swift
macos/.build/check-themes
