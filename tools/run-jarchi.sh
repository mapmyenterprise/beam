#!/usr/bin/env bash
# Runs a jArchi script headlessly via the Archi command-line application (Linux).
# The Linux counterpart of tools/run-jarchi.ps1; setup in knowledge/headless-cli.md, section "Linux".
#
#   tools/run-jarchi.sh -s tests/<name>.ajs [-m <file>.archimate] [-t <seconds>]
#
# Archi binary: $ARCHI_BIN, else "archiLinux" in tools/archi-config.json (~ = $HOME).
# Exit code: Archi's, 124 on timeout.
set -euo pipefail

usage() { echo "usage: $0 -s <script.ajs> [-m <model.archimate>] [-t <timeout seconds, default 120>]" >&2; exit 2; }

script="" model="" timeout_sec=120
while getopts "s:m:t:h" opt; do
    case $opt in
        s) script=$OPTARG ;;
        m) model=$OPTARG ;;
        t) timeout_sec=$OPTARG ;;
        *) usage ;;
    esac
done
[[ -n $script ]] || usage

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cfg="$here/archi-config.json"
cfg_value() { sed -n "s/^ *\"$1\": *\"\\([^\"]*\\)\".*/\\1/p" "$cfg" | head -n 1; }

archi=${ARCHI_BIN:-$(cfg_value archiLinux)}
archi=${archi/#\~/$HOME}
cli_app=$(cfg_value cliApplication)
cli_app=${cli_app:-com.archimatetool.commandline.app}

[[ -n $archi ]] || { echo "No Archi binary: set ARCHI_BIN or archiLinux in $cfg" >&2; exit 2; }
[[ -x $archi ]] || { echo "Archi not found or not executable: $archi" >&2; exit 2; }
[[ -f $script ]] || { echo "Script not found: $script" >&2; exit 2; }
script=$(realpath "$script")
args=(-application "$cli_app" -consoleLog -nosplash)
if [[ -n $model ]]; then
    [[ -f $model ]] || { echo "Model not found: $model" >&2; exit 2; }
    args+=(--loadModel "$(realpath "$model")")
fi
args+=(--script.runScript "$script")

# Without its user scripts folder jArchi fails every script with "Invalid CommonJS root folder"
# (error-log 2026-10-23); the GUI creates it, the CLI does not.
data_dir=$(sed -n 's/^-Ddata.location=@user.home\///p' "$(dirname "$archi")/Archi.ini" 2>/dev/null | head -n 1)
mkdir -p "$HOME/${data_dir:-Documents/Archi}/scripts"

echo "=== jArchi headless run ==="
echo "Archi : $archi"
echo "Model : ${model:-(none)}"
echo "Script: $script"
echo "==========================="

out=$(mktemp)
trap 'rm -f "$out"' EXIT
set +e
timeout "$timeout_sec" "$archi" "${args[@]}" 2>&1 | grep -v '^WARNING: Using incubator modules' | tee "$out"
code=${PIPESTATUS[0]}
set -e

if [[ $code -eq 124 ]]; then
    echo
    echo "[run-jarchi] TIMEOUT after ${timeout_sec}s - process killed."
    echo "  Likely a blocking GUI call (window.prompt/alert/file picker) in the script."
fi
# Archi exits 0 even when the script throws; the error only shows in the output.
if grep -qE 'Exception|Error:|Could not' "$out"; then
    echo
    echo "[run-jarchi] output indicates a problem - check it above."
fi
echo
echo "[run-jarchi] exit code: $code"
exit "$code"
