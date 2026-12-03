#!/bin/sh
# Replace data/ with a release tag of toml-test, restricted to TOML 1.0.0.
set -eu
cd "$(dirname "$0")"
repo=https://github.com/toml-lang/toml-test
tag=${1:-$(git ls-remote --tags --refs "$repo" 'v*' | sed 's|.*refs/tags/||' | sort -V | tail -n1)}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git clone --quiet --depth 1 --branch "$tag" "$repo" "$tmp/suite"
rm -rf data
mkdir data
list="$tmp/suite/tests/files-toml-1.0.0"
if [ -f "$list" ]; then
    while IFS= read -r f; do
        case "$f" in valid/*|invalid/*) ;; *) continue ;; esac
        mkdir -p "data/$(dirname "$f")"
        cp "$tmp/suite/tests/$f" "data/$f"
    done < "$list"
else
    cp -R "$tmp/suite/tests/valid" "$tmp/suite/tests/invalid" data/
fi
echo "$tag" > TAG
echo "vendored $tag"
