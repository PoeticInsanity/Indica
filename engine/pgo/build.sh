#!/usr/bin/env bash
# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
here=$(cd "$(dirname "$0")" && { pwd -W 2>/dev/null || pwd; })
. "$here/common.sh"

profile=$(cygpath -m "${COROQ_PGO_PROFILE:-$here/coroq.profdata}" 2>/dev/null || printf '%s' "${COROQ_PGO_PROFILE:-$here/coroq.profdata}")
[ -f "$profile" ] || die "no profile at $profile: record one (README.md)"
gate=${COROQ_PGO_GATE:-1}
variants=${COROQ_PGO_VARIANTS:-x86-64-v3 znver5 znver4}
for variant in $variants; do
    case $variant in
        x86-64-v3 | znver5 | znver4) ;;
        *) die "COROQ_PGO_VARIANTS: unknown build $variant (x86-64-v3, znver5, znver4)" ;;
    esac
done

flags="'-Cprofile-use=$profile','-Cllvm-args=-pgo-warn-missing-function','-Cllvm-args=-no-pgo-warn-mismatch-comdat-weak=false'"
if [ "${COROQ_PGO_EXTTSP:-1}" = 1 ]; then
    flags="$flags,'-Cllvm-args=-enable-ext-tsp-block-placement=true','-Cllvm-args=-hot-callsite-threshold=1000'"
fi
flags="$flags,$shared_flags"
mkdir -p "$optimized_out/previous"

build_variant() {
    local variant=$1 cargo_profile out log report variant_flags status=0 fresh=0 sized=0 program built shipped
    local bins=() shipped_names=()
    case $variant in
        x86-64-v3)
            cargo_profile=release out=$optimized_out report=$optimized_out/PGO-REPORT.txt variant_flags=$flags
            bins=(--bin coroq-engine --bin coroq-watch) shipped_names=("${programs[@]}")
            ;;
        znver5)
            cargo_profile=$zen5_profile out=$zen5_out report=$optimized_out/PGO-REPORT-znver5.txt
            variant_flags="$flags,'-Ctarget-cpu=znver5','-Clink-arg=/PDBALTPATH:${zen5_program%.exe}.pdb'"
            bins=(--bin coroq-engine) shipped_names=("$zen5_program")
            ;;
        znver4)
            cargo_profile=$zen4_profile out=$zen4_out report=$optimized_out/PGO-REPORT-znver4.txt
            variant_flags="$flags,'-Ctarget-cpu=znver4','-Clink-arg=/PDBALTPATH:${zen4_program%.exe}.pdb'"
            bins=(--bin coroq-engine) shipped_names=("$zen4_program")
            ;;
    esac
    mkdir -p "$out"
    log=$out/pgo-build.json
    for shipped in "${shipped_names[@]}"; do
        rm -f "$optimized_out/$shipped.refused"
        if [ -f "$optimized_out/$shipped" ]; then
            cp -f "$optimized_out/$shipped" "$optimized_out/previous/$shipped"
        fi
    done

    cargo +"$TOOLCHAIN" build --locked --profile "$cargo_profile" --target "$T" -p coroq-engine "${bins[@]}" \
        --config "target.$T.rustflags=[$variant_flags]" --message-format=json "${cargo_args[@]+"${cargo_args[@]}"}" \
        >"$log" || status=$?

    echo "pgo: $variant, profile $profile (ext-TSP ${COROQ_PGO_EXTTSP:-1})" >&2
    pgo_py gate "$log" --profile "$profile" --report "$report" --enforce "$gate" \
        --max-missing "${COROQ_PGO_MAX_MISSING:-499}" --max-mismatch "${COROQ_PGO_MAX_MISMATCH:-5}" || fresh=$?
    [ "$status" = 0 ] || die "the $variant build failed (exit $status)"
    [ "$fresh" != 2 ] || die "the $variant build reported errors"

    if [ "$variant" != x86-64-v3 ]; then
        cp -f "$out/coroq-engine.exe" "$optimized_out/${shipped_names[0]}"
        if [ -f "$out/coroq_engine.pdb" ]; then
            cp -f "$out/coroq_engine.pdb" "$optimized_out/${shipped_names[0]%.exe}.pdb"
        fi
    fi
    for program in "${shipped_names[@]}"; do
        if pgo_py instrumented "$optimized_out/$program" >/dev/null; then
            die "$program carries profile counters: an instrumented build is not a release build"
        fi
    done
    built=$optimized_out/${shipped_names[0]}
    {
        echo "target CPU: $variant"
        echo "ext-TSP: ${COROQ_PGO_EXTTSP:-1}"
        pgo_py sizes "$built" --baseline "$optimized_out/previous/${shipped_names[0]}" \
            --max-kb "${COROQ_PGO_MAX_FUNCTION_KB:-1024}" --max-growth-pct "${COROQ_PGO_MAX_TEXT_GROWTH_PCT:-10}" \
            --symbolizer "$(command -v llvm-symbolizer 2>/dev/null || true)" || sized=$?
        exit "$sized"
    } | tee -a "$report" || sized=$?

    if [ "$fresh" != 0 ] || [ "$sized" != 0 ]; then
        if [ "$gate" = 0 ]; then
            echo "pgo: $variant over a gate's limit, not enforced (COROQ_PGO_GATE=0)" >&2
        else
            for program in "${shipped_names[@]}"; do
                mv -f "$optimized_out/$program" "$optimized_out/$program.refused"
            done
            echo "freshness or size gate: refused, programs renamed *.refused" >>"$report"
            echo "pgo: $variant refused by the freshness or size gate (see $report): record a new profile (README.md)" >&2
            exit 3
        fi
    fi
    echo "pgo: $built ($report)" >&2
}

cargo_args=("$@")
for variant in $variants; do
    build_variant "$variant"
done
