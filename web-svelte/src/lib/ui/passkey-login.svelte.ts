import type { PasskeyAuthenticator, PasskeyChallenge, PasskeyMediation } from '#lib/application/ports';
import type { PasskeyHintStore } from '#lib/infrastructure/browser/passkey-hint';

/** The server keeps a challenge for 5 minutes; a prefetched one older than this is replaced rather than risked. */
export const CHALLENGE_MAX_AGE_MS = 4 * 60 * 1000;

/** `idle`: nothing in flight; `starting`: a tap is waiting for its challenge; `prompting`: the browser prompt is open. */
export type PasskeyStatus = 'idle' | 'starting' | 'prompting';
export type PasskeyOutcome = 'signed_in' | 'cancelled' | 'failed';
export type PasskeyStep = 'password' | 'passkey' | 'code' | 'recovery';

export interface PasskeyRequest {
	/** `conditional` runs in the background (autofill); no mediation is the modal prompt opened by a tap. */
	mediation?: PasskeyMediation;
	signal: AbortSignal;
	challenge: PasskeyChallenge;
}

export interface PasskeyLoginDeps {
	authenticator: Pick<PasskeyAuthenticator, 'isSupported' | 'conditionalAvailable'>;
	hint: Pick<PasskeyHintStore, 'get' | 'refused' | 'clearRefusal'>;
	/** Asks the server for a challenge. */
	fetchChallenge(): Promise<PasskeyChallenge>;
	/** Asks the browser and finishes the sign-in. Must call the browser before awaiting anything: it runs inside a tap. */
	attempt(request: PasskeyRequest): Promise<PasskeyOutcome>;
	/** A tapped attempt could not even get its challenge. */
	fail(error: unknown): void;
	hasSession(): boolean;
	now?: () => number;
}

/**
 * When the login view may talk to the authenticator, as one policy: the modal prompt only from a tap, the conditional
 * request (autofill) at most once per mount of the view, one ceremony in flight and a challenge prefetched so the tap
 * can call the browser straight away. The view only reports what it mounted on, forwards taps and unmounts.
 */
export class PasskeyLogin {
	status = $state<PasskeyStatus>('idle');
	/** Neutral hint after a prompt the browser dismissed (not an error); the view words it. */
	notice = $state<'dismissed' | null>(null);
	/** Whether the password step offers «sign in with a passkey» (a hint exists and WebAuthn is supported). */
	offered = $state(false);

	private mounted = false;
	private armed = false;
	private step: PasskeyStep = 'password';
	private conditional: AbortController | null = null;
	private modal: AbortController | null = null;
	private cached: { challenge: PasskeyChallenge; at: number } | null = null;
	private pending: Promise<void> | null = null;
	private pendingGeneration = -1;
	private generation = 0;
	/** Set by a tap in this mount: the step the user is on then keeps a challenge ready for the next tap. */
	private tapped = false;

	constructor(private readonly deps: PasskeyLoginDeps) {}

	/** The view shows `step`: the first call after a mount is the mount itself. Never opens a prompt by itself. */
	enter(step: PasskeyStep): void {
		const mount = !this.mounted;
		this.mounted = true;
		if (mount || step !== this.step) {
			if (!mount) this.leaveStep();
			this.generation += 1;
		}
		this.step = step;
		this.refreshOffer();
		this.prefetch();
		if (mount && step === 'password') this.arm();
	}

	/** The view is going away: whatever is pending is aborted and the next mount starts fresh. */
	unmount(): void {
		this.leaveStep();
		this.mounted = false;
		this.armed = false;
		this.tapped = false;
		this.cached = null;
		this.generation += 1;
	}

	/** A password submit takes over: the background conditional request has nothing left to do. */
	abortConditional(): void {
		this.conditional?.abort();
		this.conditional = null;
	}

	/** A tap on the passkey button: the only way to open the modal prompt. Ignored while a ceremony is in flight. */
	tap(): void {
		if (this.status !== 'idle' || this.deps.hasSession()) return;
		this.abortConditional();
		this.notice = null;
		this.deps.hint.clearRefusal();
		this.tapped = true;
		const own = new AbortController();
		this.modal = own;
		const challenge = this.takeFresh();
		if (challenge) {
			this.status = 'prompting';
			void this.run(own, challenge);
		} else {
			this.status = 'starting';
			void this.fetchThenRun(own);
		}
	}

	private refreshOffer(): void {
		this.offered = this.step === 'password' && this.deps.authenticator.isSupported() && this.deps.hint.get() !== null;
	}

	private leaveStep(): void {
		this.abortConditional();
		this.modal?.abort();
		this.modal = null;
		this.status = 'idle';
		this.notice = null;
	}

	private async fetchThenRun(own: AbortController): Promise<void> {
		if (this.pending && this.pendingGeneration === this.generation) await this.pending;
		let challenge = this.takeFresh();
		if (!challenge) {
			try {
				challenge = await this.deps.fetchChallenge();
			} catch (error) {
				if (this.modal === own) this.finish(own);
				if (!own.signal.aborted) this.deps.fail(error);
				this.refreshOffer();
				return;
			}
		}
		if (own.signal.aborted || this.modal !== own) return;
		this.status = 'prompting';
		await this.run(own, challenge);
	}

	private async run(own: AbortController, challenge: PasskeyChallenge): Promise<void> {
		let outcome: PasskeyOutcome;
		try {
			outcome = await this.deps.attempt({ signal: own.signal, challenge });
		} catch {
			outcome = 'failed';
		}
		if (this.modal !== own) return;
		this.finish(own);
		this.refreshOffer();
		// A dismissal the app did not cause (it only aborts on a step change or unmount) deserves a word.
		if (outcome === 'cancelled' && !own.signal.aborted) this.notice = 'dismissed';
		if (outcome !== 'signed_in') this.prefetch();
	}

	private finish(own: AbortController): void {
		if (this.modal === own) this.modal = null;
		this.status = 'idle';
	}

	private takeFresh(): PasskeyChallenge | null {
		const cached = this.cached;
		this.cached = null;
		const now = (this.deps.now ?? Date.now)();
		return cached && now - cached.at < CHALLENGE_MAX_AGE_MS ? cached.challenge : null;
	}

	/** The challenge of the step the user can tap on: the passkey step, or the password step after a refusal. */
	private prefetch(): void {
		const wanted = this.step === 'passkey' || (this.step === 'password' && this.offered && (this.deps.hint.refused() || this.tapped));
		if (!wanted || (this.pending && this.pendingGeneration === this.generation) || this.deps.hasSession() || !this.deps.authenticator.isSupported()) return;
		const now = (this.deps.now ?? Date.now)();
		if (this.cached && now - this.cached.at < CHALLENGE_MAX_AGE_MS) return;
		const generation = this.generation;
		this.cached = null;
		const request = this.deps.fetchChallenge().then(
			(challenge) => {
				// Dropped when the view moved on meanwhile: the answer belongs to a step nobody is on.
				if (this.generation === generation) this.cached = { challenge, at: (this.deps.now ?? Date.now)() };
			},
			() => {
				// A background request: the tap fetches its own and shows its failure.
			}
		);
		const tracked: Promise<void> = request.finally(() => {
			if (this.pending === tracked) this.pending = null;
		});
		this.pending = tracked;
		this.pendingGeneration = generation;
	}

	/** Conditional mediation (the username field's autofill): armed once per mount, and only before the user refused. */
	private arm(): void {
		if (this.armed || this.deps.hint.refused()) return;
		this.armed = true;
		const own = new AbortController();
		this.conditional = own;
		void this.deps.authenticator.conditionalAvailable().then(async (available) => {
			if (!available || own.signal.aborted || this.deps.hasSession()) return;
			try {
				const challenge = await this.deps.fetchChallenge();
				if (own.signal.aborted) return;
				await this.deps.attempt({ mediation: 'conditional', signal: own.signal, challenge });
			} catch {
				// Background: a failure never reaches the form.
			}
		});
	}
}
