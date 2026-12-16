#!/usr/bin/env bash
set -euo pipefail

OUT_DIR="${1:-dist}"
mkdir -p "$OUT_DIR"

STAGE="$OUT_DIR/handcraft-linux-x64"
rm -rf "$STAGE"
mkdir -p "$STAGE/catalog"

cp target/release/handcraft "$STAGE/handcraft"
cp target/release/handcraft-worker "$STAGE/handcraft-worker"
cp catalog/models.json "$STAGE/catalog/models.json"
cp LICENSE "$STAGE/LICENSE"
cp THIRD-PARTY-LICENSES.txt "$STAGE/THIRD-PARTY-LICENSES.txt"

tar -czf "$OUT_DIR/Handcraft-linux-x64.tar.gz" -C "$OUT_DIR" "handcraft-linux-x64"
