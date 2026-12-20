# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later

T=x86_64-pc-windows-msvc
TOOLCHAIN=1.98.1
engine=$(cd "$here/.." && { pwd -W 2>/dev/null || pwd; })
cd "$engine"

die() {
    echo "pgo: $*" >&2
    exit 1
}

for prefix in COROQ_ KELVAROQ_; do
    for name in $(compgen -e | grep -i "^$prefix."); do
        new=COROQ_${name:${#prefix}}
        if [ -n "${!new+x}" ]; then
            echo "env: $new and $name are both set; $new is used" >&2
        else
            export "$new=${!name}"
            echo "env: $name is read under its old name; use $new. The old name stops working in 1.4" >&2
        fi
        unset "$name"
    done
done

export RUSTC_WRAPPER="" CARGO_BUILD_RUSTC_WRAPPER=""
export MSYS2_ARG_CONV_EXCL='*'
for name in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS; do
    if [ -n "${!name-}" ]; then
        echo "pgo: $name is set: ignored by this build" >&2
        unset "$name"
    fi
done

home=$(cygpath -m "$HOME" 2>/dev/null || printf '%s' "$HOME")
shared_flags="'--remap-path-prefix=$home=/build'"
target_dir=$(cygpath -m "${CARGO_TARGET_DIR:-$engine/target}" 2>/dev/null || printf '%s' "${CARGO_TARGET_DIR:-$engine/target}")
optimized_out=$target_dir/$T/release
instrumented_target=${COROQ_PGO_GEN_TARGET_DIR:-$target_dir/pgo-gen}
instrumented_out=$instrumented_target/$T/release
runs=${COROQ_PGO_RUNS:-$target_dir/pgo-runs}
programs=(coroq-engine.exe coroq-watch.exe)
zen5_program=coroq-engine-znver5.exe
zen5_profile=release-znver5
zen5_out=$target_dir/$T/$zen5_profile

python=
for candidate in python python3 py; do
    if command -v "$candidate" >/dev/null 2>&1 && "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 8))' 2>/dev/null; then
        python=$candidate
        break
    fi
done
pgo_py() {
    [ -n "$python" ] || die "Python 3.8 or later is needed on PATH"
    "$python" "$here/pgo.py" "$@"
}

llvm_profdata() {
    local tool want have
    tool=${LLVM_PROFDATA:-$(rustc +"$TOOLCHAIN" --print sysroot)/lib/rustlib/$T/bin/llvm-profdata.exe}
    [ -x "$tool" ] || die "no llvm-profdata for Rust $TOOLCHAIN: run \`rustup component add llvm-tools --toolchain $TOOLCHAIN\` (or set LLVM_PROFDATA)"
    want=$(rustc +"$TOOLCHAIN" -vV | sed -n 's/^LLVM version: \([0-9]*\).*/\1/p')
    have=$("$tool" --version | sed -n 's/.*LLVM version \([0-9]*\).*/\1/p' | head -n 1)
    [ "$want" = "$have" ] || die "$tool is LLVM $have; Rust $TOOLCHAIN is LLVM $want"
    printf '%s' "$tool"
}
