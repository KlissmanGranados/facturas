#!/usr/bin/env bash
# Manual test run against Mercantil en Línea Personas: prompts for credentials
# and registered security questions (without echoing secrets), then runs the CLI
# with a visible browser.
# Usage: scripts/try-mercantil.sh <account-suffix> <from YYYY-MM-DD> <to YYYY-MM-DD> <output.json> [last-reference]
# Prints the parsed result (status succeeded | failed) as JSON into <output.json>.
set -uo pipefail

if [[ $# -lt 4 || $# -gt 5 ]]; then
	echo "usage: $0 <account-suffix> <from> <to> <output.json> [last-reference]" >&2
	exit 2
fi
suffix=$1 from=$2 to=$3 out=$4 last=${5:-}
here=$(cd "$(dirname "$0")/.." && pwd)

read -rp "Usuario: " user
read -rsp "Clave: " pass; echo

qa=""
echo "Security questions ('*' as question for one answer to all; empty line to finish):"
while true; do
	read -rp "Question: " question
	[[ -z $question ]] && break
	read -rsp "Answer: " answer; echo
	qa+="$question"$'\n'"$answer"$'\n'
	[[ $question == "*" ]] && break
done

# Passed through the environment so no secret appears in argv.
MERCANTIL_USER=$user MERCANTIL_PASS=$pass MERCANTIL_QA=$qa \
SUFFIX=$suffix FROM=$from TO=$to LAST=$last node -e '
const e = process.env;
const lines = e.MERCANTIL_QA.split("\n").filter((line) => line !== "");
const securityAnswers = [];
for (let i = 0; i + 1 < lines.length; i += 2) {
  securityAnswers.push({ question: lines[i], answer: lines[i + 1] });
}
process.stdout.write(JSON.stringify({
  username: e.MERCANTIL_USER,
  password: e.MERCANTIL_PASS,
  securityAnswers,
  accountSuffix: e.SUFFIX,
  from: e.FROM,
  to: e.TO,
  ...(e.LAST ? { lastReference: e.LAST } : {})
}));
' | node "$here/src/infrastructure/cli/cli.ts" mercantil --headed > "$out"
status=$?
unset user pass qa question answer
echo "exit=$status, result in $out"
