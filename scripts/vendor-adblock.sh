#!/usr/bin/env bash
# Re-makes bridge/vendor/adblock: the adblock crate exactly as published on crates.io at <version>, plus bridge/vendor/adblock.patch,
# which lets an engine read its compiled filters from memory the caller owns (`Engine::data` and `Engine::from_data`).
# Every page process maps one read-only copy of the filters that way. Only bridge/content-blocker uses the crate.
# Run it when Ladybird's pin moves to another adblock release, then build: a patch that no longer applies fails here, and
# the change goes back in by hand. If upstream takes the change, delete bridge/vendor/adblock and its `[patch.crates-io]` entry
# instead.
# Usage: scripts/vendor-adblock.sh <version>     e.g. scripts/vendor-adblock.sh 0.13.5
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
version="${1:?usage: scripts/vendor-adblock.sh <version>}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
source scripts/lib/fetch-crate.sh
fetch_crate adblock "$version" "$tmp/crate.tar.gz"
tar -xzf "$tmp/crate.tar.gz" -C "$tmp"
rm -rf bridge/vendor/adblock
mv "$tmp/adblock-$version" bridge/vendor/adblock
git apply --directory=bridge/vendor/adblock bridge/vendor/adblock.patch
echo "bridge/vendor/adblock: adblock $version + bridge/vendor/adblock.patch"
