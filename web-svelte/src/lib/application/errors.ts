import type { Params } from '#lib/i18n/catalog';

export type AppErrorKind =
	| { kind: 'server'; status: number; code: string; message: string; params?: Record<string, unknown> }
	| { kind: 'unauthorized'; message: string; code?: string }
	| { kind: 'transport'; detail: string }
	| { kind: 'read_only' }
	| { kind: 'no_session' }
	/** An export was requested with no invoice selected; nothing is sent. */
	| { kind: 'nothing_selected' }
	| { kind: 'unexpected_response'; status: number }
	/** The user dismissed the browser's passkey prompt (or it timed out): the UI stays silent. */
	| { kind: 'cancelled' }
	/** The browser could not complete a passkey operation; `reason` is the DOMException name when known. */
	| { kind: 'passkey_failed'; reason: string };

/** Server error codes of a note's amounts-in and email rules, and the message shown for each. */
export const AMOUNTS_IN_CODE_KEYS: Readonly<Record<string, string>> = {
	'invoice.base_currency_same': 'editor.err_base_same',
	'invoice.base_price_required': 'editor.err_base_price',
	'invoice.email_nothing_to_send': 'invoice_email.nothing_to_send'
};

export class AppError extends Error {
	constructor(readonly detail: AppErrorKind) {
		super(detail.kind);
		this.name = 'AppError';
	}

	get isUnauthorized(): boolean {
		return this.detail.kind === 'unauthorized';
	}

	/** True when the user cancelled a browser prompt. */
	get isCancelled(): boolean {
		return this.detail.kind === 'cancelled';
	}

	/** True when the server answered with this error code. */
	hasCode(code: string): boolean {
		return (this.detail.kind === 'server' || this.detail.kind === 'unauthorized') && this.detail.code === code;
	}

	/** The server's `params.field` of a 422, when it names one. */
	field(): string | null {
		const field = this.detail.kind === 'server' ? this.detail.params?.field : undefined;
		return typeof field === 'string' && field !== '' ? field : null;
	}

	/** The server's error parameters (empty when there are none). */
	params(): Record<string, unknown> {
		return this.detail.kind === 'server' ? (this.detail.params ?? {}) : {};
	}

	serverMessage(): string | null {
		const detail = this.detail;
		return detail.kind === 'server' || detail.kind === 'unauthorized' ? detail.message : null;
	}

	/** i18n key (and its parameters) describing this error. */
	messageKey(): [string, Params?] {
		const detail = this.detail;
		switch (detail.kind) {
			case 'server':
				return [AMOUNTS_IN_CODE_KEYS[detail.code] ?? 'err.server'];
			case 'unauthorized':
				return ['err.session_expired'];
			case 'transport':
				return ['err.connection', { detail: detail.detail }];
			case 'read_only':
				return ['err.read_only'];
			case 'no_session':
				return ['err.no_session'];
			case 'nothing_selected':
				return ['invoices.export_none_selected'];
			case 'unexpected_response':
				return ['err.unexpected_response', { status: detail.status }];
			case 'cancelled':
				return ['err.passkey_cancelled'];
			case 'passkey_failed':
				return [detail.reason === 'InvalidStateError' ? 'err.passkey_exists' : 'err.passkey_failed'];
		}
	}
}

/** Wraps anything thrown into an AppError (unknown failures become transport errors). */
export function toAppError(error: unknown): AppError {
	if (error instanceof AppError) return error;
	const detail = error instanceof Error ? error.message : String(error);
	return new AppError({ kind: 'transport', detail });
}
