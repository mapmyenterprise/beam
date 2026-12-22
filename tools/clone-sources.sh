#!/usr/bin/env bash
# Shallow-clones the reference sources into sources/ (gitignored). Linux counterpart of
# tools/clone-sources.ps1; keep the two lists the same.
# Versions match the installed Archi/jArchi used as test oracle (tools/archi-config.json).
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/sources"
mkdir -p "$root"

# name url ref ("-" = default branch)
# GEF Classic + Draw2d as bundled with Archi 5.10 (org.eclipse.gef_3.26.100, draw2d_3.23.100 = tag R_3_29;
# tag names are release trains, not bundle versions): snapping, zoom, alignment, anchors, painting.
repos=(
    "archi   https://github.com/archimatetool/archi.git                      release_5.10.0"
    "jarchi  https://github.com/archimatetool/archi-scripting-plugin.git     v1.12.0"
    "coarchi https://github.com/archimatetool/archi-modelrepository-plugin.git -"
    "gef     https://github.com/eclipse-gef/gef-classic.git                  R_3_29"
)

for r in "${repos[@]}"; do
    read -r name url ref <<<"$r"
    dest="$root/$name"
    if [[ -e $dest ]]; then echo "skip $name (exists)"; continue; fi
    args=(clone --quiet --depth 1)
    [[ $ref != - ]] && args+=(--branch "$ref")
    git -c advice.detachedHead=false "${args[@]}" "$url" "$dest"
    echo "cloned $name $ref"
done
