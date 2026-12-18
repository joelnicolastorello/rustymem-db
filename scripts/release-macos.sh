#!/bin/sh
# Builds the two macOS release assets on this Mac and uploads them to the GitHub release of a tag,
# packaged like the release workflow does for the other systems. GitHub's macOS runners are
# rarely available, so the workflow no longer builds them.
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

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Builds and packages each target, then uploads archive and checksum; an existing asset stops it.
for target in $TARGETS; do
    rustup target add "$target" > /dev/null
    cargo build --release --locked -p rustymem-db --target "$target"
    asset="rustymem-$target.tar.gz"
    tar -czf "$out/$asset" -C "target/$target/release" rustymem -C "$PWD/scripts" rekey-keychain-macos.sh
    shasum -a 256 "$out/$asset" | cut -d ' ' -f 1 > "$out/$asset.sha256"
    gh release upload "$tag" "$out/$asset" "$out/$asset.sha256" --repo "$REPO"
    echo "uploaded $asset"
done

echo "Done. Run cargo clean when you finish building."
