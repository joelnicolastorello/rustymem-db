#!/bin/sh
# Builds the macOS release assets on this Mac and uploads them to the GitHub release of a tag,
# packaged like the release workflows do. It is the fallback for when GitHub's macOS runners are
# unavailable: the release-macos workflow builds the same archives with signed build provenance,
# and archives built here carry the checksum only.
# Usage: sh scripts/release-macos.sh [vX.Y.Z]   (default: the tag of the workspace version)
set -eu

cd "$(dirname "$0")/.."

REPO="joelnicolastorello/rustymem-db"
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"

# Stops with a message.
fail() {
    echo "release-macos: $1" >&2
    exit 1
}

[ "$(uname -s)" = "Darwin" ] || fail "run it on a Mac"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
tag=${1:-v$version}

# The binaries must come from the tagged commit with nothing changed on top.
[ -z "$(git status --porcelain)" ] || fail "the working tree has changes; commit or stash them first"
tag_commit=$(git rev-parse "$tag^{commit}") || fail "no tag $tag here"
[ "$(git rev-parse HEAD)" = "$tag_commit" ] || fail "HEAD is not $tag; run: git checkout $tag"
gh release view "$tag" --repo "$REPO" > /dev/null || fail "no GitHub release for $tag yet; push the tag and let the workflow create it"

# Archives already in the release, for example from the release-macos workflow, stay as they are.
assets=$(gh release view "$tag" --repo "$REPO" --json assets --jq '.assets[].name')
missing=""
for target in $TARGETS; do
    if printf '%s\n' "$assets" | grep -qx "rustymem-$target.tar.gz"; then
        echo "rustymem-$target.tar.gz is already in the release; skipped"
    else
        missing="$missing $target"
    fi
done
if [ -z "$missing" ]; then
    echo "Nothing to do: both macOS archives of $tag are in the release."
    exit 0
fi

# A run of the release-macos workflow still waiting for a runner would upload other archives
# later, so it is cancelled.
runs=$(gh run list --repo "$REPO" --workflow release-macos.yml --branch "$tag" --json databaseId,status --jq '.[] | select(.status != "completed") | .databaseId')
for run in $runs; do
    gh run cancel "$run" --repo "$REPO"
    echo "cancelled release-macos run $run, which was waiting for a macOS runner"
done

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Builds and packages each missing target, then uploads archive and checksum.
for target in $missing; do
    rustup target add "$target" > /dev/null
    cargo build --release --locked -p rustymem-db --target "$target"
    # Hardened runtime, so macOS ignores DYLD_INSERT_LIBRARIES for it (decision 0022).
    codesign --force --sign - --identifier rustymem --options runtime "target/$target/release/rustymem"
    asset="rustymem-$target.tar.gz"
    tar -czf "$out/$asset" -C "target/$target/release" rustymem -C "$PWD/scripts" rekey-keychain-macos.sh
    shasum -a 256 "$out/$asset" | cut -d ' ' -f 1 > "$out/$asset.sha256"
    gh release upload "$tag" "$out/$asset" "$out/$asset.sha256" --repo "$REPO"
    echo "uploaded $asset"
done

echo "Done. Run cargo clean when you finish building."
