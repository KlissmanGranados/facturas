/**
 * Tells when what the Banks page shows really changed. The movements and the sync history search for themselves when
 * their page opens and when the account changes; a reload of the accounts bumps their key only when the accounts or the
 * sync state differ from the last time, so the same data never starts another search or resets the user's selection.
 */
export class RefreshGate {
	private scope: string | null = null;
	private signature: string | null = null;

	/** True when `signature` differs from the previous one of the same `scope` (the account); a new scope only sets the baseline. */
	changed(scope: string, signature: string): boolean {
		if (scope !== this.scope) {
			this.scope = scope;
			this.signature = signature;
			return false;
		}
		if (signature === this.signature) return false;
		this.signature = signature;
		return true;
	}
}
