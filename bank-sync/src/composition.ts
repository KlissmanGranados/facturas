// Composition root: the only place that knows every adapter. A new bank is a
// new BankGateway (and, for a new file format, a StatementParser) added below.

import { ExportMovements } from './application/export-movements.ts';
import type { KeyedLock } from './application/ports.ts';
import { BanescoGateway } from './infrastructure/banks/banesco/banesco-gateway.ts';
import { BanescoTxtParser } from './infrastructure/banks/banesco/banesco-parser.ts';
import { BdvGateway } from './infrastructure/banks/bdv/bdv-gateway.ts';
import { BdvOnlineParser } from './infrastructure/banks/bdv/bdv-parser.ts';
import { MercantilGateway } from './infrastructure/banks/mercantil/mercantil-gateway.ts';
import { MercantilOnlineParser } from './infrastructure/banks/mercantil/mercantil-parser.ts';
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
		}),
		new BdvGateway({
			profiles,
			headless: options.headless,
			stepTimeoutMs: options.stepTimeoutMs,
			log: (message) => options.log(`[bdv] ${message}`)
		}),
		new MercantilGateway({
			profiles,
			headless: options.headless,
			stepTimeoutMs: options.stepTimeoutMs,
			log: (message) => options.log(`[mercantil] ${message}`)
		})
	];
	const parsers = [new BanescoTxtParser(), new BdvOnlineParser(), new MercantilOnlineParser()];
	return new ExportMovements(
		gateways,
		parsers,
		options.sessions ?? new InMemoryKeyedLock(),
		new InMemorySlotPool(options.maxBrowsers),
		{ timeoutMs: options.exportTimeoutMs }
	);
}
