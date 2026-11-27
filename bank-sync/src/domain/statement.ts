/**
 * A statement file as the bank produced it. `format` names the parser that
 * reads it (it matches the backend's StatementFormat codes).
 */
export interface StatementFile {
	format: string;
	fileName: string;
	text: string;
}

/** One movement row, as the backend's ParsedRow would hold it. */
export interface Movement {
	/** ISO date (YYYY-MM-DD). */
	bookedOn: string;
	reference: string;
	description: string;
	amountCents: number;
	balanceCents: number | null;
	rawLine: string;
}

export interface Period {
	from: string;
	to: string;
}

/** What a successful export hands to the caller (contract C3, success). */
export interface ExportSuccess {
	format: string;
	fileName: string;
	period: Period;
	movements: Movement[];
	rawText: string;
}
