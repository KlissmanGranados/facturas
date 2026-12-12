// See https://svelte.dev/docs/kit/types#app.d.ts
// for information about these interfaces
declare global {
	namespace App {
		// interface Error {}
		// interface Locals {}
		// interface PageData {}
		/** Shallow-routing state: how many history entries belong to open overlays (see lib/ui/overlay). */
		interface PageState {
			overlays?: number;
		}
		// interface Platform {}
	}
}

export {};
