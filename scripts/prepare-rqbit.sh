#!/usr/bin/env bash
# Fetch the pinned rqbit revision (ADR-0002) and apply the patches in rust/patches/.
# Output goes to third_party/ (git-ignored). The [patch] section in rust/Cargo.toml points there.
set -euo pipefail

REV=088b5c987a2ded11c0141cbe806e570d11e90c4f
SHA256=3365dcde68308a13403849ccd154a3726bb357a87d50aa5db874232a1b78699b

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/third_party/rqbit-${REV:0:8}"

if [ -f "$DEST/.prepared" ]; then
  echo "rqbit already prepared at $DEST"
  exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

curl -fsSL -o "$TMP/rqbit.tar.gz" "https://codeload.github.com/anefzaoui/rqbit/tar.gz/$REV"
echo "$SHA256  $TMP/rqbit.tar.gz" | sha256sum -c -

# The tarball has symlinks (README/LICENSE aliases). Windows runners cannot create them without
# privileges, and none of them is needed to build the crates, so they are skipped.
tar -tvzf "$TMP/rqbit.tar.gz" | awk '$1 ~ /^l/ { print $6 }' > "$TMP/symlinks.txt"
mkdir -p "$TMP/x"
tar xzf "$TMP/rqbit.tar.gz" -C "$TMP/x" --exclude-from="$TMP/symlinks.txt"
rm -rf "$DEST"
mkdir -p "$ROOT/third_party"
mv "$TMP/x/rqbit-$REV" "$DEST"

for patch in "$ROOT"/rust/patches/*.patch; do
  echo "applying $(basename "$patch")"
  (cd "$DEST" && git apply "$patch")
done

touch "$DEST/.prepared"
echo "rqbit prepared at $DEST"
