// Composition root: the only place that knows every adapter. A new bank is a
// new BankGateway (and, for a new file format, a StatementParser) added below.

import { ExportMovements } from './application/export-movements.ts';
import type { KeyedLock } from './application/ports.ts';
import { BanescoGateway } from './infrastructure/banks/banesco/banesco-gateway.ts';
import { BanescoTxtParser } from './infrastructure/banks/banesco/banesco-parser.ts';
import { BrowserProfiles } from './infrastructure/browser/browser-profiles.ts';
import { InMemoryKeyedLock, InMemorySlotPool } from './infrastructure/locking/in-memory.ts';

export interface CompositionOptions {
	profilesDir: string;
	maxBrowsers: number;
	stepTimeoutMs: number;
	exportTimeoutMs: number;
	headless: boolean;
	log: (message: string) => void;
	/** Session lock; defaults to in-memory (one process: tests, CLI). */
	sessions?: KeyedLock;
}

export function buildExporter(options: CompositionOptions): ExportMovements {
	const profiles = new BrowserProfiles(options.profilesDir);
	const gateways = [
		new BanescoGateway({
			profiles,
			headless: options.headless,
			stepTimeoutMs: options.stepTimeoutMs,
			log: (message) => options.log(`[banesco] ${message}`)
		})
	];
	const parsers = [new BanescoTxtParser()];
	return new ExportMovements(
		gateways,
		parsers,
		options.sessions ?? new InMemoryKeyedLock(),
		new InMemorySlotPool(options.maxBrowsers),
		{ timeoutMs: options.exportTimeoutMs }
	);
}
