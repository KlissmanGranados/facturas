import type { DocumentPort } from '#lib/application/ports';

const SAFE_EXTRA = new Set(['-', '.']);
const REVOKE_AFTER_MS = 60_000;

/** Keeps ASCII letters, digits, `-` and `.`; anything else becomes `_`. */
export function safeName(text: string): string {
	return [...text]
		.map((c) => (/^[A-Za-z0-9]$/.test(c) || SAFE_EXTRA.has(c) ? c : '_'))
		.join('')
		.replace(/^\.+/, '');
}

/** Suggested PDF file name, e.g. `factura-000001.pdf`. */
export function pdfFileName(prefix: string, invoiceNumber: string): string {
	return `${safeName(prefix)}-${safeName(invoiceNumber)}.pdf`;
}

/** Browser downloads and new tabs through temporary object URLs. */
export class BrowserFiles implements DocumentPort {
	saveFile(fileName: string, data: Blob): void {
		const url = URL.createObjectURL(data);
		const link = document.createElement('a');
		link.href = url;
		link.download = fileName;
		link.rel = 'noopener';
		document.body.append(link);
		link.click();
		link.remove();
		setTimeout(() => URL.revokeObjectURL(url), REVOKE_AFTER_MS);
	}

	openFile(fileName: string, data: Blob): void {
		const url = URL.createObjectURL(data);
		// `noopener` would make window.open always return null, hiding a blocked
		// popup; cut the opener by hand instead and download only when blocked.
		const opened = window.open(url, '_blank');
		if (opened) opened.opener = null;
		else this.saveFile(fileName, data);
		setTimeout(() => URL.revokeObjectURL(url), REVOKE_AFTER_MS);
	}
}
