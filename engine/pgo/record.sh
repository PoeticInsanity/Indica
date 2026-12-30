#!/usr/bin/env bash
# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
here=$(cd "$(dirname "$0")" && { pwd -W 2>/dev/null || pwd; })
. "$here/common.sh"

package=${COROQ_PGO_PACKAGE:-}
launcher=
seconds=0
args=()
while [ $# -gt 0 ]; do
    case $1 in
        --package) package=${2:?--package needs a folder}; shift 2 ;;
        --seconds) seconds=${2:?--seconds needs a number}; shift 2 ;;
        *) args+=("$1"); shift ;;
    esac
done
set -- "${args[@]+"${args[@]}"}"
command=${1:-}
[ $# -gt 0 ] && shift

stop_file=$runs/STOP
min_ran=${COROQ_PGO_MIN_FUNCTIONS:-1000}

tasks() {
    MSYS2_ARG_CONV_EXCL='*' tasklist /FO CSV /NH 2>/dev/null | tr -d '\r'
}
running() {
    tasks | grep -qi "^\"$1\","
}

game_running() {
    powershell.exe -NoProfile -NonInteractive -Command \
        "Get-CimInstance Win32_Process -Filter \"Name='coroq-engine.exe'\" | ForEach-Object { \$_.CommandLine }" \
        2>/dev/null | tr -d '\r' | grep -Eqi 'coroq-engine\.exe"?[[:space:]]+(play|run)([[:space:]]|$)'
}

need_package() {
    [ -n "$package" ] || die "give the package folder: --package <folder with Indica.exe and native\\>"
    package=$(cygpath -m "$package" 2>/dev/null || printf '%s' "$package")
    if [ -f "$package/Indica.exe" ]; then launcher=Indica.exe
    elif [ -f "$package/Coroq.exe" ]; then launcher=Coroq.exe
    else die "$package is not an Indica package (Indica.exe and native/coroq-engine.exe)"; fi
    [ -f "$package/native/coroq-engine.exe" ] ||
        die "$package is not an Indica package ($launcher and native/coroq-engine.exe)"
}

scenes() {
    grep -v '^[[:space:]]*\(#\|$\)' "$here/scenes.txt"
}

current_run() {
    [ -f "$runs/latest" ] || die "no recording yet in $runs"
    cat "$runs/latest"
}

new_run() {
    local run
    run=$(date +%Y%m%d-%H%M%S)
    mkdir -p "$runs/$run/scenes" "$runs/$run/current"
    printf '%s' "$run" >"$runs/latest"
    printf '%s' "$run"
}

build() {
    local flags program
    flags="'-Cprofile-generate=$runs/unfiled','-Clink-arg=/EXPORT:__llvm_profile_write_file'"
    flags="$flags,'-Clink-arg=/EXPORT:__llvm_profile_reset_counters',$shared_flags"
    mkdir -p "$runs/unfiled"
    echo "pgo: the instrumented build, in $instrumented_target" >&2
    CARGO_TARGET_DIR=$instrumented_target cargo +"$TOOLCHAIN" build --locked --release --target "$T" \
        -p coroq-engine --bin coroq-engine --bin coroq-watch --config "target.$T.rustflags=[$flags]"
    for program in "${programs[@]}"; do
        echo "pgo: $program" >&2
        pgo_py instrumented "$instrumented_out/$program" || die "$program carries no profile counters"
    done
    pgo_py exports "$instrumented_out/coroq-engine.exe" __llvm_profile_write_file __llvm_profile_reset_counters ||
        die "coroq-engine.exe does not export the profile runtime: the engine could neither checkpoint nor reset"
    echo "pgo: instrumented programs ready in $instrumented_out" >&2
}

swap_in() {
    local program
    for program in "${programs[@]}"; do
        [ -f "$instrumented_out/$program" ] || die "no instrumented $program: run \`record.sh build\` first"
        if [ ! -f "$package/native/$program.pgo-original" ]; then
            mv "$package/native/$program" "$package/native/$program.pgo-original"
        fi
        cp -f "$instrumented_out/$program" "$package/native/$program"
    done
    echo "pgo: the package runs the instrumented programs (record.sh restore puts its own back)" >&2
}

restore() {
    local program
    [ -n "$package" ] || return 0
    for program in "${programs[@]}"; do
        if [ -f "$package/native/$program.pgo-original" ]; then
            mv -f "$package/native/$program.pgo-original" "$package/native/$program"
        fi
    done
    echo "pgo: the package's own programs are back" >&2
}

start_launcher() {
    local run=$1
    export LLVM_PROFILE_FILE="$runs/$run/current/coroq-%m.profraw"
    case $LLVM_PROFILE_FILE in
        *%m*) ;;
        *) die "LLVM_PROFILE_FILE needs %m: each checkpoint adds to the file, then the counters restart" ;;
    esac
    export COROQ_PGO_RESET_AFTER_COMPILE=1
    export COROQ_PGO_STOP_FILE=$stop_file
    export COROQ_LAUNCHER_UPDATES=0
    unset COROQ_PGO_CHECKPOINT_S COROQ_EXIT_AFTER_SECONDS
    if running Indica.exe || running Coroq.exe || running coroq-desktop.exe; then
        if [ -f "$runs/launcher-run" ] && [ "$(cat "$runs/launcher-run")" = "$run" ]; then
            return 0
        fi
        die "close Indica first: a launcher started outside this recording does not pass its settings to the game"
    fi
    [ -n "$launcher" ] || { [ -f "$package/Indica.exe" ] && launcher=Indica.exe || launcher=Coroq.exe; }
    printf '%s' "$run" >"$runs/launcher-run"
    (cd "$package" && exec "./$launcher" </dev/null >/dev/null 2>&1) &
    echo "pgo: the launcher is starting" >&2
}

scene_summary() {
    local profdata=$1 file=$2
    "$profdata" show "$file" | sed -n 's/^Total functions: /functions: /p; s/^Total count: /total count: /p' | tr '\n' ' '
}

record_scene() {
    local run=$1 name=$2 description=$3 profdata ran started aside
    profdata=$(llvm_profdata)
    if game_running; then
        die "a game is running: end it first"
    fi
    mkdir -p "$runs/$run/current" "$runs/$run/scenes"
    if compgen -G "$runs/$run/current/*.profraw" >/dev/null; then
        aside=$runs/$run/unfiled-$(date +%H%M%S)
        mkdir -p "$aside"
        mv "$runs/$run/current/"*.profraw "$aside/"
    fi
    rm -f "$stop_file"
    start_launcher "$run"
    echo
    echo "=== scene $name: $description"
    echo "    Start the game from the launcher (Play). Once the game is loaded and steady, play the scene;"
    echo "    then quit the game (F10 > Quit, or \`bash pgo/record.sh stop\` in another window)."
    if [ "$seconds" -gt 0 ]; then
        echo "    The game ends by itself $seconds s after it starts."
    fi
    until game_running; do sleep 3; done
    started=$(date +%s)
    echo "pgo: the game is running" >&2
    while game_running; do
        if [ "$seconds" -gt 0 ] && [ $(($(date +%s) - started)) -ge "$seconds" ] && [ ! -f "$stop_file" ]; then
            : >"$stop_file"
        fi
        sleep 3
    done
    for _ in $(seq 15); do running coroq-engine.exe || break; sleep 2; done
    rm -f "$stop_file"
    compgen -G "$runs/$run/current/*.profraw" >/dev/null ||
        { echo "pgo: scene $name wrote no profile (was the game started from this launcher?)" >&2; return 1; }
    rm -rf "$runs/$run/scenes/$name.previous"
    if [ -d "$runs/$run/scenes/$name" ]; then
        mv "$runs/$run/scenes/$name" "$runs/$run/scenes/$name.previous"
    fi
    mkdir -p "$runs/$run/scenes/$name"
    mv "$runs/$run/current/"*.profraw "$runs/$run/scenes/$name/"
    "$profdata" merge --failure-mode=all -o "$runs/$run/scenes/$name.profdata" "$runs/$run/scenes/$name/"*.profraw
    ran=$("$profdata" show --covered "$runs/$run/scenes/$name.profdata" | grep -c . || true)
    echo "pgo: scene $name: $ran functions ran; $(scene_summary "$profdata" "$runs/$run/scenes/$name.profdata")" >&2
    if [ "$ran" -lt "$min_ran" ]; then
        echo "pgo: scene $name looks empty (under $min_ran functions ran: quit before steady play?)" >&2
        return 1
    fi
}

merge() {
    local run=$1 profdata inputs=() name weight description out=$here/coroq.profdata
    profdata=$(llvm_profdata)
    while read -r name weight description; do
        if [ -f "$runs/$run/scenes/$name.profdata" ]; then
            inputs+=("--weighted-input=$weight,$runs/$run/scenes/$name.profdata")
        else
            echo "pgo: scene $name was not recorded in run $run" >&2
        fi
    done < <(scenes)
    [ ${#inputs[@]} -gt 0 ] || die "no scene recorded in run $run"
    "$profdata" merge --failure-mode=all -o "$runs/$run/coroq.profdata" "${inputs[@]}"
    cp -f "$runs/$run/coroq.profdata" "$out"
    echo "pgo: $out merged from ${#inputs[@]} scene(s) of run $run" >&2
}

coverage() {
    local run=${1:-} profdata list=() name weight description
    profdata=$(llvm_profdata)
    if [ -n "$run" ]; then
        while read -r name weight description; do
            if [ -f "$runs/$run/scenes/$name.profdata" ]; then
                list+=("$name=$runs/$run/scenes/$name.profdata")
            fi
        done < <(scenes)
    fi
    pgo_py coverage "$profdata" "$here/coroq.profdata" "${list[@]+"${list[@]}"}"
}

record_all() {
    local run name weight description answer
    need_package
    if running Indica.exe || running Coroq.exe || running coroq-desktop.exe; then
        die "close Indica first: the launcher must start with the recording's settings"
    fi
    build
    run=$(new_run)
    trap restore EXIT
    swap_in
    while read -r name weight description; do
        read -r -p "Press Enter to record scene $name (weight $weight)... " </dev/tty
        until record_scene "$run" "$name" "$description"; do
            read -r -p "Scene $name again? [Y/n] " answer </dev/tty
            case ${answer:-y} in [nN]*) break ;; esac
        done
    done < <(scenes)
    echo "pgo: all scenes played: close the launcher" >&2
    restore
    trap - EXIT
    merge "$run"
    coverage "$run"
    bash "$here/build.sh"
}

case $command in
    all) record_all ;;
    build) build ;;
    scene)
        name=${1:?record.sh scene <name>}
        need_package
        description=$(scenes | awk -v n="$name" '$1 == n { $1 = ""; $2 = ""; sub(/^ +/, ""); print }')
        if ! { [ -f "$runs/latest" ] && [ -d "$runs/$(cat "$runs/latest")" ]; }; then
            new_run >/dev/null
        fi
        trap restore EXIT
        swap_in
        record_scene "$(current_run)" "$name" "${description:-$name}"
        ;;
    stop)
        mkdir -p "$runs"
        : >"$stop_file"
        echo "pgo: stop file written: the game ends within a second" >&2
        ;;
    merge) merge "${1:-$(current_run)}" ;;
    verify)
        coverage "${1:-$( [ -f "$runs/latest" ] && cat "$runs/latest" || true)}"
        bash "$here/build.sh"
        ;;
    restore)
        need_package
        restore
        ;;
    *) sed -n '5,19p' "$here/record.sh" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac
