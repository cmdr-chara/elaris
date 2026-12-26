#!/usr/bin/env bash
# Installs the pinned create-dmg release into <directory> after checking its SHA-256, and prints the directory to add to PATH.
# Usage: install-create-dmg.sh <directory>
set -euo pipefail

version=1.3.0
sha256=c50d2bc97c3d6292642bac55f530d247eaf4bf65ee605f26b4caf339383e381c
destination="${1:?usage: install-create-dmg.sh <directory>}"
if [[ -e "$destination" ]]; then
  echo "create-dmg destination must be new: $destination" >&2
  exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
archive="$work/create-dmg.tar.gz"
curl --fail --silent --show-error --location -o "$archive" \
  "https://github.com/create-dmg/create-dmg/archive/refs/tags/v$version.tar.gz"
actual="$(shasum -a 256 "$archive" | cut -d ' ' -f 1)"
if [[ "$actual" != "$sha256" ]]; then
  echo "create-dmg $version archive SHA-256 mismatch" >&2
  exit 1
fi
mkdir -p "$destination"
tar -xzf "$archive" -C "$destination" --strip-components 1
echo "$destination"
