/**
 * The three clocks that must stay in this order, derived from one place:
 *
 *   export deadline < session lock TTL < claim marker TTL < reclaim idle
 *
 * - the session lock (bank user) expires before any redelivery can run;
 * - the claim marker (run/attempt) expires before the first redelivery, so the
 *   first redelivery of a job whose consumer died runs at once instead of
 *   being deferred for a whole extra cycle. `deferred` stays the safe answer
 *   for a marker that is still alive (a slow but live consumer).
 */
export function claimTimings(exportTimeoutSec: number): {
	sessionLockTtlSec: number;
	processingTtlSec: number;
	reclaimIdleMs: number;
} {
	const processingTtlSec = exportTimeoutSec + 120;
	return {
		sessionLockTtlSec: exportTimeoutSec + 60,
		processingTtlSec,
		reclaimIdleMs: (processingTtlSec + 5) * 1000
	};
}
