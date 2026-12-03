#!/usr/bin/env bash
# Copy the shared engine tools from the template into this game, unchanged, or check
# whether they are current.
#
#   tools/update_engine_tools.sh [TEMPLATE_DIR]           copy them
#   tools/update_engine_tools.sh --check [TEMPLATE_DIR]   list the ones that differ; changes nothing
#
# TEMPLATE_DIR defaults to $ENGINE_TEMPLATE or ../us-outpost-31. Files come from a
# template commit, never its working tree, so unmerged or uncommitted work there never
# leaks into a game: the template's origin/main (fetched first; by --check at most
# hourly), or HEAD when TEMPLATE_DIR is given (a worktree at template/main, as
# updating-from-the-template makes). $ENGINE_TEMPLATE_REF overrides either.
#
# These files are identical in every game made from VerdantAI/us-outpost-31; improve
# them there, then run this in each game. Game-specific steps belong in
# tools/game_hooks.sh, which this never touches. Review the diff and commit it.
#
# --check exits 1 when files differ, listing each with why: the template changed it, or
# the game did (copying would overwrite that). In a terminal it offers to copy; in CI,
# for agents, or with ENGINE_TOOLS_NO_PROMPT=1 it only reports. With no template beside
# the game it says so and exits 0. tools/ci_local.sh and `tools/jackdaw.sh
# open|prepare|check` run it.
set -euo pipefail
repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
mode=copy
if [[ "${1:-}" == --check ]]; then
    mode=check
    shift
fi
explicit_dir="${1:-}"
shared=(
    tools/jackdaw.sh
    tools/engine_sync.py
    tools/check_engine_pins.py
    tools/test_engine_pins.py
    tools/bevy_main_forks.py
    tools/timed_play.py
    tools/update_engine_tools.sh
    tools/test_update_engine_tools.py
    tools/check_skills.py
    tools/jackdaw_lods.py
    tools/test_jackdaw_lods.py
    tools/build_steam_audio_sdk.sh
    tools/steam-audio-sdk.lock
    docs/ENGINE-UPDATES.md
    # Stack-level agent skills (true of every game on this stack; AGENTS.md *Agents*).
    .agents/skills/updating-the-engine/SKILL.md
    .agents/skills/adding-a-dependency/SKILL.md
    .agents/skills/updating-from-the-template/SKILL.md
    .agents/skills/sharing-tool-changes/SKILL.md
)
self=tools/update_engine_tools.sh
template_dir="${explicit_dir:-${ENGINE_TEMPLATE:-${repo_dir}/../us-outpost-31}}"
if ! template="$(cd -- "$template_dir" 2>/dev/null && pwd)" \
        || ! git -C "$template" rev-parse --git-dir >/dev/null 2>&1; then
    if [[ "$mode" == check ]]; then
        echo "Shared engine tools: no template checkout at ${template_dir} to compare with; skipped."
        exit 0
    fi
    echo "No template checkout at ${template_dir}" >&2
    exit 1
fi
if [[ "$template" == "$repo_dir" ]]; then
    [[ "$mode" == check ]] && exit 0
    echo "This is the template itself; nothing to copy." >&2
    exit 0
fi

# The commit to take files from.
if [[ -n "${ENGINE_TEMPLATE_REF:-}" ]]; then
    ref="$ENGINE_TEMPLATE_REF"
elif [[ -n "$explicit_dir" ]]; then
    ref=HEAD
else
    ref=origin/main
    fetched="$(git -C "$template" rev-parse --git-path FETCH_HEAD)"
    [[ "$fetched" == /* ]] || fetched="${template}/${fetched}"
    if [[ "$mode" == copy || ! -f "$fetched" || -n "$(find "$fetched" -mmin +60 2>/dev/null)" ]]; then
        timeout 15 git -C "$template" fetch -q origin main 2>/dev/null \
            || echo "note: could not fetch the template; using its last known origin/main" >&2
    fi
    git -C "$template" rev-parse -q --verify "${ref}^{commit}" >/dev/null || ref=HEAD
fi
commit="$(git -C "$template" rev-parse --short "${ref}^{commit}")"

# Is <file> at the template commit the same as the game's copy?
current() { cmp -s <(git -C "$template" show "${ref}:$1" 2>/dev/null) "${repo_dir}/$1"; }

# Replace <file> with the template commit's, keeping its mode. A rename, not a rewrite
# in place: a running bash script (jackdaw.sh, this one) keeps reading its old copy.
take() {
    local file="$1" dest="${repo_dir}/$1" tmp file_mode
    file_mode="$(git -C "$template" ls-tree --format='%(objectmode)' "$ref" -- "$file")"
    [[ -n "$file_mode" ]] || { echo "${file} is not in the template at ${commit}" >&2; exit 1; }
    mkdir -p "$(dirname "$dest")"
    tmp="$(mktemp "${dest}.XXXXXX")"
    git -C "$template" show "${ref}:${file}" > "$tmp"
    chmod "${file_mode: -3}" "$tmp"
    mv -f "$tmp" "$dest"
}

if [[ "$mode" == check ]]; then
    synced="$(cat "${repo_dir}/.template-sync" 2>/dev/null || true)"
    stale=()
    for file in "${shared[@]}"; do
        current "$file" && continue
        if [[ ! -e "${repo_dir}/${file}" ]]; then
            why="new in the template"
        elif ! git -C "$repo_dir" diff --quiet HEAD -- "$file" 2>/dev/null; then
            why="edited here, uncommitted: copying overwrites it"
        elif [[ -n "$synced" ]] && cmp -s <(git -C "$template" show "${synced}:${file}" 2>/dev/null) "${repo_dir}/${file}"; then
            why="changed in the template"
        elif [[ -n "$synced" ]]; then
            why="changed here since the last sync: move that to the template first (sharing-tool-changes)"
        else
            why="differs"
        fi
        stale+=("$file")
        printf '  %-50s %s\n' "$file" "$why"
    done
    if (( ${#stale[@]} == 0 )); then
        echo "Shared engine tools match the template (${commit})."
        exit 0
    fi
    printf '%s of the shared engine tools differ from the template (%s); listed above.\n' "${#stale[@]}" "$commit"
    current "$self" || echo "  (${self} itself differs: the template's list may name more files)"
    echo "  Update: tools/update_engine_tools.sh, then review the diff and commit it."
    if [[ -t 0 && -t 2 && -z "${CI:-}" && -z "${ENGINE_TOOLS_NO_PROMPT:-}" ]]; then
        read -r -p "Copy them from the template now? [y/N] " answer || answer=
        if [[ "$answer" == [yY]* ]]; then
            ENGINE_TEMPLATE_REF="$ref" bash "${repo_dir}/${self}" ${explicit_dir:+"$explicit_dir"} || exit 1
            echo "Copied. Review with git diff and commit; changed tools take effect from their next run."
            exit 0
        fi
    fi
    exit 1
fi

# The template's list may have grown: take its version of this script first, then run
# that, so one run copies every file it names (UPDATE_ENGINE_TOOLS_SELF stops a loop).
if [[ -z "${UPDATE_ENGINE_TOOLS_SELF:-}" ]] && ! current "$self"; then
    take "$self"
    echo "Updated ${self} from the template; running the new version." >&2
    UPDATE_ENGINE_TOOLS_SELF=1 ENGINE_TEMPLATE_REF="$ref" exec bash "${repo_dir}/${self}" ${explicit_dir:+"$explicit_dir"}
fi
for file in "${shared[@]}"; do
    take "$file"
done
echo "Copied ${#shared[@]} shared files from ${template} (${commit})."
git -C "$repo_dir" status --short -- "${shared[@]}"
python3 "${repo_dir}/tools/test_engine_pins.py" >/dev/null 2>&1 && echo "Pin check tests pass here." \
    || { echo "Pin check tests fail in this game; see python3 tools/test_engine_pins.py" >&2; exit 1; }
