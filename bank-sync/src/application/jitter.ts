/**
 * Random jitter for retry delays: between half and the whole of `ms`, so
 * replicas that failed together do not retry together. `random` returns a
 * value in [0, 1) (injectable for tests).
 */
export function jitter(ms: number, random: () => number = Math.random): number {
	return Math.round(ms * (0.5 + 0.5 * random()));
}
