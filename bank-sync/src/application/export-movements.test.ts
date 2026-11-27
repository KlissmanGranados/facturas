import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SyncError } from '../domain/errors.ts';
import type { ExportRequest } from '../domain/export-request.ts';
import type { ExportSuccess, StatementFile } from '../domain/statement.ts';
import { InMemoryKeyedLock, InMemorySlotPool } from '../infrastructure/locking/in-memory.ts';
import { ExportMovements } from './export-movements.ts';
import type { BankGateway, StatementParser } from './ports.ts';

const statement: StatementFile = { format: 'FAKE_TXT', fileName: 'f.txt', text: 'rows' };

/** One movement per non-empty line; a line reading "bad" fails like an unreadable row. */
const fakeParser: StatementParser = {
	format: 'FAKE_TXT',
	parse: (text) =>
		text
			.split('\n')
			.filter((line) => line !== '')
			.map((line, index) => {
				if (line === 'bad') {
					throw new SyncError('PARSE_FAILED', 'unreadable', `line ${index + 1}`);
				}
				return { bookedOn: '2026-11-01', reference: '1', description: line, amountCents: 100, balanceCents: null, rawLine: line };
			})
};

const success: ExportSuccess = {
	format: 'FAKE_TXT',
	fileName: 'f.txt',
	period: { from: '2026-11-01', to: '2026-11-27' },
	movements: [
		{ bookedOn: '2026-11-01', reference: '1', description: 'rows', amountCents: 100, balanceCents: null, rawLine: 'rows' }
	],
	rawText: 'rows'
};

function build(gateways: BankGateway[], slots = 1, options?: { timeoutMs: number }) {
	return new ExportMovements(gateways, [fakeParser], new InMemoryKeyedLock(), new InMemorySlotPool(slots), options);
}

function request(username = 'user01', bank = 'fake'): ExportRequest {
	return {
		bank,
		credentials: { username, password: 'secret123', securityAnswers: [] },
		accountSuffix: '4508',
		from: '2026-11-01',
		to: '2026-11-27'
	};
}

/** A gateway whose exports stay pending until `finish` is called. */
function pendingGateway(bank = 'fake') {
	const pending: (() => void)[] = [];
	const gateway: BankGateway = {
		bank,
		exportMovements: () =>
			new Promise<StatementFile>((resolve) => {
				pending.push(() => resolve(statement));
			})
	};
	// The use case reaches the gateway after awaiting the async lock, so yield first.
	const finishAll = async (): Promise<void> => {
		await new Promise((resolve) => setImmediate(resolve));
		pending.splice(0).forEach((finish) => finish());
	};
	return { gateway, finishAll };
}

function codeOf(code: string) {
	return (error: unknown) => error instanceof SyncError && error.code === code;
}

test('execute delegates to the gateway registered for the bank', async () => {
	const seen: ExportRequest[] = [];
	const gateway: BankGateway = {
		bank: 'fake',
		exportMovements: async (req) => {
			seen.push(req);
			return statement;
		}
	};
	const useCase = build([gateway]);
	assert.deepEqual(await useCase.execute(request()), success);
	assert.equal(seen.length, 1);
	assert.deepEqual(useCase.banks(), ['fake']);
	assert.equal(useCase.supports('fake'), true);
	assert.equal(useCase.supports('other'), false);
});

test('execute rejects a bank with no gateway', async () => {
	const useCase = build([]);
	await assert.rejects(useCase.execute(request()), codeOf('UNKNOWN_BANK'));
});

test('a second export for the same bank user is refused while the first runs', async () => {
	const { gateway, finishAll } = pendingGateway();
	const useCase = build([gateway], 5);
	const first = useCase.execute(request('user01'));
	await assert.rejects(useCase.execute(request('user01')), codeOf('SESSION_BUSY'));
	await finishAll();
	await first;
	// Released after the first finished.
	const again = useCase.execute(request('user01'));
	await finishAll();
	assert.deepEqual(await again, success);
});

test('exports beyond the slot pool are refused and slots come back', async () => {
	const { gateway, finishAll } = pendingGateway();
	const useCase = build([gateway]);
	const first = useCase.execute(request('user01'));
	await assert.rejects(useCase.execute(request('user02')), codeOf('CAPACITY_EXCEEDED'));
	await finishAll();
	await first;
	// The refused user's session lock was released too.
	const next = useCase.execute(request('user02'));
	await finishAll();
	assert.deepEqual(await next, success);
});

test('locks are released when the gateway fails', async () => {
	let fail = true;
	const gateway: BankGateway = {
		bank: 'fake',
		exportMovements: async () => {
			if (fail) {
				throw new SyncError('LOGIN_REJECTED', 'no');
			}
			return statement;
		}
	};
	const useCase = build([gateway]);
	await assert.rejects(useCase.execute(request()), codeOf('LOGIN_REJECTED'));
	fail = false;
	assert.deepEqual(await useCase.execute(request()), success);
});

/** A gateway that only ends when its signal aborts, as a real browser run does. */
function abortableGateway() {
	const signals: AbortSignal[] = [];
	const gateway: BankGateway = {
		bank: 'fake',
		exportMovements: (_req, signal) =>
			new Promise<StatementFile>((_resolve, reject) => {
				signals.push(signal);
				if (signal.aborted) {
					reject(new Error('browser closed'));
				}
				signal.addEventListener('abort', () => reject(new Error('browser closed')), { once: true });
			})
	};
	return { gateway, signals };
}

test('an export that exceeds the deadline is aborted with TIMEOUT and frees its locks', async () => {
	const { gateway, signals } = abortableGateway();
	const useCase = build([gateway], 1, { timeoutMs: 30 });
	await assert.rejects(useCase.execute(request()), (error: unknown) =>
		error instanceof SyncError && error.code === 'TIMEOUT' && /deadline/.test(error.message)
	);
	assert.equal(signals[0].aborted, true);
	// Slot and session are free again.
	await assert.rejects(useCase.execute(request()), codeOf('TIMEOUT'));
});

test('a caller abort cancels the export with TIMEOUT', async () => {
	const { gateway, signals } = abortableGateway();
	const useCase = build([gateway]);
	const caller = new AbortController();
	const running = useCase.execute(request(), caller.signal);
	caller.abort();
	await assert.rejects(running, (error: unknown) =>
		error instanceof SyncError && error.code === 'TIMEOUT' && /cancelled/.test(error.message)
	);
	assert.equal(signals[0].aborted, true);
});

test('duplicate gateways for one bank are a wiring error', () => {
	const { gateway } = pendingGateway();
	assert.throws(() => build([gateway, gateway]), /Duplicate/);
	assert.throws(
		() => new ExportMovements([gateway], [fakeParser, fakeParser], new InMemoryKeyedLock(), new InMemorySlotPool(1)),
		/Duplicate/
	);
});

test('an unreadable statement fails with PARSE_FAILED naming the line and frees its locks', async () => {
	let text = 'a\nbad\n';
	const gateway: BankGateway = { bank: 'fake', exportMovements: async () => ({ ...statement, text }) };
	const useCase = build([gateway]);
	await assert.rejects(useCase.execute(request()), (error: unknown) =>
		error instanceof SyncError && error.code === 'PARSE_FAILED' && error.detail === 'line 2'
	);
	text = '';
	const empty = await useCase.execute(request());
	assert.deepEqual(empty.movements, []);
	assert.equal(empty.rawText, '');
});

test('a statement in a format with no parser fails with PARSE_FAILED', async () => {
	const gateway: BankGateway = { bank: 'fake', exportMovements: async () => ({ ...statement, format: 'OTHER' }) };
	await assert.rejects(build([gateway]).execute(request()), codeOf('PARSE_FAILED'));
});

test('the session lock is keyed by bank and username and labelled with the owner', async () => {
	const calls: [string, string | undefined][] = [];
	const lock = {
		tryAcquire: async (key: string, owner?: string) => {
			calls.push([key, owner]);
			return async () => undefined;
		}
	};
	const gateway: BankGateway = { bank: 'fake', exportMovements: async () => statement };
	const useCase = new ExportMovements([gateway], [fakeParser], lock, new InMemorySlotPool(1));
	await useCase.execute(request('user01'), undefined, 'run-1');
	assert.deepEqual(calls, [['fake:user01', 'run-1']]);
});
