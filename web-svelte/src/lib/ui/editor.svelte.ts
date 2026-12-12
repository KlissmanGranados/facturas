import { CURRENT_AMOUNTS_VERSION, newInvoiceItem, type Attachment, type Invoice, type InvoiceItem, type InvoiceStatus } from '#lib/domain';

const snapshotOf = (invoice: Invoice, items: InvoiceItem[]) => JSON.stringify([invoice, items]);

/** Editor status shown in its header and tab. */
export type EditorStatus = 'draft' | 'unsaved' | 'issued';

/** The invoice being created or edited, with the files to upload or remove on save. */
export class EditorState {
	invoice = $state<Invoice>() as Invoice;
	items = $state<InvoiceItem[]>([]);
	attachments = $state<Attachment[]>([]);
	pendingFiles = $state<File[]>([]);
	removedAttachments = $state<Attachment[]>([]);
	suggestedNumber = $state('');
	clientQuery = $state('');
	error = $state<string | null>(null);
	/** Validation messages of the required fields by name (`client`, `items`, `supplierReference`), set when a save was attempted. */
	errors = $state<Record<string, string>>({});
	/**
	 * State of the U.T. lookup behind the withholding preview: `pending` while it runs, `failed` when it could not be
	 * answered (the preview then leaves the subtrahend out and is not final), `idle` when nothing is wrong or needed.
	 * Not part of the draft: it never marks the editor as edited.
	 */
	taxUnit = $state<'idle' | 'pending' | 'failed'>('idle');
	private snapshot = $state('');
	/** The currency the editor opened with, to tell whether the user changed it. */
	readonly initialCurrencyCode: string;
	/** The issue date the editor opened with: a loaded document keeps its stored U.T. while it is unchanged. */
	readonly initialDate: string;
	/** The U.T. the server stored for each saved withholding line, by line id. */
	readonly storedTaxUnits: ReadonlyMap<number, number | null>;

	constructor(invoice: Invoice, attachments: Attachment[] = [], suggestedNumber?: string) {
		const items = invoice.id === null || invoice.items.length === 0 ? [newInvoiceItem()] : structuredClone($state.snapshot(invoice.items));
		// The editor always previews with the current rounding version, whatever version the invoice was saved with, because
		// saving stores the current one: the user sees the figures the save will produce. Read-only views use the invoice's own.
		this.invoice = { ...structuredClone($state.snapshot(invoice)), amountsVersion: CURRENT_AMOUNTS_VERSION };
		this.items = items;
		this.attachments = attachments;
		this.suggestedNumber = suggestedNumber ?? invoice.invoiceNumber;
		this.initialCurrencyCode = this.invoice.currencyCode;
		this.initialDate = this.invoice.date;
		this.storedTaxUnits = new Map(this.invoice.withholdings.filter((item) => item.id != null).map((item) => [item.id as number, item.taxUnitValue ?? null]));
		this.snapshot = snapshotOf(this.invoice, this.items);
	}

	get isEditing(): boolean {
		return this.invoice.id !== null;
	}

	/** The invoice and its items as they are now, serialised once per change and not once per read. */
	private readonly current = $derived(snapshotOf($state.snapshot(this.invoice), $state.snapshot(this.items)));
	private readonly dirty = $derived(this.current !== this.snapshot || this.pendingFiles.length > 0 || this.removedAttachments.length > 0);

	get isDirty(): boolean {
		return this.dirty;
	}

	get status(): EditorStatus {
		if (!this.isEditing) return 'draft';
		return this.isDirty ? 'unsaved' : 'issued';
	}

	/** Keeps an open invoice in step with a status changed elsewhere, without marking it edited. */
	syncStatus(invoiceId: number, status: InvoiceStatus): void {
		if (this.invoice.id !== invoiceId) return;
		const wasDirty = this.isDirty;
		this.invoice.status = status;
		if (!wasDirty) this.snapshot = this.current;
		else {
			const [savedInvoice, savedItems] = JSON.parse(this.snapshot) as [Invoice, InvoiceItem[]];
			this.snapshot = snapshotOf({ ...savedInvoice, status }, savedItems);
		}
	}
}
