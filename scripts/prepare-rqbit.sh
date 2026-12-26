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
SRC="$TMP/x/rqbit-$REV"

# Apply the patches while the tree is outside the repository. Inside a work tree, `git apply`
# silently skips paths outside the current directory, so a patch could be dropped without error.
for patch in "$ROOT"/rust/patches/*.patch; do
  echo "applying $(basename "$patch")"
  (cd "$SRC" && git apply "$patch")
done

# Sentinel: the M2 patch adds store_verified_piece (rust/patches/0001). Fail loudly if it is missing.
grep -q 'pub async fn store_verified_piece' "$SRC/crates/librqbit/src/torrent_state/live/web_seed.rs" \
  || { echo "patch 0001 did not apply" >&2; exit 1; }

# Sentinel: the M3 patch adds the disable_pex toggle (rust/patches/0002). Fail loudly if it is missing.
grep -q 'pub disable_pex: bool' "$SRC/crates/librqbit/src/session.rs" \
  || { echo "patch 0002 did not apply" >&2; exit 1; }

rm -rf "$DEST"
mkdir -p "$ROOT/third_party"
mv "$SRC" "$DEST"

touch "$DEST/.prepared"
echo "rqbit prepared at $DEST"
