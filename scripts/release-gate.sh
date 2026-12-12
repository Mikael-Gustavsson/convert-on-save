#!/bin/sh
# release-gate.sh: finns en lyckad release-kontroll på GitHub för en commit (beslut 0124)?
#
# Godkänner commiten om arbetsflödet release-check.yml har lyckats för den, eller för en
# tidigare commit där skillnaden bara rör dokumentation: samma sökvägar som paths-ignore
# i .github/workflows/release-check.yml (docs/, examples/, *.md, .github/ISSUE_TEMPLATE/).
# Skriver ut den godkända körningens commit och URL.
#
#   scripts/release-gate.sh [<commit>]        (standard HEAD)
#
# Kräver git (med historiken), gh (inloggad, eller GH_TOKEN) och en klon av repot.
# Slutkod 0: godkänd. 1: ingen lyckad körning som täcker commiten. 2: användningsfel.

set -eu

target=$(git rev-parse --verify "${1:-HEAD}^{commit}") || { echo "unknown commit: ${1:-HEAD}" >&2; exit 2; }

# Sant om alla ändrade sökvägar mellan $1 och $target är dokumentation.
docs_only() {
    git diff --name-only "$1" "$target" | while IFS= read -r path; do
        case "$path" in
            docs/*|examples/*|*.md|.github/ISSUE_TEMPLATE/*) ;;
            *) echo "$path" ;;
        esac
    done | { ! read -r _; }
}

runs=$(gh run list --workflow release-check.yml --status success --limit 50 \
    --json headSha,url --jq '.[] | "\(.headSha) \(.url)"') || { echo "cannot list release-check runs" >&2; exit 2; }

found=$(echo "$runs" | while read -r sha url; do
    [ -n "$sha" ] || continue
    git cat-file -e "$sha^{commit}" 2>/dev/null || continue
    # Bara körningar på target eller dess förfäder räknas.
    git merge-base --is-ancestor "$sha" "$target" || continue
    if [ "$sha" = "$target" ] || docs_only "$sha"; then
        echo "$sha $url"
        break
    fi
done)
if [ -n "$found" ]; then
    echo "release-check passed for ${found%% *} (target $target): ${found#* }"
    exit 0
fi
echo "no successful release-check run covers $target; run: gh workflow run release-check.yml -f ref=$target" >&2
exit 1
