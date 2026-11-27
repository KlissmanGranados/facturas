// Driving adapter for manual runs: same use case as the queue consumer.
// Usage: <json on stdin> | node src/infrastructure/cli/cli.ts <bank> [--headed]
// Prints the parsed result as in contract C3 (status succeeded | failed) on
// stdout; progress goes to stderr. stdin is the flat request: username,
// password, securityAnswers, accountSuffix, from, to.
// Exit codes: 0 ok, 2 invalid input, 3 bank error (including PARSE_FAILED), 1 unexpected failure.

import { homedir } from 'node:os';
import { join } from 'node:path';
import { text } from 'node:stream/consumers';

import { buildExporter } from '../../composition.ts';
import { SyncError } from '../../domain/errors.ts';
import { parseExportRequest } from '../../domain/export-request.ts';

function print(payload: unknown): void {
	process.stdout.write(`${JSON.stringify(payload)}\n`);
}

async function main(): Promise<number> {
	const args = process.argv.slice(2);
	const bank = args.find((arg) => !arg.startsWith('--'));
	if (!bank) {
		process.stderr.write('usage: cli.ts <bank> [--headed] < request.json\n');
		return 2;
	}
	const exporter = buildExporter({
		profilesDir: process.env.PROFILES_DIR || join(homedir(), '.cache', 'facturas-bank-sync'),
		maxBrowsers: 1,
		stepTimeoutMs: 20_000,
		exportTimeoutMs: 300_000,
		headless: !args.includes('--headed'),
		log: (message) => process.stderr.write(`${message}\n`)
	});
	try {
		let body: unknown;
		try {
			body = JSON.parse(await text(process.stdin));
		} catch {
			throw new SyncError('INVALID_INPUT', 'stdin is not valid JSON');
		}
		const statement = await exporter.execute(parseExportRequest(bank, body));
		print({ status: 'succeeded', ...statement });
		return 0;
	} catch (error) {
		if (error instanceof SyncError) {
			print({ status: 'failed', error: { code: error.code, message: error.message, detail: error.detail } });
			return error.code === 'INVALID_INPUT' || error.code === 'UNKNOWN_BANK' ? 2 : 3;
		}
		print({
			status: 'failed',
			error: { code: 'EXPORT_FAILED', message: error instanceof Error ? error.message : String(error) }
		});
		return 1;
	}
}

process.exitCode = await main();
