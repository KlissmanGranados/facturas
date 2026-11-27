#!/usr/bin/env bash
# Manual test run against BDVenlínea: prompts for credentials without echoing
# them, then runs the CLI with a visible browser. BDV only lists the last
# movements, so the dates only fill the request (the gateway ignores them).
# Usage: scripts/try-bdv.sh <account-suffix> <output.json> [last-reference]
# Prints the parsed result (status succeeded | failed) as JSON into <output.json>.
set -uo pipefail

if [[ $# -lt 2 || $# -gt 3 ]]; then
	echo "usage: $0 <account-suffix> <output.json> [last-reference]" >&2
	exit 2
fi
suffix=$1 out=$2 last=${3:-}
here=$(cd "$(dirname "$0")/.." && pwd)

read -rp "Usuario: " user
read -rsp "Clave: " pass; echo

# Passed through the environment so no secret appears in argv.
BDV_USER=$user BDV_PASS=$pass SUFFIX=$suffix LAST=$last node -e '
const e = process.env;
const today = new Date().toISOString().slice(0, 10);
process.stdout.write(JSON.stringify({
  username: e.BDV_USER,
  password: e.BDV_PASS,
  accountSuffix: e.SUFFIX,
  from: today,
  to: today,
  ...(e.LAST ? { lastReference: e.LAST } : {})
}));
' | node "$here/src/infrastructure/cli/cli.ts" bdv --headed > "$out"
status=$?
unset user pass
echo "exit=$status, result in $out"
