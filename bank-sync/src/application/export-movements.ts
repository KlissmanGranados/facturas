import { SyncError } from '../domain/errors.ts';
import type { ExportRequest } from '../domain/export-request.ts';
import type { ExportSuccess } from '../domain/statement.ts';
import type { BankGateway, KeyedLock, SlotPool, StatementParser } from './ports.ts';

export interface ExportMovementsOptions {
	/** Upper bound for one export, login and download included. */
	timeoutMs: number;
}

const DEFAULT_OPTIONS: ExportMovementsOptions = { timeoutMs: 150_000 };

/**
 * Use case: export one account's movements from its bank and parse them. It
 * picks the bank adapter, keeps one session per bank user, bounds concurrent
 * browsers and enforces a deadline.
 */
export class ExportMovements {
	readonly #gateways: Map<string, BankGateway>;
	readonly #parsers: Map<string, StatementParser>;
	readonly #sessions: KeyedLock;
	readonly #slots: SlotPool;
	readonly #options: ExportMovementsOptions;

	constructor(
		gateways: BankGateway[],
		parsers: StatementParser[],
		sessions: KeyedLock,
		slots: SlotPool,
		options: ExportMovementsOptions = DEFAULT_OPTIONS
	) {
		this.#gateways = new Map();
		for (const gateway of gateways) {
			if (this.#gateways.has(gateway.bank)) {
				throw new Error(`Duplicate bank gateway: ${gateway.bank}`);
			}
			this.#gateways.set(gateway.bank, gateway);
		}
		this.#parsers = new Map();
		for (const parser of parsers) {
			if (this.#parsers.has(parser.format)) {
				throw new Error(`Duplicate statement parser: ${parser.format}`);
			}
			this.#parsers.set(parser.format, parser);
		}
		this.#sessions = sessions;
		this.#slots = slots;
		this.#options = options;
	}

	banks(): string[] {
		return [...this.#gateways.keys()].sort();
	}

	supports(bank: string): boolean {
		return this.#gateways.has(bank);
	}

	/**
	 * `signal` lets the caller cancel; `owner` labels the session lock (the run id).
	 */
	async execute(request: ExportRequest, signal?: AbortSignal, owner?: string): Promise<ExportSuccess> {
		const gateway = this.#gateways.get(request.bank);
		if (!gateway) {
			throw new SyncError('UNKNOWN_BANK', `No adapter for bank "${request.bank}"`);
		}
		const releaseSession = await this.#sessions.tryAcquire(`${request.bank}:${request.credentials.username}`, owner);
		if (!releaseSession) {
			throw new SyncError('SESSION_BUSY', 'An export for this bank user is already running');
		}
		try {
			const releaseSlot = this.#slots.tryAcquire();
			if (!releaseSlot) {
				throw new SyncError('CAPACITY_EXCEEDED', 'Every browser slot is in use');
			}
			const deadline = AbortSignal.timeout(this.#options.timeoutMs);
			const stop = signal ? AbortSignal.any([signal, deadline]) : deadline;
			let statement;
			try {
				statement = await gateway.exportMovements(request, stop);
			} catch (error) {
				// Whatever the adapter threw while being stopped, the cause is the abort.
				if (stop.aborted) {
					throw new SyncError(
						'TIMEOUT',
						deadline.aborted
							? `Export exceeded its ${this.#options.timeoutMs} ms deadline`
							: 'Export cancelled by the caller'
					);
				}
				throw error;
			} finally {
				releaseSlot();
			}
			const parser = this.#parsers.get(statement.format);
			if (!parser) {
				throw new SyncError('PARSE_FAILED', `No parser for statement format "${statement.format}"`);
			}
			return {
				format: statement.format,
				fileName: statement.fileName,
				period: { from: request.from, to: request.to },
				movements: parser.parse(statement.text),
				rawText: statement.text
			};
		} finally {
			await releaseSession();
		}
	}
}
