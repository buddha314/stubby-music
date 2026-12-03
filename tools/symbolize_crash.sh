#!/usr/bin/env bash
# Turn a crash report from a release build back into functions and source lines.
#
#   tools/symbolize_crash.sh <crash-NNN.txt> [symbols file]
#
# A release ships stripped (reduce-release-size): its crash reports carry each frame as
# an offset into the executable ("Frame offsets"), and tools/build_release.sh keeps the
# symbols beside the build, in target/dist/symbols/<os>/. Keep that folder for every
# build you ship: a report can only be read with the symbols of the very build that
# wrote it (its "Build:" line names it).
#
# Linux symbols (<game>.debug) are read with addr2line from binutils. Windows builds
# keep a .pdb; read those with llvm-symbolizer --obj=<game>.pdb.
set -euo pipefail
repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
report="${1:?usage: tools/symbolize_crash.sh <crash report> [symbols file]}"
package="$(python3 -c 'import tomllib; print(tomllib.load(open("'"$repo_dir"'/jackdaw.toml","rb"))["package"])')"
symbols="${2:-${repo_dir}/target/dist/symbols/linux/${package}.debug}"
[[ -f "$symbols" ]] || { echo "no symbols at $symbols (build with tools/build_release.sh linux)" >&2; exit 1; }
command -v addr2line >/dev/null || { echo "addr2line not found (Fedora: binutils)" >&2; exit 1; }

offsets="$(sed -n 's/^Frame offsets ([^)]*): //p' "$report")"
[[ -n "$offsets" ]] || { echo "$report has no frame offsets (an older build?)" >&2; exit 1; }
grep -E '^(Build|Panic|At):' "$report"
echo
# Offsets marked `?` were outside the executable (system libraries): left as they are.
for offset in $offsets; do
    if [[ "$offset" == \?* ]]; then
        echo "$offset  (outside the game)"
    else
        echo "$offset  $(addr2line -e "$symbols" -f -C -i -p "$offset" | paste -sd ' ' -)"
    fi
done
