#!/usr/bin/env bash
# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
here=$(cd "$(dirname "$0")" && { pwd -W 2>/dev/null || pwd; })
. "$here/common.sh"

profile=$(cygpath -m "${COROQ_PGO_PROFILE:-$here/coroq.profdata}" 2>/dev/null || printf '%s' "${COROQ_PGO_PROFILE:-$here/coroq.profdata}")
[ -f "$profile" ] || die "no profile at $profile: record one (README.md)"
gate=${COROQ_PGO_GATE:-1}

flags="'-Cprofile-use=$profile','-Cllvm-args=-pgo-warn-missing-function','-Cllvm-args=-no-pgo-warn-mismatch-comdat-weak=false'"
if [ "${COROQ_PGO_EXTTSP:-1}" = 1 ]; then
    flags="$flags,'-Cllvm-args=-enable-ext-tsp-block-placement=true','-Cllvm-args=-hot-callsite-threshold=1000'"
fi
flags="$flags,$shared_flags"
mkdir -p "$optimized_out/previous"

report=$optimized_out/PGO-REPORT.txt
log=$optimized_out/pgo-build.json
status=0 fresh=0 sized=0
for program in "${programs[@]}"; do
    rm -f "$optimized_out/$program.refused"
    if [ -f "$optimized_out/$program" ]; then
        cp -f "$optimized_out/$program" "$optimized_out/previous/$program"
    fi
done

cargo +"$TOOLCHAIN" build --locked --release --target "$T" -p coroq-engine --bin coroq-engine --bin coroq-watch \
    --config "target.$T.rustflags=[$flags]" --message-format=json "$@" >"$log" || status=$?

echo "pgo: profile $profile (ext-TSP ${COROQ_PGO_EXTTSP:-1})" >&2
pgo_py gate "$log" --profile "$profile" --report "$report" --enforce "$gate" \
    --max-missing "${COROQ_PGO_MAX_MISSING:-499}" --max-mismatch "${COROQ_PGO_MAX_MISMATCH:-5}" || fresh=$?
[ "$status" = 0 ] || die "the build failed (exit $status)"
[ "$fresh" != 2 ] || die "the build reported errors"

for program in "${programs[@]}"; do
    if pgo_py instrumented "$optimized_out/$program" >/dev/null; then
        die "$program carries profile counters: an instrumented build is not a release build"
    fi
done
built=$optimized_out/${programs[0]}
{
    echo "ext-TSP: ${COROQ_PGO_EXTTSP:-1}"
    pgo_py sizes "$built" --baseline "$optimized_out/previous/${programs[0]}" \
        --max-kb "${COROQ_PGO_MAX_FUNCTION_KB:-1024}" --max-growth-pct "${COROQ_PGO_MAX_TEXT_GROWTH_PCT:-10}" \
        --symbolizer "$(command -v llvm-symbolizer 2>/dev/null || true)" || sized=$?
    exit "$sized"
} | tee -a "$report" || sized=$?

if [ "$fresh" != 0 ] || [ "$sized" != 0 ]; then
    if [ "$gate" = 0 ]; then
        echo "pgo: over a gate's limit, not enforced (COROQ_PGO_GATE=0)" >&2
    else
        for program in "${programs[@]}"; do
            mv -f "$optimized_out/$program" "$optimized_out/$program.refused"
        done
        echo "freshness or size gate: refused, programs renamed *.refused" >>"$report"
        echo "pgo: refused by the freshness or size gate (see $report): record a new profile (README.md)" >&2
        exit 3
    fi
fi
echo "pgo: $built ($report)" >&2
