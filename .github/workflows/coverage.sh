#!/usr/bin/env bash
set -euo pipefail

llvm_bin=$(rustc +nightly --print target-libdir)/../bin
export PATH="$llvm_bin:$PATH"
cd target/llvm-cov-target

# Match each profile to the executable or proc macro that wrote it.
declare -A binaries
while IFS= read -r -d '' binary; do
    id=$(llvm-readobj --notes "$binary" | awk '/Build ID:/ { print $3 }')
    binaries[$id]=$binary
done < <(find debug -type f -perm -100 ! -name 'build_script_*' -print0)

# Merging profiles across binaries can hide calls behind another binary's unused functions.
printf '%s\n' *.profraw | sed 's/_[0-9]*\.profraw$//' | sort -u | while read -r group; do
    profile="$RUNNER_TEMP/$group.profdata"
    llvm-profdata merge -sparse "${group}_"*.profraw -o "$profile"
    id=$(llvm-profdata show --binary-ids "$profile" | sed '1,/^Binary IDs:/d')
    binary=${binaries[$id]:?No coverage binary for build ID $id}
    # grcov counts a numeric zero as a taken branch. Use its unhit marker.
    llvm-cov export --format=lcov --check-binary-ids --instr-profile="$profile" \
        --ignore-filename-regex='/benches/' "$binary" "$GITHUB_WORKSPACE/crates" |
        sed -e 's|^SF:.*/crates/|SF:crates/|' -e '/^BRDA:/s/,0$/,-/' > "$RUNNER_TEMP/$group.info"
done
