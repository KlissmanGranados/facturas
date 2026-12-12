import { describe, expect, it, vi } from 'vitest';
import { text } from '#lib/i18n/catalog';
import type { AccountAccess, BankSyncCycle, BankSyncReason } from '#lib/domain';
import { AppError } from './errors';
import type { BankSyncPort } from './ports';
import { activeCycleChanged, bankSyncErrorMessage, bankSyncFieldLabel, bankSyncReasonText, BankSyncService } from './bank-sync';

const es = (key: string, params?: Record<string, string | number>) => text('es', key, params);
const en = (key: string, params?: Record<string, string | number>) => text('en', key, params);

const reason = (code: string, params: BankSyncReason['params'] = {}, message = 'server text'): BankSyncReason => ({ code, params, message });
const owner: AccountAccess = { owner: { id: 1, username: 'ana', displayName: 'Ana' }, permission: 'owner' };
const reader: AccountAccess = { owner: { id: 2, username: 'beto', displayName: 'Beto' }, permission: 'read' };

describe('bank sync reason text', () => {
	it('localizes a failure by code and interpolates its detail', () => {
		expect(bankSyncReasonText(reason('bank_sync.run.security_question_unknown', { detail: 'Nombre de su mascota' }), es)).toBe(
			'El banco hizo una pregunta de seguridad que no tiene respuesta configurada: "Nombre de su mascota". Agrega esa pregunta con su respuesta en la configuración.'
		);
		expect(bankSyncReasonText(reason('bank_sync.run.timeout', { detail: 'sin respuesta' }), en)).toBe('The bank took too long to respond (sin respuesta).');
	});

	it('drops the empty parentheses when the failure has no detail', () => {
		expect(bankSyncReasonText(reason('bank_sync.run.bank_unavailable'), es)).toBe('El sitio del banco no está disponible en este momento.');
	});

	it('describes the retry notes with attempt, attempts and the retry time', () => {
		const note = reason('bank_sync.retry_scheduled', { attempt: 2, attempts: 3, retry_at: '14:15' });
		expect(bankSyncReasonText(note, es)).toBe('Intento 2 de 3: se reintentará automáticamente a las 14:15');
		expect(bankSyncReasonText(reason('bank_sync.retries_exhausted', { attempt: 3, attempts: 3 }), en)).toBe('Attempt 3 of 3: no retries left');
	});

	it('falls back to the server message for a code this client does not know', () => {
		expect(bankSyncReasonText(reason('bank_sync.run.brand_new', {}, 'Texto del servidor'), es)).toBe('Texto del servidor');
		expect(bankSyncReasonText(reason('bank_sync.run.brand_new', {}, ''), es)).toBe('bank_sync.run.brand_new');
	});
});

describe('bank sync error text', () => {
	const server = (code: string, params: Record<string, unknown> = {}) => new AppError({ kind: 'server', status: 422, code, message: 'texto del servidor', params });

	it('uses the client text of known codes and names the field', () => {
		expect(bankSyncErrorMessage(server('bank_sync.field_required', { field: 'username' }), es)).toBe('El campo "Usuario" es obligatorio para la sincronización automática');
		expect(bankSyncErrorMessage(server('bank_sync.already_running'), en)).toBe('A bank sync cycle is already queued or running');
	});

	it('falls back to the server message, then to the generic text', () => {
		expect(bankSyncErrorMessage(server('other.code'), es)).toBe('texto del servidor');
		expect(bankSyncErrorMessage(new AppError({ kind: 'read_only' }), es)).toBe(es('err.read_only'));
	});

	it('labels the answer rows by their position', () => {
		expect(bankSyncFieldLabel('securityAnswers[1].answer', es)).toBe('Respuesta de seguridad 2');
		expect(bankSyncFieldLabel('securityAnswers[0].question', en)).toBe('Security question 1');
		expect(bankSyncFieldLabel('accountSuffix', es)).toBe('Últimos dígitos de la cuenta');
		expect(bankSyncFieldLabel('somethingElse', es)).toBe('somethingElse');
	});
});

describe('BankSyncService', () => {
	it('rejects writes of read-only grantees without calling the server', async () => {
		const port = { putBankSyncConfig: vi.fn(), enableBankSync: vi.fn(), disableBankSync: vi.fn(), getBankSyncConfig: vi.fn().mockResolvedValue(null) };
		const service = new BankSyncService(port as unknown as BankSyncPort);
		const payload = { username: 'u', securityAnswers: [], accountSuffix: '4508', enabled: true };
		expect(() => service.save(reader, 5, payload)).toThrow(AppError);
		await expect(service.enable(reader, 5)).rejects.toSatisfy((e: AppError) => e.detail.kind === 'read_only');
		await expect(service.disable(reader, 5)).rejects.toSatisfy((e: AppError) => e.detail.kind === 'read_only');
		expect(port.putBankSyncConfig).not.toHaveBeenCalled();
		await service.config(reader, 5);
		expect(port.getBankSyncConfig).toHaveBeenCalledWith(2, 5);
	});

	it('sends the writes of the owner to the billing account', async () => {
		const port = { putBankSyncConfig: vi.fn().mockResolvedValue({}), enableBankSync: vi.fn().mockResolvedValue({}) };
		const service = new BankSyncService(port as unknown as BankSyncPort);
		const payload = { username: 'u', securityAnswers: [], accountSuffix: '4508', enabled: true };
		await service.save(owner, 5, payload);
		await service.enable(owner, 5);
		expect(port.putBankSyncConfig).toHaveBeenCalledWith(1, 5, payload);
		expect(port.enableBankSync).toHaveBeenCalledWith(1, 5);
	});
});

describe('Binance sync texts', () => {
	const server = (code: string, params: Record<string, unknown> = {}) => new AppError({ kind: 'server', status: 422, code, message: 'texto del servidor', params });

	it('maps the Binance error codes to client texts, the permissions included', () => {
		const notReadOnly = bankSyncErrorMessage(server('bank_sync.binance_key_not_read_only', { detail: 'enableWithdrawals' }), en);
		expect(notReadOnly).toContain('enableWithdrawals');
		expect(notReadOnly).not.toBe('texto del servidor');
		expect(bankSyncErrorMessage(server('bank_sync.binance_key_invalid'), es)).not.toBe('texto del servidor');
		expect(bankSyncErrorMessage(server('bank_sync.binance_unavailable'), es)).not.toBe('texto del servidor');
		expect(bankSyncErrorMessage(server('bank_sync.field_invalid', { field: 'currency' }), en)).toContain('Currency');
	});

	it('shows the BINANCE_KEY_REJECTED run failure with its detail', () => {
		expect(bankSyncReasonText(reason('bank_sync.run.binance_key_rejected', { detail: 'enableWithdrawals' }), en)).toContain('enableWithdrawals');
		expect(bankSyncFieldLabel('apiKey', en)).toBe('API key');
		expect(bankSyncFieldLabel('apiSecret', es)).toBe('API secret');
	});
});

describe('activeCycleChanged', () => {
	const cycle = (patch: Partial<BankSyncCycle> = {}): BankSyncCycle => ({
		id: 'c1',
		trigger: 'manual',
		triggeredBy: 1,
		status: 'running',
		createdAt: '',
		startedAt: null,
		finishedAt: null,
		runsTotal: 3,
		runsSucceeded: 1,
		runsFailed: 0,
		...patch
	});

	it('is false while nothing the history shows has changed', () => {
		expect(activeCycleChanged(null, null)).toBe(false);
		expect(activeCycleChanged(cycle(), cycle())).toBe(false);
	});

	it('is true when a cycle starts, ends, changes status or finishes another run', () => {
		expect(activeCycleChanged(null, cycle())).toBe(true);
		expect(activeCycleChanged(cycle(), null)).toBe(true);
		expect(activeCycleChanged(cycle(), cycle({ status: 'queued' }))).toBe(true);
		expect(activeCycleChanged(cycle(), cycle({ runsSucceeded: 2 }))).toBe(true);
		expect(activeCycleChanged(cycle(), cycle({ runsFailed: 1 }))).toBe(true);
		expect(activeCycleChanged(cycle(), cycle({ id: 'c2' }))).toBe(true);
	});
});
