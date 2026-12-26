#!/usr/bin/env bash
set -euo pipefail

declare -A TARGETS=(
  [untwist]="untwist:lib untwist:big_bundle untwist:cascade_walk untwist:closed_eval untwist:depth_refusal untwist:fuel untwist:fuzz_regressions untwist:interest untwist:layers_attribution untwist:pass_masks untwist:real_world untwist:reflow_reuse untwist:rename_independent_decode untwist:scoped_rounds untwist:scoping_patch untwist:shared_spans untwist:simple_scoping untwist:unit_outcomes untwist:unsafe_fuel untwist:untranspile_attribution untwist:untranspile_idempotence untwist:untranspile_shapes"
  [eval]="untwist-eval:lib untwist-eval:compile_deep untwist-eval:compile_deep_statements untwist-eval:compile_depth untwist-eval:compile_entry_sessions untwist-eval:compile_forms untwist-eval:compile_forms_deep untwist-eval:compile_statement_fuzz untwist-eval:compile_statements untwist-eval:fuel_exact untwist-eval:konst untwist-eval:rotation_hoist untwist-eval:walker_pins"
  [passes]="untwist-core:lib untwist-core:depth_sweep untwist-deobfuscate:compile_differential untwist-deobfuscate:fixtures untwist-deobfuscate:gltf_constant_maps untwist-deobfuscate:readonly_batched untwist-deobfuscate:real_world untwist-deobfuscate:rotation_memo untwist-rename:mangle_exhaustion untwist-rename:mangle_handed_out untwist-rename:oracle_index untwist-unminify:ternary_chain untwist-unminify:ternary_chain_triggers untwist-cli:rename_acceptance untwist-cli:fixed_point"
  [depth]="untwist-cli:depth"
)

RELEASE_ATTRIBUTE='cfg_attr\s*\([^\]]*\bdebug_assertions\b[^\]]*\bignore\b|\bcfg!?\s*\([^\]]*\bnot\s*\(\s*debug_assertions\b|\bcfg!\s*\(\s*debug_assertions\s*\)\s*\{\s*return\b'
TEST_ITEM='#\[\s*(?:\w+::)*test\b|\bdebug_assertions\s*\)[^\]]*\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\b'

including_targets() {
  local file="$1" tests="${1%%/tests/*}/tests" relative includers
  relative="${file#"$tests"/}"
  includers="$(grep -lF "${relative%%/*}/" "$tests"/*.rs 2>/dev/null || true)"
  if [ -z "$includers" ]; then
    echo "$file"
    return
  fi
  while IFS= read -r includer; do
    basename "$includer" .rs
  done <<< "$includers"
}

marked_targets() {
  local file package target
  while IFS= read -r file; do
    package="${file#crates/}"
    package="${package%%/*}"
    case "$file" in
      crates/*/tests/*/*)
        while IFS= read -r target; do
          echo "$package:$target"
        done < <(including_targets "$file")
        continue
        ;;
      crates/*/tests/*.rs) target="$(basename "$file" .rs)" ;;
      *)
        grep -qPz "$TEST_ITEM" "$file" || continue
        target=lib
        ;;
    esac
    echo "$package:$target"
  done < <(grep -rlPz "$RELEASE_ATTRIBUTE" crates --include='*.rs' | sort -u)
}

check() {
  local listed missing
  listed="$(printf '%s\n' "${TARGETS[@]}" | tr ' ' '\n' | sort -u)"
  missing="$(comm -23 <(marked_targets | sort -u) <(echo "$listed"))"
  if [ -n "$missing" ]; then
    echo "release-only tests missing from .github/scripts/release-only.sh:"
    echo "$missing"
    exit 1
  fi
  echo "every release-only test target is listed"
}

run() {
  local group="$1" entry package target status=0
  local -A args=()
  for entry in ${TARGETS[$group]:?unknown group $group}; do
    package="${entry%%:*}"
    target="${entry#*:}"
    if [ "$target" = lib ]; then
      args[$package]+=" --lib"
    else
      args[$package]+=" --test $target"
    fi
  done
  for package in "${!args[@]}"; do
    echo "== cargo test --release -p $package${args[$package]}"
    cargo test --release --locked --no-fail-fast -p "$package" ${args[$package]} || status=1
  done
  return "$status"
}

case "${1:-}" in
  check) check ;;
  run) run "${2:?group}" ;;
  *) echo "usage: $0 check | run <${!TARGETS[*]}>" >&2; exit 2 ;;
esac
