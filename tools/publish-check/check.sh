#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch_published() {
  local name=$1 version=$2 out=$3
  local status
  status=$(curl -sS -L -o "$out" -w '%{http_code}' \
    -A "untwist-ci-publish-check" \
    "https://static.crates.io/crates/$name/$name-$version.crate")
  case "$status" in
    200) return 0 ;;
    403 | 404) return 1 ;;
    *)
      echo "::error::crates.io answered $status for $name $version" >&2
      exit 2
      ;;
  esac
}

extract() {
  local name=$1 published=$2 local_crate=$3
  local dir="$work/cmp/$name"
  mkdir -p "$dir/published" "$dir/local"
  tar -xzf "$published" -C "$dir/published"
  tar -xzf "$local_crate" -C "$dir/local"
}

compare_crate() {
  local name=$1 version=$2
  local dir="$work/cmp/$name"
  diff -r -q \
    -x Cargo.toml -x .cargo_vcs_info.json -x Cargo.lock \
    "$dir/published/$name-$version" "$dir/local/$name-$version" \
    | sed "s#$dir/##g"
}

shared_version() {
  python3 -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["workspace"]["package"]["version"])' "$root/Cargo.toml"
}

published_list=()
publishable=()
while IFS=$'\t' read -r name version; do
  publishable+=("$name:$version")
  if fetch_published "$name" "$version" "$work/$name-$version.crate"; then
    echo "$name $version is on crates.io, comparing"
    published_list+=("$name:$version")
  else
    echo "$name $version is not on crates.io"
  fi
done < <(cargo metadata --no-deps --format-version 1 --manifest-path "$root/Cargo.toml" \
  | jq -r --arg shared "$(shared_version)" \
    '.packages[] | select(.publish != [] and .version != $shared) | [.name, .version] | @tsv')

if [ ${#published_list[@]} -eq 0 ]; then
  exit 0
fi

packages=()
for entry in "${publishable[@]}"; do
  packages+=(-p "${entry%%:*}")
done

cargo package "${packages[@]}" --no-verify --allow-dirty --quiet \
  --manifest-path "$root/Cargo.toml" --target-dir "$work/target"

failed=0
for entry in "${published_list[@]}"; do
  name=${entry%%:*}
  version=${entry#*:}
  extract "$name" "$work/$name-$version.crate" "$work/target/package/$name-$version.crate"
  changes=$(compare_crate "$name" "$version" || true)
  if [ -n "$changes" ]; then
    echo "::error::$name $version is already on crates.io but its contents changed; bump its version"
    echo "$changes"
    failed=1
  fi
done
exit $failed
