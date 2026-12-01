#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: $0 check | sign <dir with the .sha256 files> <release tag>" >&2
  exit 2
}

[ $# -ge 1 ] || usage
mode=$1
public_file=${RELEASE_PUBLIC_KEY_FILE:-crates/untwist-cli/release-key.pub}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
umask 077

if [ -z "${SIGNING_KEY:-}" ]; then
  echo "::error::the UNTWIST_RELEASE_SIGNING_KEY secret is not set; docs/mcp.md (Release signing) says how to create it"
  exit 1
fi
public=$(tr -d '[:space:]' < "$public_file")
if ! [[ $public =~ ^[0-9a-f]{64}$ ]]; then
  echo "::error::$public_file holds no Ed25519 public key; docs/mcp.md (Release signing) says how to write it"
  exit 1
fi

key="$work/key.pem"
printf '%s\n' "$SIGNING_KEY" > "$key"
derived=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n')
if [ "$derived" != "$public" ]; then
  echo "::error::the UNTWIST_RELEASE_SIGNING_KEY secret does not belong to the public key in $public_file"
  exit 1
fi
printf '302a300506032b6570032100%s' "$public" | python3 -c 'import sys; sys.stdout.buffer.write(bytes.fromhex(sys.stdin.read()))' > "$work/public.der"
openssl pkey -pubin -inform DER -in "$work/public.der" -out "$work/public.pem"

TARGETS="x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-apple-darwin aarch64-apple-darwin x86_64-pc-windows-msvc"

archive_of() {
  local file=$1 tag=$2 target archive
  for target in $TARGETS; do
    case $target in
      *-windows-*) archive="untwist-$tag-$target.zip" ;;
      *) archive="untwist-$tag-$target.tar.gz" ;;
    esac
    if [ "$file" = "$archive.sha256" ]; then
      printf '%s' "$archive"
      return 0
    fi
  done
  return 1
}

checked_line() {
  local sum=$1 tag=$2 file archive line rest
  file=$(basename "$sum")
  if ! archive=$(archive_of "$file" "$tag"); then
    echo "::error::$file is not the checksum file of a $tag archive"
    return 1
  fi
  line=$(cat "$sum")
  rest=${line:64}
  if [ "$(wc -l < "$sum")" -ne 1 ] \
    || [ "$(wc -c < "$sum")" -ne $((${#line} + 1)) ] \
    || ! [[ ${line:0:64} =~ ^[0-9a-f]{64}$ ]] \
    || { [ "$rest" != "  $archive" ] && [ "$rest" != " *$archive" ]; }; then
    echo "::error::$file is not one SHA-256 line naming $archive"
    return 1
  fi
}

case $mode in
  check)
    echo "the release signing key matches $public_file"
    ;;
  sign)
    [ $# -eq 3 ] || usage
    tag=$3
    if ! [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
      echo "::error::$tag is not a release tag"
      exit 1
    fi
    for sum in "$2"/*.sha256; do
      [ -e "$sum" ] || continue
      checked_line "$sum" "$tag"
    done
    count=0
    for sum in "$2"/*.sha256; do
      [ -e "$sum" ] || continue
      openssl pkeyutl -sign -inkey "$key" -rawin -in "$sum" -out "$sum.sig"
      openssl pkeyutl -verify -pubin -inkey "$work/public.pem" -rawin -in "$sum" -sigfile "$sum.sig" >/dev/null
      count=$((count + 1))
    done
    if [ "$count" -eq 0 ]; then
      echo "::error::no .sha256 files in $2"
      exit 1
    fi
    echo "signed $count checksum files"
    ;;
  *)
    usage
    ;;
esac
