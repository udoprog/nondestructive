#!/bin/sh
# Replace data/ with a data-* release tag of yaml-test-suite.
set -eu
cd "$(dirname "$0")"
repo=https://github.com/yaml/yaml-test-suite
tag=${1:-$(git ls-remote --tags --refs "$repo" 'data-*' | sed 's|.*refs/tags/||' | sort | tail -n1)}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git clone --quiet --depth 1 --branch "$tag" "$repo" "$tmp/suite"
rm -rf data
mkdir data
# Copy case directories only (the tag also holds tags/ and name/ symlink trees).
for d in "$tmp"/suite/*/; do
    name=$(basename "$d")
    case "$name" in name|tags) continue ;; esac
    cp -R "$d" "data/$name"
done
echo "$tag" > TAG
echo "vendored $tag"
