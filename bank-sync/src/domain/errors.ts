// Every failure the service reports has a stable code; adapters map codes to
// transport details (HTTP status, exit code) and never invent new ones.

export type SyncErrorCode =
	/** The request is malformed or incomplete. */
	| 'INVALID_INPUT'
	/** No adapter is registered for the requested bank. */
	| 'UNKNOWN_BANK'
	/** Another export for the same bank user is running; banks allow one session. */
	| 'SESSION_BUSY'
	/** Every browser slot is in use. */
	| 'CAPACITY_EXCEEDED'
	/** The bank refused the credentials or showed an error during login. */
	| 'LOGIN_REJECTED'
	/** The bank asked a security question with no stored answer. */
	| 'SECURITY_QUESTION_UNKNOWN'
	/** No single account matches the requested suffix. */
	| 'ACCOUNT_NOT_FOUND'
	/** The bank's site did not behave as mapped (changed layout, timeout). */
	| 'BANK_UNAVAILABLE'
	/** The bank rejected the query or the export did not produce a file. */
	| 'EXPORT_FAILED'
	/** The export passed its deadline or the caller went away; the browser was closed. */
	| 'TIMEOUT'
	/** The exported file has a line the bank's parser cannot read; `detail` names the line. */
	| 'PARSE_FAILED';

export class SyncError extends Error {
	readonly code: SyncErrorCode;
	/** Safe to show to the account owner; never contains secrets. */
	readonly detail?: string;

	constructor(code: SyncErrorCode, message: string, detail?: string) {
		super(message);
		this.name = 'SyncError';
		this.code = code;
		this.detail = detail;
	}
}
