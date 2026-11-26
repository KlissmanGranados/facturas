import {
	accountId,
	isWritable,
	type AccountAccess,
	type GenerateResult,
	type RecurringInvoice,
	type RecurringRun
} from '#lib/domain';
import { AppError } from './errors';
import type { RecurringPort } from './ports';

function ensureWritable(account: AccountAccess): void {
	if (!isWritable(account)) throw new AppError({ kind: 'read_only' });
}

/** Recurring invoice templates of a client; every write is owner only. */
export class RecurringService {
	constructor(private readonly port: RecurringPort) {}

	forClient(account: AccountAccess, clientId: number): Promise<RecurringInvoice[]> {
		return this.port.listRecurring(accountId(account), clientId);
	}

	save(account: AccountAccess, recurring: RecurringInvoice): Promise<RecurringInvoice> {
		ensureWritable(account);
		return recurring.id === null
			? this.port.createRecurring(accountId(account), recurring)
			: this.port.updateRecurring(accountId(account), recurring);
	}

	async delete(account: AccountAccess, id: number): Promise<void> {
		ensureWritable(account);
		await this.port.deleteRecurring(accountId(account), id);
	}

	setActive(account: AccountAccess, id: number, active: boolean): Promise<RecurringInvoice> {
		ensureWritable(account);
		return this.port.setRecurringActive(accountId(account), id, active);
	}

	setAutoSend(account: AccountAccess, id: number, autoSend: boolean): Promise<RecurringInvoice> {
		ensureWritable(account);
		return this.port.setRecurringAutoSend(accountId(account), id, autoSend);
	}

	runs(account: AccountAccess, id: number): Promise<RecurringRun[]> {
		return this.port.listRecurringRuns(accountId(account), id);
	}

	/** Issues the invoice of the current period right away. */
	generateNow(account: AccountAccess, id: number): Promise<GenerateResult> {
		ensureWritable(account);
		return this.port.generateRecurring(accountId(account), id);
	}
}
