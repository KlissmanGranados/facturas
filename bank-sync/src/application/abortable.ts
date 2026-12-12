/**
 * Runs a slow start-up step (browser launch, profile preparation) under an
 * abort signal. When the signal aborts first the caller gets the abort reason
 * at once; whatever the step produces afterwards is handed to `dispose`
 * (e.g. closing a browser context) so nothing is leaked.
 */
export async function launchWithin<T>(
	launch: () => Promise<T>,
	signal: AbortSignal,
	dispose: (late: T) => Promise<unknown>
): Promise<T> {
	signal.throwIfAborted();
	const launching = launch();
	let onAbort!: () => void;
	const aborted = new Promise<never>((_resolve, reject) => {
		onAbort = () => reject(signal.reason);
		signal.addEventListener('abort', onAbort, { once: true });
	});
	try {
		return await Promise.race([launching, aborted]);
	} catch (error) {
		if (signal.aborted) {
			launching.then(
				(late) => dispose(late).catch(() => undefined),
				() => undefined
			);
		}
		throw error;
	} finally {
		signal.removeEventListener('abort', onAbort);
	}
}
