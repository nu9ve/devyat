#!/bin/zsh
# Gate local antes de cada commit: copia fijada de nu9ve/core y pruebas Swift.
# devyat no tiene CI; esto se corre a mano.
set -euo pipefail
cd "${0:A:h:h}"
bash vendor/nu9ve-core/scripts/sync-core.sh --check
log=$(mktemp -t devyat-check)
trap 'rm -f "$log"' EXIT
if swift test --package-path apps/mac >"$log" 2>&1; then
    grep -E "Test run with|Executed .* tests" "$log" | tail -2
else
    grep -E "error:|failed|Test run with|Executed .* tests" "$log" | tail -20
    exit 1
fi
