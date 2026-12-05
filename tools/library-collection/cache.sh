#!/bin/bash
set -euo pipefail
usage() {
  echo "usage: cache.sh pull <cache-dir> <tag>     download and verify every batch of the shared cache" >&2
  echo "       cache.sh batch <cache-dir> <out-dir> pack the entries the shared cache lacks into one batch" >&2
  echo "       cache.sh upload <out-dir> <tag>      upload the batches in <out-dir> to the shared cache" >&2
  echo "       cache.sh push <cache-dir> <tag>      batch and upload in one step" >&2
  exit 2
}
[ $# -eq 3 ] || usage
repo=${GH_REPO:-Sorte1/untwist}
BATCH='^batch-[0-9a-f]{64}\.tar$'
ENTRY='^entries/[0-9a-f]{64}\.gz$'

check_tag() {
  if ! printf '%s' "$1" | grep -Eq '^library-cache-e[0-9]+$'; then
    echo "$1 is not a library-cache-e<epoch> tag" >&2
    exit 1
  fi
}

check_batch() {
  local file=$1 name sha
  name=$(basename "$file")
  if ! printf '%s' "$name" | grep -Eq "$BATCH"; then
    echo "$name is not a batch-<sha256>.tar name" >&2
    exit 1
  fi
  sha=$(sha256sum "$file" | cut -d' ' -f1)
  if [ "batch-$sha.tar" != "$name" ]; then
    echo "$name: SHA-256 is $sha" >&2
    exit 1
  fi
  if tar -tvf "$file" | cut -c1 | grep -v '^[-d]$' | grep -q .; then
    echo "$name holds an entry that is neither a file nor a folder" >&2
    exit 1
  fi
  if tar -tf "$file" | grep -Ev "^(SHA256SUMS|entries/|${ENTRY:1:-1})\$" | grep -q .; then
    echo "$name holds a path other than SHA256SUMS and entries/<sha256>.gz" >&2
    exit 1
  fi
}

import_batch() {
  local file=$1 cache=$2 scratch
  scratch=$(mktemp -d "$cache/import.XXXXXX")
  tar -xf "$file" --no-same-owner --no-same-permissions -C "$scratch"
  if ! (cd "$scratch" && sha256sum --quiet --strict -c SHA256SUMS); then
    echo "$(basename "$file"): an entry differs from SHA256SUMS" >&2
    rm -rf "$scratch"
    exit 1
  fi
  if [ "$(cut -c67- "$scratch/SHA256SUMS" | sort)" != "$(cd "$scratch" && find entries -type f | sort)" ]; then
    echo "$(basename "$file"): SHA256SUMS does not list exactly the entries" >&2
    rm -rf "$scratch"
    exit 1
  fi
  mkdir -p "$cache/entries"
  cp -n "$scratch"/entries/*.gz "$cache/entries/"
  (cd "$scratch/entries" && ls) >> "$cache/remote.txt"
  rm -rf "$scratch"
}

pull() {
  local cache=$1 tag=$2 assets asset download
  check_tag "$tag"
  mkdir -p "$cache"
  touch "$cache/pulled.txt" "$cache/remote.txt"
  if ! assets=$(gh release view "$tag" --repo "$repo" --json assets -q '.assets[].name'); then
    echo "no release $tag in $repo yet: the cache starts empty"
    return
  fi
  download=$(mktemp -d "$cache/download.XXXXXX")
  for asset in $assets; do
    printf '%s' "$asset" | grep -Eq "$BATCH" || continue
    grep -qxF "$asset" "$cache/pulled.txt" && continue
    gh release download "$tag" --repo "$repo" --pattern "$asset" --dir "$download"
    check_batch "$download/$asset"
    import_batch "$download/$asset" "$cache"
    rm -f "$download/$asset"
    echo "$asset" >> "$cache/pulled.txt"
  done
  rmdir "$download"
  sort -u -o "$cache/remote.txt" "$cache/remote.txt"
  echo "$(wc -l < "$cache/remote.txt") entries in the shared cache, $(find "$cache/entries" -name '*.gz' 2>/dev/null | wc -l) here"
}

batch() {
  local cache=$1 out=$2 staging count sha
  mkdir -p "$out"
  touch "$cache/remote.txt"
  staging=$(mktemp -d "$cache/batch.XXXXXX")
  mkdir "$staging/entries"
  count=0
  for entry in "$cache"/entries/*.gz; do
    [ -e "$entry" ] || continue
    grep -qxF "$(basename "$entry")" "$cache/remote.txt" && continue
    cp "$entry" "$staging/entries/"
    count=$((count + 1))
  done
  if [ "$count" -eq 0 ]; then
    rm -rf "$staging"
    echo "no entries the shared cache lacks" >&2
    return
  fi
  (cd "$staging" && find entries -type f | LC_ALL=C sort | xargs sha256sum > SHA256SUMS)
  LC_ALL=C tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX --format=gnu \
    -C "$staging" -cf "$staging.tar" SHA256SUMS entries
  sha=$(sha256sum "$staging.tar" | cut -d' ' -f1)
  mv "$staging.tar" "$out/batch-$sha.tar"
  rm -rf "$staging"
  echo "$count entries in $out/batch-$sha.tar" >&2
}

upload() {
  local out=$1 tag=$2 file epoch
  check_tag "$tag"
  epoch=${tag#library-cache-e}
  shopt -s nullglob
  local files=("$out"/batch-*.tar)
  if [ ${#files[@]} -eq 0 ]; then
    echo "no batch to upload"
    return
  fi
  for file in "${files[@]}"; do
    check_batch "$file"
  done
  if ! gh release view "$tag" --repo "$repo" > /dev/null 2>&1; then
    gh release create "$tag" --repo "$repo" --prerelease --latest=false \
      --title "Library table cache, shape epoch $epoch" \
      --notes "Per package-version tables for cargo xtask library-collection build (see tools/library-collection/README.md). Each batch-<sha256>.tar holds entries/<key>.gz and their SHA256SUMS."
  fi
  gh release upload "$tag" --repo "$repo" "${files[@]}"
}

push() {
  local cache=$1 tag=$2 out
  check_tag "$tag"
  out=$(mktemp -d "$cache/push.XXXXXX")
  batch "$cache" "$out"
  upload "$out" "$tag"
  for file in "$out"/batch-*.tar; do
    [ -e "$file" ] || continue
    tar -tf "$file" | grep -E "$ENTRY" | sed 's|^entries/||' >> "$cache/remote.txt"
    basename "$file" >> "$cache/pulled.txt"
  done
  sort -u -o "$cache/remote.txt" "$cache/remote.txt"
  rm -rf "$out"
}

case $1 in
  pull) pull "$2" "$3" ;;
  batch) batch "$2" "$3" ;;
  upload) upload "$2" "$3" ;;
  push) push "$2" "$3" ;;
  *) usage ;;
esac
