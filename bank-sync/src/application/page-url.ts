/**
 * A page URL that is safe to put in error details and logs: no credentials,
 * query string or fragment (they can carry session tokens). Undefined when
 * the text is not a URL.
 */
export function safePageUrl(url: string | undefined): string | undefined {
	if (url === undefined) {
		return undefined;
	}
	try {
		const parsed = new URL(url);
		parsed.username = '';
		parsed.password = '';
		parsed.search = '';
		parsed.hash = '';
		return parsed.toString();
	} catch {
		return undefined;
	}
}
