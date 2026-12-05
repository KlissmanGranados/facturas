#!/usr/bin/env bash
# Manual test run: prompts for credentials and for every security question the
# user registered with the bank (it shows two at random per login), without
# echoing secrets, then runs the CLI with a visible browser.
# Usage: scripts/try-banesco.sh <account-suffix> <from YYYY-MM-DD> <to YYYY-MM-DD> <output.json>
# Prints the parsed result (status succeeded | failed) as JSON into <output.json>.
set -uo pipefail

if [[ $# -ne 4 ]]; then
	echo "usage: $0 <account-suffix> <from> <to> <output.json>" >&2
	exit 2
fi
suffix=$1 from=$2 to=$3 out=$4
here=$(cd "$(dirname "$0")/.." && pwd)

read -rp "Usuario: " user
read -rsp "Clave: " pass; echo

# Questions and answers as alternating lines, read by the node snippet below.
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
BANESCO_USER=$user BANESCO_PASS=$pass BANESCO_QA=$qa \
SUFFIX=$suffix FROM=$from TO=$to node -e '
const e = process.env;
const lines = e.BANESCO_QA.split("\n").filter((line) => line !== "");
const securityAnswers = [];
for (let i = 0; i + 1 < lines.length; i += 2) {
  securityAnswers.push({ question: lines[i], answer: lines[i + 1] });
}
process.stdout.write(JSON.stringify({
  username: e.BANESCO_USER,
  password: e.BANESCO_PASS,
  securityAnswers,
  accountSuffix: e.SUFFIX,
  from: e.FROM,
  to: e.TO
}));
' | node "$here/src/infrastructure/cli/cli.ts" banesco --headed > "$out"
status=$?
unset user pass qa question answer
echo "exit=$status, result in $out"
