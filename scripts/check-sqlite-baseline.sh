#!/usr/bin/env bash
set -euo pipefail

binary=${1:?usage: check-sqlite-baseline.sh BINARY}
disassembly=$(objdump -d --no-show-raw-insn --disassemble=sqlite3_initialize "$binary")
if ! grep -q '<sqlite3_initialize>:' <<< "$disassembly"; then
  echo 'Cannot find sqlite3_initialize in release binary' >&2
  exit 1
fi

# Vector instructions with a VEX/EVEX mnemonic require AVX or later. SQLite's
# startup routine must work on x86-64 CPUs that do not support AVX.
if awk '$1 ~ /^[[:xdigit:]]+:$/ && $2 ~ /^v[a-z0-9]+$/ { print; found = 1 } END { exit !found }' <<< "$disassembly"; then
  echo 'SQLite initialization contains AVX instructions' >&2
  exit 1
fi
echo 'SQLite initialization uses the x86-64 baseline'
