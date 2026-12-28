import { goto } from '$app/navigation';
import {
	accountId,
	amount,
	defaultSettings,
	emptyFilter,
	isoDate,
	initialContext,
	isPureAdmin,
	isWritable,
	passwordChangeProblem,
	type AppContext,
	type GrantLevel,
	type PasswordChange,
	type SetupDraft,
	type BankAccount,
	type BankMovement,
	type MovementFilter,
	money,
	exchangeRateProblem,
	newClient,
	newRecurring,
	newTax,
	newWithholding,
	newUser,
	parseLocale,
	toInvoiceTax,
	DEFAULT_INVOICE_DIRECTION,
	DEFAULT_INVOICE_SORT,
	INVOICE_PAGE_SIZE,
	DEFAULT_LOCALE,
	EMAIL_ATTACHMENTS_LIMIT_BYTES,
	emailSendSummary,
	isEmailUnconfirmed,
	hasSomethingToSend,
	type MailSenderList,
	type MailTemplate,
	senderChoice,
	templateChoice,
	fileSize,
	ReloadOutage,
	type AccountAccess,
	type AppSettings,
	type Attachment,
	type Client,
	type DisplayTotals,
	type Export,
	type Grant,
	type Invoice,
	type InvoiceEmail,
	type InvoicePageRequest,
	type InvoiceSort,
	type InvoiceSummary,
	type RecurringInvoice,
	type RecurringRun,
	type RecurringRunStatus,
	type InvoiceDirection,
	type InvoiceStatus,
	type Locale,
	type NewUser,
	type Tax,
	type Withholding,
	type ThemeMode,
	type User
} from '#lib/domain';
import { AMOUNTS_IN_CODE_KEYS, AppError, toAppError } from '#lib/application/errors';
import { PasskeyService, shouldOfferPasskey } from '#lib/application/passkeys';
import type { PasskeyAuthenticator, PasskeyChallenge, PasskeyMediation } from '#lib/application/ports';
import { PasskeyHintStore } from '#lib/infrastructure/browser/passkey-hint';
import { PasskeyLogin, type PasskeyOutcome } from './passkey-login.svelte';
import { BrowserPasskeys } from '#lib/infrastructure/browser/webauthn';
import {
	AccountService,
	ClientService,
	BackupService,
	ExportService,
	ExchangeRateService,
	InvoiceService,
	SettingsService,
	TaxService,
	WithholdingService,
	UserService,
	SetupService,
	SystemMailService
} from '#lib/application/services';
import { BankService } from '#lib/application/banks';
import { PocketService } from '#lib/application/pockets';
import { BankSyncAdminService, BankSyncService } from '#lib/application/bank-sync';
import { cacheLists, type ListCache } from '#lib/application/cache';
import { RecurringService } from '#lib/application/recurring';
import { TaxUnitService } from '#lib/application/tax-unit';
import { AuthService, Session, sameAccess, sameAccountId, type Granted } from '#lib/application/session';
import { LOGIN_START, afterError, afterPasskeyError, backToCode, challenged, emailSent, entryState, lostFactor, usePassword, type LoginState } from '#lib/application/login-flow';
import { ExpiryWatcher } from '#lib/application/expiry';
import { SessionSync, SessionUserMismatch, TokenStore, tokenOwner, type SessionMessage } from '#lib/application/session-sync';
import type { DocumentPort } from '#lib/application/ports';
import { BrowserFiles, pdfFileName } from '#lib/infrastructure/browser/files';
import { HttpApi } from '#lib/infrastructure/http/api';
import { locale as activeLocale, setLocale, t } from '#lib/i18n/index.svelte';
import { EditorState } from './editor.svelte';
import { invoiceStatusLabel } from './labels';
import { editorPath, listPath, paths } from './paths';
import { homeFor } from './route-guard';
import { Selection } from './selection.svelte';
import type { SortState } from './components/data-list';
import { invoiceSortOf } from './invoice-sort';
import { draftInvoice } from './views/invoice/rules';
import { sameSettings } from './views/parts/forms';
import { applyTemplateEditor, templateEditor } from './views/parts/recurring';
import { emailRecipientLines } from './views/parts/recipients';

export const PAGE_SIZE = INVOICE_PAGE_SIZE;

/** A collection of the account's data that can be fetched again on its own. */
type DataPart = 'clients' | 'taxes' | 'withholdings' | 'summary' | 'numberFiscal' | 'numberNonFiscal' | 'numberPayment';
const ALL_PARTS: readonly DataPart[] = ['clients', 'summary', 'taxes', 'withholdings', 'numberFiscal', 'numberNonFiscal', 'numberPayment'];

/** The next-number preview an invoice's sequence feeds: payment notes have their own, issued notes one per fiscal kind. */
function sequencePart(invoice: Pick<Invoice, 'direction' | 'fiscal'>): DataPart {
	if (invoice.direction === 'received') return 'numberPayment';
	return invoice.fiscal ? 'numberFiscal' : 'numberNonFiscal';
}
const MAX_TOASTS = 4;
const TOAST_OK_MS = 4_000;
const TOAST_ERROR_MS = 7_000;
const LOCALE_KEY = 'facturador.locale';
const CONTEXT_KEY = 'facturas.context';
const THEME_KEY = 'facturas.theme';

const PASSWORD_CHANGE_REQUIRED = 'auth.password_change_required';

export interface Toast {
	id: number;
	text: string;
	error: boolean;
	link?: { href: string; label: string };
}

export interface ConfirmRequest {
	title: string;
	message: string;
	confirmLabel: string;
	/** Label of the dismiss button; «Cancelar» when omitted. */
	cancelLabel?: string;
	/** Text that must match exactly before the confirmation can be accepted. */
	textEntry?: ConfirmTextEntry;
	/** An optional choice shown in the dialog; its value reaches `onConfirm`. */
	select?: ConfirmSelect;
	/** A second choice shown below the first; its value reaches `onConfirm` as `extra`. */
	extraSelect?: ConfirmSelect;
	/** Runs when the user confirms; the dialog is already closed. */
	onConfirm: (choice?: number, extra?: number) => void | Promise<void>;
}

export interface ConfirmTextEntry {
	label: string;
	expectedValue: string;
	value: string;
	testId?: string;
}

export interface ConfirmSelect {
	label: string;
	options: { value: number; label: string }[];
	value: number;
	/** Test id of the `<select>`; defaults to `confirm-select`. */
	testId?: string;
	/** Optional line shown under the select for the selected value (e.g. the rendered subject). */
	hints?: Record<number, string>;
}

/** How a save ended: `skipped` did nothing, `failed` kept the draft with its error, `kept` saved but left uploads pending, `ended` lost the session. */
export type EditorSaveResult = 'saved' | 'kept' | 'failed' | 'skipped' | 'ended';

export interface ClientFormState {
	client: Client;
	error: string | null;
	/** Opened from the editor's quick-add: the new client is picked on save. */
	fromEditor: boolean;
	/** The editor generation the quick-add was opened from: the new client is picked only while that editor is still the open one. */
	editorEpoch: number;
	/** The client as it opened, serialized: the dialog is unmounted while a confirmation shows, so the baseline lives here. */
	opened: string;
}

export interface WithholdingFormState {
	withholding: Withholding;
	error: string | null;
}

export interface TaxFormState {
	tax: Tax;
	error: string | null;
}

/** The recurring templates of one client, shown in a dialog; the form and the invoice detail open over it. */
export interface RecurringPanelState {
	client: Client;
	templates: RecurringInvoice[];
	loading: boolean;
	/** Template whose run history is open. */
	historyFor: number | null;
	runs: RecurringRun[];
	runsLoading: boolean;
	/** Outcome of the last "Generate now". */
	generated: { templateId: number; invoiceId: number | null; number: string; status: RecurringRunStatus; error: string | null } | null;
}

export interface RecurringFormState {
	recurring: RecurringInvoice;
	/** Edits the template content with the invoice editor parts. */
	editor: EditorState;
	error: string | null;
}

export interface DetailState {
	invoice: Invoice;
	attachments: Attachment[];
}

export type EditorPane = 'edit' | 'preview';

/** Where a fetched collection stands: untouched, in flight, fetched or failed. */
export type LoadStatus = 'idle' | 'loading' | 'ready' | 'error';

function storedTheme(): ThemeMode | null {
	const value = storage()?.getItem(THEME_KEY);
	return value === 'dark' || value === 'light' ? value : null;
}

function storage(): Storage | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

function legacyStorage(): Storage | null {
	try {
		return typeof sessionStorage === 'undefined' ? null : sessionStorage;
	} catch {
		return null;
	}
}

/** The text shown for an error: the server message when there is one. */
export function errorText(error: unknown): string {
	const appError = toAppError(error);
	const known = appError.detail.kind === 'server' ? AMOUNTS_IN_CODE_KEYS[appError.detail.code] : undefined;
	if (known) return t(known);
	const message = appError.serverMessage();
	if (message && message.trim()) return message;
	const [key, params] = appError.messageKey();
	return t(key, params);
}

/** Lists reused for a short time; the account id is their first argument. */
const CACHED_LIST_READS = ['listBankAccounts', 'getBankSyncOffer', 'listMailSenders', 'listMailTemplates'] as const satisfies readonly (keyof HttpApi)[];

/**
 * Every call of the app that changes what a cached list holds, with the lists it drops. The account id is part of every
 * key, and an account switch or a sign-out drops everything.
 */
const CACHED_LIST_WRITES = {
	// What the server offers for a bank account follows its bank code and account mask (the backend derives the default
	// suffix from the mask), so only a bank account change drops it. A sync configuration is not part of any cached list.
	createBankAccount: ['listBankAccounts', 'getBankSyncOffer'],
	updateBankAccount: ['listBankAccounts', 'getBankSyncOffer'],
	deleteBankAccount: ['listBankAccounts', 'getBankSyncOffer'],
	// An import changes the movement count the account list shows.
	importStatement: ['listBankAccounts'],
	// The Microsoft pairing changes the sender it is paired to.
	createMailSender: ['listMailSenders'],
	updateMailSender: ['listMailSenders'],
	deleteMailSender: ['listMailSenders'],
	setDefaultMailSender: ['listMailSenders'],
	sendMailSenderTest: ['listMailSenders'],
	connectMicrosoftSender: ['listMailSenders'],
	pollMicrosoftSender: ['listMailSenders'],
	disconnectMicrosoftSender: ['listMailSenders'],
	createMailTemplate: ['listMailTemplates'],
	updateMailTemplate: ['listMailTemplates'],
	deleteMailTemplate: ['listMailTemplates'],
	setDefaultMailTemplate: ['listMailTemplates']
} as const satisfies Partial<Record<keyof HttpApi, readonly (keyof HttpApi)[]>>;

/**
 * Application state and use cases of the signed-in user, the web port of the
 * desktop `FacturadorApp`: session and active account, the account data
 * (clients, invoices, taxes), the editor draft, dialogs and toasts.
 */
/** Keys of the actions that run at most once at a time, one per action and target. */
export const pendingKey = {
	invoicePdf: (invoiceId: number) => `invoice-pdf:${invoiceId}`,
	invoiceStatus: (invoiceId: number) => `invoice-status:${invoiceId}`,
	invoiceEmail: (invoiceId: number) => `invoice-email:${invoiceId}`,
	attachmentOpen: (attachmentId: number) => `attachment-open:${attachmentId}`,
	exportDownload: (exportId: number) => `export-download:${exportId}`,
	attachmentSend: (attachmentId: number) => `attachment-send:${attachmentId}`,
	recurringActive: (templateId: number) => `recurring-active:${templateId}`,
	recurringAutoSend: (templateId: number) => `recurring-auto-send:${templateId}`,
	exportInvoices: () => 'export-invoices',
	exportCsv: (direction: InvoiceDirection) => `export-csv:${direction}`,
	exportMovements: () => 'export-movements',
	signOut: () => 'sign-out',
	/** For an action a view starts itself (a service call from a button): the action's name and its target. */
	action: (name: string, target: number | string = '') => `${name}:${target}`
} as const;

export class AppStore {
	readonly api: HttpApi;
	/** Short-lived copies of the lists several screens open with (bank accounts, mail senders and templates, sync offers). */
	private readonly lists: ListCache<HttpApi>;
	readonly passkeys: PasskeyService;
	readonly passkeyHint: PasskeyHintStore;
	readonly documents: DocumentPort;
	readonly auth: AuthService;
	private readonly tokens: TokenStore;
	private readonly sync: SessionSync;
	private readonly expiry: ExpiryWatcher;
	readonly clientService: ClientService;
	readonly invoiceService: InvoiceService;
	readonly exchangeRateService: ExchangeRateService;
	readonly exportService: ExportService;
	readonly backupService: BackupService;
	readonly bankService: BankService;
	readonly pocketService: PocketService;
	readonly bankSyncAdminService: BankSyncAdminService;
	readonly bankSyncService: BankSyncService;
	readonly recurringService: RecurringService;
	readonly taxUnitService: TaxUnitService;
	readonly settingsService: SettingsService;
	readonly taxService: TaxService;
	readonly withholdingService: WithholdingService;
	readonly accountService: AccountService;
	readonly userService: UserService;
	readonly setupService: SetupService;
	readonly systemMailService: SystemMailService;

	private session: Session | null = null;
	/** Counts account switches: a switch whose settings arrive after a newer one started is dropped. */
	private switchSeq = 0;

	/** True once a stored session was restored or discarded. */
	ready = $state(false);
	/** True while a stored session is being resumed: the app frame shows with placeholders instead of a blank splash. */
	restoring = $state(false);
	/** Why the stored session could not be resumed although the server was not asked to refuse it (offline, 5xx): the token is kept and the boot screen offers a retry. */
	restoreError = $state<string | null>(null);
	user = $state<User | null>(null);
	accounts = $state<AccountAccess[]>([]);
	account = $state<AccountAccess | null>(null);
	/** `business` works on an account; `admin` is the system Administration (a pure administrator is always there). */
	context = $state<AppContext>('business');
	/** True while no administrator exists (first-run setup); null until the server answered. */
	needsSetup = $state<boolean | null>(null);

	loginLocale = $state<Locale>(DEFAULT_LOCALE);
	loginError = $state<string | null>(null);
	/** Step of the sign-in form (password, 2FA code, email recovery). */
	loginState = $state<LoginState>(LOGIN_START);
	/** When the login view may use the authenticator: only a tap opens the modal prompt. */
	readonly passkeyLogin: PasskeyLogin;
	/** Set after an email recovery switched 2FA off: Settings > Security asks to set it up again. */
	mfaResetNotice = $state(false);
	private landing: string | null = null;
	/** Username the one-time «enable a passkey» offer is shown for (null: no offer). */
	passkeyOffer = $state<string | null>(null);
	/** Set by the offer's «Enable»: Settings > Security opens the add-passkey dialog once. */
	passkeyAddRequested = $state(false);

	ownSettings = $state<AppSettings>(defaultSettings());
	/** Settings of the active account (currency, issuer). */
	settings = $state<AppSettings>(defaultSettings());
	settingsDraft = $state<AppSettings>(defaultSettings());
	/** The draft differs from the saved settings; it survives navigation, so every page can say there are pending changes. */
	get settingsDirty(): boolean {
		return !sameSettings(this.settingsDraft, this.settings);
	}

	clients = $state<Client[]>([]);
	/** The dashboard figures, computed by the server for the browser's date and the settings currency (null until the first answer). */
	summary = $state<InvoiceSummary | null>(null);
	/** Load state of the account's clients, invoices and catalogs: views show a skeleton while loading and an error with a retry on failure, never "empty" or zero. */
	dataStatus = $state<LoadStatus>('idle');
	/** True once the history list's first page resolved for the current direction. */
	invoicesLoaded = $state(false);
	/** Load state of the readers of the account. */
	sharingStatus = $state<LoadStatus>('idle');
	taxes = $state<Tax[]>([]);
	withholdings = $state<Withholding[]>([]);
	/** Previews of the next fiscal / non-fiscal collection-note number; the server assigns the final one. */
	nextNumber = $state('');
	nextNonFiscalNumber = $state('');
	/** Preview of the next payment-note number (own sequence); the server assigns the final one. */
	nextPaymentNumber = $state('');

	/** Per-part fetch counter: of two fetches of one part, only the newer one is applied. */
	private readonly partStamp: Record<DataPart, number> = { clients: 0, taxes: 0, withholdings: 0, summary: 0, numberFiscal: 0, numberNonFiscal: 0, numberPayment: 0 };
	/** The newest page request; an older answer is dropped and its request aborted. */
	private searchSeq = 0;
	private searchAbort: AbortController | null = null;
	/** A page request is in flight. */
	private pageInFlight = false;
	/** The history list is on screen: writes read its page again at once; otherwise they only mark it stale. */
	private listVisible = false;
	/** A write changed what the page on hand shows while the list was not on screen: the next visit reads it again. */
	private pageStale = false;
	/** Counts the writes that touched the page on hand: an answer clears `pageStale` only if none came after its request. */
	private pageWrites = 0;
	/** Whether a page was read for the current direction: a failed read of the first one is the error state. */
	private pageRead = false;
	/** The order and page the rows on screen were read with: a failed read puts the controls back to them. */
	private shown: { page: number; sort: SortState } = { page: 0, sort: null };
	/** The date and currency the summary on hand was computed for. */
	private summaryFor = '';

	/** The direction the history list (filters, results, selection, exports) is showing. */
	listDirection = $state<InvoiceDirection>(DEFAULT_INVOICE_DIRECTION);
	invoiceFilter = $state(emptyFilter());
	/** The page of the history list on screen, in the order the server answered. */
	invoiceResults = $state<Invoice[]>([]);
	/** How many notes the filters match, whatever the page (the server's count). */
	invoiceCount = $state(0);
	/** Display totals of every matching note (the server's). */
	invoiceTotals = $state<DisplayTotals | null>(null);
	/** The server cut the ids of the filtered set: select-all and export cannot cover all of it. */
	invoiceIdsTruncated = $state(false);
	invoiceIdsLimit = $state(0);
	/** The first page of the list could not be read: the view shows the error with a retry, not an empty list. */
	invoicePageFailed = $state(false);
	/** The column the user sorted by (null: the server's default, newest first); the server does the sorting. */
	invoiceSort = $state<SortState>(null);
	/** Zero-based page on screen. */
	invoicePage = $state(0);
	invoiceFilterError = $state<string | null>(null);
	readonly invoiceSelection = new Selection();
	/** Bank movements checked in the movements list on screen. */
	readonly movementSelection = new Selection();

	clientQuery = $state('');
	clientDocFilter = $state('');
	clientPage = $state(0);

	editor = $state(new EditorState(draftInvoice('issued', defaultSettings(), [], '')));
	/** True from the invoice write until the save has settled (refetch, reset, navigation): the editor is locked meanwhile. */
	saving = $state(false);
	/** Counts the deliberate changes of the open editor (reset, a load applied or started), so late answers and forms can tell it moved on. */
	private editorEpoch = 0;
	/** Counts the detail loads: only the latest one is shown. */
	private detailSeq = 0;
	editorPane = $state<EditorPane>('edit');

	clientForm = $state<ClientFormState | null>(null);
	taxForm = $state<TaxFormState | null>(null);
	withholdingForm = $state<WithholdingFormState | null>(null);
	recurringPanel = $state<RecurringPanelState | null>(null);
	recurringForm = $state<RecurringFormState | null>(null);
	detail = $state<DetailState | null>(null);
	confirmRequest = $state<ConfirmRequest | null>(null);
	/** True while the work the open confirmation asked for runs: the dialog stays open and cannot be answered. */
	confirmBusy = $state(false);
	private confirmRun = 0;
	/** Keys of the actions in flight (see `runOnce`). */
	private pending = $state<Record<string, true>>({});
	private pendingEpoch = 0;
	/** Remaining milliseconds while the expiry warning is open, otherwise null. */
	expiryRemainingMs = $state<number | null>(null);
	expiryBusy = $state(false);

	sharing = $state<{ grants: Grant[]; username: string; level: GrantLevel; error: string | null }>({ grants: [], username: '', level: 'read', error: null });
	users = $state<{ list: User[]; form: NewUser; error: string | null }>({ list: [], form: newUser(), error: null });
	exports = $state<{ list: Export[]; loadedAt: number | null }>({ list: [], loadedAt: null });
	readonly exportsOutage = new ReloadOutage();

	toasts = $state<Toast[]>([]);
	private toastSeq = 0;

	/** Clients by id, invoice count per client and invoices per catalog tax (the server counts them). */
	readonly clientIndex = $derived(new Map(this.clients.filter((c) => c.id !== null).map((c) => [c.id as number, c])));
	readonly invoiceCounts = $derived(usageOf(this.clients));
	readonly withholdingUsage = $derived(usageOf(this.withholdings));
	readonly taxUsage = $derived(usageOf(this.taxes));

	constructor(
		httpApi = new HttpApi(import.meta.env.VITE_API_URL ?? ''),
		documents: DocumentPort = new BrowserFiles(),
		authenticator: PasskeyAuthenticator = new BrowserPasskeys()
	) {
		// Every call of the app goes through this one object, so the writes that drop the cached lists cannot be bypassed.
		this.lists = cacheLists(httpApi, { reads: CACHED_LIST_READS, writes: CACHED_LIST_WRITES });
		const api = this.lists.api;
		this.api = api;
		this.passkeys = new PasskeyService(api, authenticator);
		// The hint lives on the device (localStorage); a refused passkey only for the tab (sessionStorage).
		this.passkeyHint = new PasskeyHintStore(storage(), legacyStorage());
		this.passkeyLogin = new PasskeyLogin({
			authenticator,
			hint: this.passkeyHint,
			fetchChallenge: () => this.passkeys.startSignIn(),
			attempt: (request) => this.attemptPasskey(request.mediation, request.signal, request.challenge),
			fail: (error) => void this.failPasskey(error, false),
			hasSession: () => this.user !== null
		});
		this.loginState = this.entryState();
		this.documents = documents;
		this.auth = new AuthService(api, api, api, api);
		this.tokens = new TokenStore(storage(), legacyStorage());
		this.sync = new SessionSync(this.tokens);
		this.expiry = new ExpiryWatcher({
			onWarn: (ms) => (this.expiryRemainingMs = ms),
			onTick: (ms) => (this.expiryRemainingMs = ms),
			onExpire: () => this.expire()
		});
		this.sync.listen((message) => this.onPeer(message));
		this.clientService = new ClientService(api);
		this.invoiceService = new InvoiceService(api, api, documents);
		this.exchangeRateService = new ExchangeRateService(api);
		this.exportService = new ExportService(api, documents);
		this.backupService = new BackupService(api, documents);
		this.bankService = new BankService(api);
		this.pocketService = new PocketService(api, documents);
		this.bankSyncAdminService = new BankSyncAdminService(api);
		this.bankSyncService = new BankSyncService(api);
		this.recurringService = new RecurringService(api);
		this.taxUnitService = new TaxUnitService(api);
		this.settingsService = new SettingsService(api);
		this.taxService = new TaxService(api);
		this.withholdingService = new WithholdingService(api);
		this.accountService = new AccountService(api);
		this.userService = new UserService(api);
		this.setupService = new SetupService(api);
		this.systemMailService = new SystemMailService(api);
		const stored = parseLocale(storage()?.getItem(LOCALE_KEY) ?? '');
		this.applyLocale(stored ?? DEFAULT_LOCALE);
	}

	get signedIn(): boolean {
		return this.user !== null;
	}

	/** Owner and full access write; read access only browses. Nothing is writable in Administration. */
	get canWrite(): boolean {
		return this.context === 'business' && this.account !== null && isWritable(this.account);
	}

	/** True once the account data was fetched successfully. */
	get dataLoaded(): boolean {
		return this.dataStatus === 'ready';
	}

	/** True once the readers of the account were fetched successfully. */
	get sharingLoaded(): boolean {
		return this.sharingStatus === 'ready';
	}

	/**
	 * Kept as a derived value so what reads it (the admin views reload when it turns true) reacts to the capability
	 * changing, not to the user object being replaced with the same capability.
	 */
	private readonly adminCapability = $derived(this.user?.canAdmin === true);

	/** May use the system administration (pure administrator or granted): capability, not the current context. */
	get isAdmin(): boolean {
		return this.adminCapability;
	}

	/** The Administration context is open. */
	get inAdmin(): boolean {
		return this.context === 'admin';
	}

	get isPureAdmin(): boolean {
		return this.user !== null && isPureAdmin(this.user);
	}

	/** Blocking state: the user has to set a new password before anything else. */
	get mustChangePassword(): boolean {
		return this.user?.mustChangePassword === true;
	}

	/** The account whose sharing the Sharing page manages: the own one (`null`) or a shared account the user may write to. */
	get sharingScope(): number | null {
		return this.account && !this.isOwnActive && this.canWrite ? accountId(this.account) : null;
	}

	get isOwnActive(): boolean {
		return this.account !== null && this.user !== null && accountId(this.account) === this.user.id;
	}

	private syncSession(): void {
		const session = this.session;
		this.user = session?.user ?? null;
		this.accounts = session ? [...session.accounts] : [];
		// An unchanged active account keeps the object views and effects already depend on.
		const active = session?.active ?? null;
		if (!sameAccess(this.account, active)) this.account = active;
	}

	/* Errors and toasts */

	/** Ends the session on 401 (returns null); otherwise the text to show. */
	fail(error: unknown): string | null {
		const appError = toAppError(error);
		if (appError.isUnauthorized) {
			this.auth.forget();
			this.expireSession();
			return null;
		}
		if (appError.hasCode(PASSWORD_CHANGE_REQUIRED) && this.user) {
			// The server wants a new password first: the blocking screen takes over.
			this.applyUser({ ...$state.snapshot(this.user), mustChangePassword: true });
			return null;
		}
		return errorText(appError);
	}

	report(error: unknown): void {
		const text = this.fail(error);
		if (text) this.toastError(text);
	}

	isPending(key: string): boolean {
		return this.pending[key] === true;
	}

	/**
	 * Runs `work` unless the same key is already running: a second start makes no request and resolves to undefined. The key
	 * is released when the work settles (success or failure) and when the session ends or the account changes.
	 */
	async runOnce<T>(key: string, work: () => Promise<T>): Promise<T | undefined> {
		if (this.pending[key]) return undefined;
		const epoch = this.pendingEpoch;
		this.pending[key] = true;
		try {
			return await work();
		} finally {
			// A reset in between already released the key, and the same key may belong to a newer run by now.
			if (this.pendingEpoch === epoch) delete this.pending[key];
		}
	}

	private clearPending(): void {
		this.pendingEpoch++;
		this.pending = {};
	}

	/** Awaits `work`; on failure reports it and resolves to undefined. */
	async take<T>(work: Promise<T>): Promise<T | undefined> {
		try {
			return await work;
		} catch (error) {
			this.report(error);
			return undefined;
		}
	}

	toastOk(text: string, link?: Toast['link']): void {
		this.pushToast({ text, error: false, link });
	}

	toastError(text: string): void {
		this.pushToast({ text, error: true });
	}

	dismissToast(id: number): void {
		this.toasts = this.toasts.filter((toast) => toast.id !== id);
	}

	private pushToast(toast: Omit<Toast, 'id'>): void {
		const id = ++this.toastSeq;
		this.toasts = [...this.toasts, { ...toast, id }].slice(-MAX_TOASTS);
		setTimeout(() => this.dismissToast(id), toast.error ? TOAST_ERROR_MS : TOAST_OK_MS);
	}

	/* Session */

	applyLocale(locale: Locale): void {
		setLocale(locale);
		this.auth.setLocale(locale);
		this.loginLocale = locale;
		storage()?.setItem(LOCALE_KEY, locale);
	}

	/** Restores the session of the stored token while it has not expired. */
	async restore(): Promise<void> {
		const stored = this.tokens.resumable();
		if (!stored) {
			await this.checkSetup();
			this.ready = true;
			return;
		}
		this.restoring = true;
		this.restoreError = null;
		try {
			const { session, settings } = await this.auth.resume(stored.token, stored.expiresAt, this.loginLocale);
			this.startSession(session, settings);
		} catch (error) {
			if (!toAppError(error).isUnauthorized) {
				// The server was not able to answer, which says nothing about the token: keep it and offer a retry.
				this.restoreError = errorText(error);
				return;
			}
			// Only the token that was refused: another tab may have stored a newer one during the request.
			if (this.tokens.load()?.token === stored.token) this.tokens.clear();
			await this.checkSetup();
		} finally {
			this.restoring = false;
			if (this.restoreError === null) this.ready = true;
		}
	}

	/** The boot screen's «Reintentar»: the same restore again. */
	async retryRestore(): Promise<void> {
		await this.restore();
	}

	/** The boot screen's «Iniciar sesión»: gives up on the kept token (it must not resume a session later) and opens the login page. */
	async abandonRestore(): Promise<void> {
		this.tokens.clear();
		this.auth.forget();
		this.restoreError = null;
		await this.checkSetup();
		this.ready = true;
		void goto(paths.login);
	}

	/** Asks the server whether the first administrator still has to be created (nobody is signed in yet). */
	private async checkSetup(): Promise<void> {
		this.needsSetup = await this.setupService.needed();
	}

	/**
	 * First-run setup: creates the administrator with the one-time token, then signs in with those credentials.
	 * Resolves the error text (null when signed in or when the session ended).
	 */
	async completeSetup(draft: SetupDraft): Promise<string | null> {
		try {
			await this.setupService.create($state.snapshot(draft));
		} catch (error) {
			// Someone else finished the setup meanwhile: the login page is the right place now.
			if (toAppError(error).hasCode('setup.already_done')) {
				this.needsSetup = false;
				void goto(paths.login, { replaceState: true });
			}
			return errorText(error);
		}
		this.needsSetup = false;
		this.loginError = null;
		const signedIn = await this.signIn(draft.username.trim(), draft.password);
		return signedIn ? null : this.loginError;
	}

	async signIn(username: string, password: string): Promise<boolean> {
		const locale = this.loginLocale;
		this.applyLocale(locale);
		try {
			const outcome = await this.auth.login(username, password, locale);
			if ('mfaRequired' in outcome) {
				this.loginError = null;
				this.loginState = challenged(outcome);
				return false;
			}
			this.finishLogin(outcome);
			return true;
		} catch (error) {
			this.loginError = errorText(error);
			return false;
		}
	}

	/** The first login step: the passkey one when this device remembers a passkey and the browser can use it. */
	private entryState(): LoginState {
		return entryState(this.passkeyHint.get(), this.passkeys.authenticator.isSupported(), this.passkeyHint.refused());
	}

	/**
	 * Signs in with a passkey (usernameless, skips password and TOTP): fetches its own challenge, then asks the browser.
	 * Resolves false without a message when the user dismissed the prompt; other failures show the password step.
	 */
	async signInWithPasskey(mediation?: PasskeyMediation, signal?: AbortSignal): Promise<boolean> {
		return (await this.attemptPasskey(mediation, signal)) === 'signed_in';
	}

	/** One ceremony; `challenge` is the one already fetched (the tap calls the browser without waiting for the network). */
	private async attemptPasskey(mediation?: PasskeyMediation, signal?: AbortSignal, challenge?: PasskeyChallenge): Promise<PasskeyOutcome> {
		const locale = this.loginLocale;
		this.applyLocale(locale);
		try {
			const login = await (challenge ? this.passkeys.finishSignIn(challenge, mediation, signal) : this.passkeys.signIn(mediation, signal));
			const granted = await this.auth.open(login, locale);
			this.passkeyHint.set(login.user.username);
			this.finishLogin(granted);
			return 'signed_in';
		} catch (error) {
			return this.failPasskey(error, mediation === 'conditional');
		}
	}

	/** A conditional (background) failure stays out of the form; a tapped one shows the password step with its message. */
	private failPasskey(error: unknown, background: boolean): PasskeyOutcome {
		const appError = toAppError(error);
		if (appError.hasCode('passkey.unknown_credential')) this.passkeyHint.clear();
		if (appError.isCancelled) return 'cancelled';
		if (!background) {
			this.loginState = afterPasskeyError(this.loginState, appError);
			this.loginError = errorText(appError);
		}
		return 'failed';
	}

	/** «Use password» on the passkey step. */
	usePassword(): void {
		this.passkeyHint.refuse();
		this.loginError = null;
		this.loginState = usePassword(this.loginState);
	}

	/** Second step: the authenticator code (or the emailed one while recovering). */
	async submitCode(code: string): Promise<boolean> {
		const state = this.loginState;
		if (state.step === 'password' || state.step === 'passkey') return false;
		return this.secondStep(
			state.step === 'recovery'
				? this.auth.recoverMfa(state.token, code, this.loginLocale)
				: this.auth.loginMfa(state.token, code, this.loginLocale)
		);
	}

	/** "Perdí mi segundo factor": show the recovery step (nothing is sent yet). */
	lostSecondFactor(): void {
		this.loginError = null;
		this.loginState = lostFactor(this.loginState);
	}

	backToCode(): void {
		this.loginError = null;
		this.loginState = backToCode(this.loginState);
	}

	/** Cancels the second step and shows the password form again. */
	backToPassword(): void {
		this.loginError = null;
		this.loginState = LOGIN_START;
	}

	async sendRecoveryEmail(): Promise<boolean> {
		const state = this.loginState;
		if (state.step !== 'recovery') return false;
		try {
			const sent = await this.auth.sendMfaEmail(state.token);
			this.loginError = null;
			this.loginState = emailSent(this.loginState, sent.emailHint);
			return true;
		} catch (error) {
			return this.failSecondStep(error);
		}
	}

	private async secondStep(work: Promise<Granted>): Promise<boolean> {
		try {
			this.finishLogin(await work);
			return true;
		} catch (error) {
			return this.failSecondStep(error);
		}
	}

	/** An expired MFA token returns to the password step with a message; other errors keep the step. */
	private failSecondStep(error: unknown): false {
		const appError = toAppError(error);
		this.loginState = afterError(this.loginState, appError);
		this.loginError = errorText(appError);
		return false;
	}

	/** Adopts a granted session exactly as a password-only login does. */
	private finishLogin(granted: Granted): void {
		const { session, settings, token, expiresAt, mfaReset } = granted;
		this.tokens.save(token, expiresAt);
		this.sync.broadcast({ type: 'token', token, expiresAt });
		this.loginError = null;
		this.loginState = LOGIN_START;
		this.mfaResetNotice = mfaReset;
		this.landing = mfaReset ? `${paths.settings}#security` : null;
		this.startSession(session, settings);
		void this.maybeOfferPasskey(session.user);
	}

	/** After a password login: offers once to enable a passkey when the device can use one. Never blocks or throws. */
	private async maybeOfferPasskey(user: User): Promise<void> {
		try {
			const supported = this.passkeys.authenticator.isSupported();
			const platformAvailable = supported && (await this.passkeys.authenticator.platformAvailable());
			const dismissed = this.passkeyHint.offerDismissed(user.username);
			if (this.user?.id !== user.id) return;
			if (shouldOfferPasskey({ hasPasskeys: user.hasPasskeys, supported, platformAvailable, dismissed })) this.passkeyOffer = user.username;
		} catch {
			// The offer is a convenience: any failure just skips it.
		}
	}

	/** «Not now»: remembers on this device not to offer again to this account. */
	dismissPasskeyOffer(): void {
		if (this.passkeyOffer) this.passkeyHint.dismissOffer(this.passkeyOffer);
		this.passkeyOffer = null;
	}

	/** «Enable»: goes to Settings > Security and opens the add-passkey dialog there. */
	acceptPasskeyOffer(): void {
		this.passkeyOffer = null;
		this.passkeyAddRequested = true;
		void goto(`${paths.settings}#security`);
	}

	/** Where to go right after signing in (consumed once). */
	takeLanding(): string {
		const to = this.landing ?? homeFor(this.context);
		this.landing = null;
		return to;
	}

	/** Replaces the signed-in user with the one the server just returned (email/2FA changes). */
	applyUser(user: User): void {
		if (!this.session) return;
		this.session.user = user;
		this.syncSession();
	}

	/** Runs a security call: the updated value, or the text to show (null when the session ended). */
	async attempt<T>(work: Promise<T>): Promise<{ value: T } | { error: string | null }> {
		try {
			return { value: await work };
		} catch (error) {
			return { error: this.fail(error) };
		}
	}

	private startSession(session: Session, own: AppSettings): void {
		this.applyLocale(own.locale);
		// A pure administrator has no settings on the server: the theme is a device preference.
		if (isPureAdmin(session.user)) own = { ...own, theme: storedTheme() ?? own.theme };
		this.ownSettings = own;
		this.settings = structuredClone(own);
		this.settingsDraft = structuredClone(own);
		this.session = session;
		this.context = initialContext(session.user, storage()?.getItem(CONTEXT_KEY) ?? null);
		this.syncSession();
		this.clearAccountState();
		this.resetEditor();
		this.expiry.start(session.expiresAt);
		void this.reload();
	}

	logout(): void {
		if (this.editor.isDirty) {
			this.askDiscard(() => this.signOut());
			return;
		}
		void this.signOut();
	}

	/** Revokes the session on the server (errors ignored), then forgets it here and in other tabs. */
	async signOut(): Promise<void> {
		await this.runOnce(pendingKey.signOut(), async () => {
			await this.auth.logout();
			this.sync.broadcast({ type: 'logout' });
			// Signing out on purpose: the next sign-in of this tab starts on the password step.
			this.passkeyHint.refuse();
			this.endSession();
			void goto(paths.login);
		});
	}

	/** The token ran out: revoke best effort (the server accepts an expired-but-signed one) and show why. */
	private expire(): void {
		void this.auth.logout();
		this.sync.broadcast({ type: 'logout' });
		this.expireSession();
	}

	/** "Mantener sesión": renews the token once across tabs; any failure ends the session. */
	async keepSession(): Promise<void> {
		const session = this.session;
		if (!session || this.expiryBusy) return;
		this.expiryBusy = true;
		try {
			const grant = await this.sync.refresh(() => this.auth.refresh(), session.expiresAt, session.user.id);
			this.adoptGrant(grant.token, grant.expiresAt);
		} catch (error) {
			if (error instanceof SessionUserMismatch) {
				this.endForeignSession();
				return;
			}
			const text = toAppError(error).isUnauthorized ? t('err.session_expired') : errorText(error);
			this.auth.forget();
			this.sync.broadcast({ type: 'logout' });
			this.expireSession(text);
		} finally {
			this.expiryBusy = false;
		}
	}

	/** Installs a renewed token (from this tab or another) and reschedules the warning. */
	private adoptGrant(token: string, expiresAt: string): void {
		if (!this.session) return;
		this.auth.adopt(token);
		this.session.expiresAt = expiresAt;
		this.tokens.save(token, expiresAt);
		this.expiryRemainingMs = null;
		this.expiry.start(expiresAt);
	}

	private onPeer(message: SessionMessage): void {
		if (!this.session) return;
		if (message.type === 'token') {
			// A token is installed only when it names this tab's user; anything else (or unreadable) ends the session.
			if (tokenOwner(message.token) === this.session.user.id) this.adoptGrant(message.token, message.expiresAt);
			else this.endForeignSession();
			return;
		}
		this.auth.forget();
		this.endSession();
		void goto(paths.login);
	}

	private expireSession(message: string = t('err.session_expired')): void {
		this.endSession();
		this.loginError = message;
		void goto(paths.login);
	}

	/**
	 * Another user's token reached this tab (storage or broadcast): this tab ends its session and goes to the login page.
	 * The token belongs to the other tab, so it stays stored and nobody is told to sign out.
	 */
	private endForeignSession(): void {
		this.endSession(false);
		this.loginError = t('err.session_changed');
		void goto(paths.login);
	}

	private endSession(clearStored = true): void {
		this.loginState = this.entryState();
		this.mfaResetNotice = false;
		this.passkeyOffer = null;
		this.passkeyAddRequested = false;
		this.expiry.stop();
		this.expiryRemainingMs = null;
		this.auth.forget();
		if (clearStored) this.tokens.clearIfOwnedBy(this.session?.user.id ?? null);
		this.session = null;
		this.context = 'business';
		this.syncSession();
		this.clearAccountState();
		this.sharing = { grants: [], username: '', level: 'read', error: null };
		this.sharingStatus = 'idle';
		this.users = { list: [], form: newUser(), error: null };
		this.confirmRequest = null;
		this.confirmBusy = false;
		this.confirmRun++;
		this.replaceEditor(new EditorState(draftInvoice('issued', defaultSettings(), [], '')));
		this.detailSeq++;
		// The next person to sign in must not see these settings: only the device's own choices (login language, stored theme) stay.
		const device: AppSettings = { ...defaultSettings(), locale: this.ownSettings.locale, theme: storedTheme() ?? defaultSettings().theme };
		this.ownSettings = device;
		this.settings = structuredClone(device);
		this.settingsDraft = structuredClone(device);
		this.applyLocale(device.locale);
	}

	private clearAccountState(): void {
		this.clearPending();
		// What was cached belongs to the account being left.
		this.lists.clear();
		// A search of the account being left must not land on the next one.
		this.searchSeq++;
		this.searchAbort?.abort();
		this.clients = [];
		this.dataStatus = 'idle';
		this.invoicesLoaded = false;
		this.summary = null;
		this.summaryFor = '';
		this.pageInFlight = false;
		this.pageStale = false;
		this.pageRead = false;
		this.invoicePageFailed = false;
		this.shown = { page: 0, sort: null };
		this.taxes = [];
		this.withholdings = [];
		this.nextNumber = '';
		this.nextNonFiscalNumber = '';
		this.nextPaymentNumber = '';
		this.invoiceFilter = emptyFilter();
		this.invoiceResults = [];
		this.invoiceCount = 0;
		this.invoiceTotals = null;
		this.invoiceIdsTruncated = false;
		this.invoiceSort = null;
		this.invoicePage = 0;
		this.invoiceFilterError = null;
		this.invoiceSelection.reset();
		this.movementSelection.reset();
		this.clientQuery = '';
		this.clientDocFilter = '';
		this.clientPage = 0;
		this.clientForm = null;
		this.taxForm = null;
		this.withholdingForm = null;
		this.recurringPanel = null;
		this.recurringForm = null;
		this.detail = null;
		this.exports = { list: [], loadedAt: null };
	}

	/** The account switcher: a business account id, or `'admin'` for the Administration context. */
	switchContext(target: number | 'admin', to: string = paths.users): void {
		if (target === 'admin') {
			if (!this.isAdmin || this.inAdmin) return;
			if (this.editor.isDirty) this.askDiscard(() => this.enterAdmin(to));
			else this.enterAdmin(to);
			return;
		}
		if (!this.inAdmin) return this.switchAccount(target);
		if (this.isPureAdmin) return;
		void this.leaveAdmin(target);
	}

	private setContext(context: AppContext): void {
		this.context = context;
		try {
			storage()?.setItem(CONTEXT_KEY, context);
		} catch {
			// Remembering the choice is a convenience only.
		}
	}

	private enterAdmin(to: string): void {
		this.setContext('admin');
		this.clearAccountState();
		this.resetEditor();
		if (location.pathname !== to) void goto(to);
	}

	private async leaveAdmin(id: number): Promise<void> {
		this.setContext('business');
		await this.activateAccount(id);
		void goto(paths.home);
	}

	switchAccount(id: number): void {
		if (this.account && accountId(this.account) === id) {
			// Choosing the account already shown cancels a switch still waiting for its settings.
			this.switchSeq++;
			return;
		}
		if (this.editor.isDirty) {
			this.askDiscard(() => this.activateAccount(id));
			return;
		}
		void this.activateAccount(id);
	}

	/**
	 * Switches the active account. Nothing changes until what the switch needs (the account's settings) has arrived, so
	 * a failed or superseded switch leaves the previous account and its data exactly as they were.
	 */
	private async activateAccount(id: number): Promise<void> {
		const session = this.session;
		const target = session?.accounts.find((item) => accountId(item) === id);
		if (!session || !target) return;
		const seq = ++this.switchSeq;
		let settings: AppSettings;
		if (accountId(target) === session.user.id) settings = structuredClone($state.snapshot(this.ownSettings));
		else {
			const loaded = await this.take(this.settingsService.load(target));
			// Gone (signed out, another switch started) or failed: the failure was already reported.
			if (!loaded || this.session !== session || this.switchSeq !== seq) return;
			settings = loaded;
		}
		if (!session.select(id)) return;
		this.syncSession();
		this.clearAccountState();
		this.sharing = { grants: [], username: '', level: 'read', error: null };
		this.sharingStatus = 'idle';
		this.settings = settings;
		this.settingsDraft = structuredClone($state.snapshot(this.settings));
		this.resetEditor();
		await this.reload();
		if (!this.canWrite && location.pathname.startsWith(paths.editor)) void goto(paths.home);
	}

	async refreshAccounts(): Promise<void> {
		const session = this.session;
		if (!session) return;
		await this.take(this.auth.refreshAccounts(session));
		if (this.session === session) this.syncSession();
	}

	/* Account data */

	/**
	 * Loads everything of the active account: clients, the dashboard summary, the catalogs and the next numbers, and the page
	 * of the history list when it is on screen. This is what a session start, an account switch and the retry after an error
	 * need; a write refreshes only what it changed (`refresh`).
	 */
	async reload(): Promise<void> {
		const account = this.account;
		// Administration and a pending password change have no account data to load.
		if (!account || this.inAdmin || this.mustChangePassword) return;
		// A later reload keeps the data on screen; only the first load (or a retry after an error) shows the skeleton.
		if (this.dataStatus !== 'ready') this.dataStatus = 'loading';
		const page = this.listVisible && !this.invoicesLoaded && !this.pageInFlight ? this.loadInvoicePage() : Promise.resolve();
		const [ok] = await Promise.all([this.loadParts(account, ALL_PARTS), page]);
		if (!ok || !this.sameAccount(account)) return;
		this.rebuildBlankEditor();
	}

	/**
	 * Refreshes only `parts` of the active account's data after a write. The mapping of each write to its parts lives next
	 * to it (`saveTax`, `deleteTax`, ..., `refreshAfterInvoiceWrite`). While the data is not loaded yet (first load still
	 * running or failed) there is nothing to patch, so the full load runs instead.
	 */
	async refresh(parts: readonly DataPart[]): Promise<void> {
		const account = this.account;
		if (!account || this.inAdmin || this.mustChangePassword) return;
		if (this.dataStatus !== 'ready') {
			await this.reload();
			return;
		}
		const ok = await this.loadParts(account, parts);
		if (!ok || !this.sameAccount(account)) return;
		this.rebuildBlankEditor();
	}

	/**
	 * Fetches `parts` in parallel and applies them together. A part a newer fetch of the same part overtook is dropped, as is
	 * everything for an account that is no longer the active one. Returns false when the fetch failed (already reported; data
	 * on screen stays).
	 */
	private async loadParts(account: AccountAccess, parts: readonly DataPart[]): Promise<boolean> {
		const stamps = new Map<DataPart, number>();
		for (const part of parts) stamps.set(part, ++this.partStamp[part]);
		let appliers: (() => void)[];
		try {
			appliers = await Promise.all(parts.map((part) => this.loadPart(account, part)));
		} catch (error) {
			if (!this.sameAccount(account)) return false;
			// A failed refresh of data already on screen keeps it; only a first load becomes the error state.
			if (this.dataStatus !== 'ready') this.dataStatus = 'error';
			this.report(error);
			return false;
		}
		if (!this.sameAccount(account)) return false;
		parts.forEach((part, index) => {
			if (this.partStamp[part] === stamps.get(part)) appliers[index]();
		});
		// Only the full load makes the data ready; a partial refresh of data that is not ready never gets here (see `refresh`).
		if (parts === ALL_PARTS) this.dataStatus = 'ready';
		return true;
	}

	private loadPart(account: AccountAccess, part: DataPart): Promise<() => void> {
		const next = (fiscal: boolean, direction?: InvoiceDirection): Promise<string> =>
			isWritable(account) ? this.invoiceService.nextInvoiceNumber(account, fiscal, direction) : Promise.resolve('');
		switch (part) {
			case 'clients':
				return this.clientService.all(account).then((value) => () => void (this.clients = value));
			case 'taxes':
				return this.taxService.all(account).then((value) => () => void (this.taxes = value));
			case 'withholdings':
				return this.withholdingService.all(account).then((value) => () => void (this.withholdings = value));
			case 'summary': {
				// The browser's date and the settings currency: the server has no time zone and no currency of its own to guess.
				const currency = this.settings.currencyCode;
				const today = isoDate(new Date());
				return this.invoiceService.summary(account, currency, today).then((value) => () => {
					this.summary = value;
					this.summaryFor = `${currency}|${today}`;
				});
			}
			case 'numberFiscal':
				return next(true).then((value) => () => void (this.nextNumber = value));
			case 'numberNonFiscal':
				return next(false).then((value) => () => void (this.nextNonFiscalNumber = value));
			case 'numberPayment':
				return next(true, 'received').then((value) => () => void (this.nextPaymentNumber = value));
		}
	}

	/** Reads the summary again when the day or the currency it was computed for is no longer the current one. */
	async refreshSummaryIfStale(): Promise<void> {
		if (!this.account || this.summary === null) return;
		if (this.summaryFor === `${this.settings.currencyCode}|${isoDate(new Date())}`) return;
		await this.refresh(['summary']);
	}

	/** After a load the blank editor is rebuilt with the new catalogs, numbers and settings; an editor in use is left alone. */
	rebuildBlankEditor(): void {
		if (this.signedIn && !this.editor.isEditing && !this.editor.isDirty) {
			this.editor = new EditorState(this.blankInvoice(this.editor.invoice.direction));
		}
	}

	/** Runs the account load again after it failed (the error state's «Reintentar»). */
	async retryLoad(): Promise<void> {
		await this.reload();
	}

	/*
	 * Writes and what each one refreshes. Rule: refetch what the write can change, nothing else; a collection is never
	 * patched locally except the status and the email of a note, which are patched in every copy held (the page, the open
	 * detail, the summary's recent notes). The figures (dashboard, header totals, usage counts) come from the server.
	 *
	 *  tax saved           taxes. The default flag can move between rows (same list); invoice rows hold a copy of the tax.
	 *  tax deleted         taxes and withholdings (the server detaches the tax from withholdings based on it: `baseTaxId`).
	 *  withholding saved   withholdings (the default flag moves inside that list); invoice rows hold a copy.
	 *  withholding deleted withholdings.
	 *  client saved/deleted clients (their invoice count comes with them).
	 *  settings saved      nothing is fetched except the summary when the currency changed; the blank editor is rebuilt.
	 *  invoice created     the summary, clients, taxes and withholdings (their usage counts), the sequence it advanced, and the
	 *                      page of its direction's list.
	 *  invoice updated     the same without the sequence (numbers and direction cannot change).
	 *  invoice deleted     the same, with its sequence (a sequence without a stored counter is seeded from the rows); a page
	 *                      that is now past the end moves to the last one.
	 *  status changed      patched in every copy; the summary (pending and voided figures move). The page keeps its count,
	 *                      totals, ids and order.
	 *  email sent          patched in every copy; no figure moves.
	 */

	async saveTax(account: AccountAccess, tax: Tax): Promise<Tax> {
		const saved = await this.taxService.save(account, tax);
		await this.refresh(['taxes']);
		return saved;
	}

	async deleteTax(account: AccountAccess, id: number): Promise<void> {
		await this.taxService.delete(account, id);
		await this.refresh(['taxes', 'withholdings']);
	}

	async saveWithholding(account: AccountAccess, withholding: Withholding): Promise<Withholding> {
		const saved = await this.withholdingService.save(account, withholding);
		await this.refresh(['withholdings']);
		return saved;
	}

	async deleteWithholding(account: AccountAccess, id: number): Promise<void> {
		await this.withholdingService.delete(account, id);
		await this.refresh(['withholdings']);
	}

	async saveClient(account: AccountAccess, client: Client): Promise<Client> {
		const saved = await this.clientService.save(account, client);
		await this.refresh(['clients']);
		return saved;
	}

	/** Saves the settings; the answer replaces them and the blank editor follows. Resolves to false when the save failed. */
	async saveSettings(account: AccountAccess, settings: AppSettings): Promise<boolean> {
		const saved = await this.take(this.settingsService.save(account, settings));
		if (!saved) return false;
		this.applySavedSettings(saved);
		this.rebuildBlankEditor();
		// The summary is in the settings currency: a new one asks for it again.
		void this.refreshSummaryIfStale();
		return true;
	}

	/**
	 * What an invoice write changed: the summary, the usage counts of clients, taxes and withholdings, the sequence when the
	 * write moved it, and the page of the list it belongs to. Without the note (a delete of one not held) every sequence is
	 * read again and the page of the list on screen.
	 */
	private async refreshAfterInvoiceWrite(invoice: Pick<Invoice, 'direction' | 'fiscal'> | null, sequenceMoved: boolean): Promise<void> {
		const parts: DataPart[] = ['summary', 'clients', 'taxes', 'withholdings'];
		if (!invoice) parts.push('numberFiscal', 'numberNonFiscal', 'numberPayment');
		else if (sequenceMoved) parts.push(sequencePart(invoice));
		await Promise.all([this.refresh(parts), this.refreshListPage(invoice?.direction ?? null)]);
	}

	/** Reads the page on hand again after a write: at once when the list is on screen, otherwise at its next visit. */
	private async refreshListPage(direction: InvoiceDirection | null): Promise<void> {
		if (direction !== null && direction !== this.listDirection) return;
		if ((!this.invoicesLoaded && !this.pageInFlight) || !this.account) return;
		this.pageWrites++;
		if (this.listVisible) await this.loadInvoicePage();
		else this.pageStale = true;
	}

	/** A new invoice of the direction, starting with the suggested number of its sequence. */
	blankInvoice(direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION): Invoice {
		return draftInvoice(direction, this.settings, this.taxes, direction === 'received' ? this.nextPaymentNumber : this.nextNumber, this.withholdings);
	}

	private pageRequest(): InvoicePageRequest {
		return {
			direction: this.listDirection,
			filter: $state.snapshot(this.invoiceFilter),
			page: this.invoicePage + 1,
			pageSize: PAGE_SIZE,
			sort: invoiceSortOf(this.invoiceSort)
		};
	}

	/**
	 * Reads the page of the history list for the current direction, filters, order and page. Only the latest request is
	 * shown: starting one aborts the one still running, and an answer that is no longer the latest (or for another account
	 * or direction) is dropped. A request this app aborted is not an error. A page past the end (after a delete) moves to
	 * the last one that exists; a failed read keeps the page on screen.
	 */
	async loadInvoicePage(): Promise<void> {
		const account = this.account;
		// Administration and a pending password change have no account data (the list view may mount for a moment before the guard moves on).
		if (!account || this.inAdmin || this.mustChangePassword) return;
		const seq = ++this.searchSeq;
		this.searchAbort?.abort();
		const controller = new AbortController();
		this.searchAbort = controller;
		this.pageInFlight = true;
		const writes = this.pageWrites;
		try {
			const request = this.pageRequest();
			const answer = await this.invoiceService.page(account, request, controller.signal);
			if (!this.sameAccount(account) || this.listDirection !== request.direction || seq !== this.searchSeq) return;
			const last = Math.max(Math.ceil(answer.count / answer.pageSize), 1) - 1;
			if (this.invoicePage > last) {
				this.invoicePage = last;
				await this.loadInvoicePage();
				return;
			}
			this.invoiceResults = answer.invoices;
			this.invoiceCount = answer.count;
			this.invoiceTotals = answer.totals;
			this.invoiceIdsTruncated = answer.idsTruncated;
			this.invoiceIdsLimit = answer.idsLimit;
			this.invoiceFilterError = null;
			this.shown = { page: this.invoicePage, sort: this.invoiceSort };
			if (this.pageWrites === writes) this.pageStale = false;
			this.pageRead = true;
			this.invoicePageFailed = false;
			this.invoiceSelection.sync(answer.ids, answer.idsTruncated);
		} catch (error) {
			// Superseded (or cancelled): the request that replaced it settles the status, and nothing is shown for this one.
			if (seq !== this.searchSeq || controller.signal.aborted || toAppError(error).isCancelled) return;
			const text = this.fail(error);
			if (text) this.invoiceFilterError = text;
			if (!this.pageRead) this.invoicePageFailed = true;
			this.invoicePage = this.shown.page;
			this.invoiceSort = this.shown.sort;
		}
		this.pageInFlight = false;
		this.invoicesLoaded = true;
	}

	/**
	 * Shows the history list of `direction`. Another direction starts its filters, order, page and selection over; the same
	 * one keeps them (coming back from a note) and reads again only what a write left stale or what was never read.
	 */
	async enterList(direction: InvoiceDirection): Promise<void> {
		this.listVisible = true;
		if (this.listDirection === direction) {
			if ((!this.invoicesLoaded && !this.pageInFlight) || this.pageStale || this.invoicePageFailed) await this.loadInvoicePage();
			return;
		}
		this.listDirection = direction;
		this.invoiceFilter = emptyFilter();
		this.invoiceSort = null;
		this.shown = { page: 0, sort: null };
		this.invoiceResults = [];
		this.invoicesLoaded = false;
		this.pageRead = false;
		this.invoicePageFailed = false;
		await this.searchInvoicesAnew();
	}

	/** The history list is no longer on screen: a write only marks its page stale. */
	leaveList(): void {
		this.listVisible = false;
	}

	/** Reads page 1 after the filters changed: the selection starts over. */
	async searchInvoicesAnew(): Promise<void> {
		this.invoiceSelection.reset();
		this.invoicePage = 0;
		await this.loadInvoicePage();
	}

	/** A header click: the new order starts at page 1 and keeps the selection (the same notes, in another order). */
	async sortInvoices(sort: SortState): Promise<void> {
		this.invoiceSort = sort;
		this.invoicePage = 0;
		await this.loadInvoicePage();
	}

	/** Moves the list to the zero-based `page`. */
	async goToInvoicePage(page: number): Promise<void> {
		if (page === this.invoicePage) return;
		this.invoicePage = page;
		await this.loadInvoicePage();
	}

	client(id: number): Client | undefined {
		return this.clientIndex.get(id);
	}

	clientLabel(id: number, direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION): string {
		return this.client(id)?.name ?? t(direction === 'received' ? 'supplier.fallback' : 'client.fallback', { id });
	}

	/** An amount in the active account's currency. */
	money(value: number): string {
		return money(value, this.settings.currencySymbol);
	}

	/** `+ EUR 5,00  + VES 100,00` for the amounts that could not be converted. */
	othersText(totals: DisplayTotals, separator = '  '): string | null {
		if (totals.others.length === 0) return null;
		return totals.others.map((other) => `+ ${other.code} ${amount(other.amount)}`).join(separator);
	}

	invoiceMoney(invoice: Invoice, value: number): string {
		return money(value, invoice.currencySymbol);
	}

	/* Dialogs */

	confirm(request: ConfirmRequest): void {
		// A request opened by the work of the previous one starts answerable; the older run no longer owns the busy state.
		this.confirmRun++;
		this.confirmBusy = false;
		this.confirmRequest = request;
	}

	async resolveConfirm(accepted: boolean): Promise<void> {
		const request = this.confirmRequest;
		// While the confirmed work runs the dialog cannot be answered again.
		if (!request || this.confirmBusy) return;
		if (!accepted) {
			this.confirmRequest = null;
			return;
		}
		if (request.textEntry && request.textEntry.value !== request.textEntry.expectedValue) return;
		const run = ++this.confirmRun;
		this.confirmBusy = true;
		try {
			await request.onConfirm(request.select?.value, request.extraSelect?.value);
		} catch (error) {
			this.report(error);
		} finally {
			if (this.confirmRun === run) this.confirmBusy = false;
			// Only the request that was confirmed closes: the work may have opened another one, and a session end closed it already.
			if (this.confirmRequest === request) this.confirmRequest = null;
		}
	}

	/**
	 * Reads a cached list from the server and replaces the cached answer. For the views that manage a list: the server
	 * changes lists with no write from this tab, and a managing view must not show them stale.
	 */
	freshly<T>(read: () => Promise<T>): Promise<T> {
		return this.lists.fresh(read);
	}

	/** The account's mail senders (`fresh`: skip the cache, for the section that manages them); null when they cannot be read (callers fall back to the default). */
	async loadMailSenders(fresh = false): Promise<MailSenderList | null> {
		const account = this.account;
		if (!account) return null;
		const request = () => this.api.listMailSenders(accountId(account));
		const result = await this.attempt(fresh ? this.freshly(request) : request());
		return 'value' in result ? result.value : null;
	}

	/** The account's mail templates (`fresh`: skip the cache, for the section that manages them); null when they cannot be read (callers fall back to the generic text). */
	async loadMailTemplates(fresh = false): Promise<MailTemplate[] | null> {
		const account = this.account;
		if (!account) return null;
		const request = () => this.api.listMailTemplates(accountId(account));
		const result = await this.attempt(fresh ? this.freshly(request) : request());
		return 'value' in result ? result.value : null;
	}

	/**
	 * Closes the dialogs the store keeps open without asking (a navigation took the user elsewhere). A
	 * confirmation stays: the work it confirmed may be the one that navigated.
	 */
	closeDialogs(): void {
		this.clientForm = null;
		this.taxForm = null;
		this.withholdingForm = null;
		this.recurringPanel = null;
		this.recurringForm = null;
		// A detail still loading must not open over the new page.
		this.detailSeq++;
		this.detail = null;
	}

	/**
	 * Dismisses a form dialog (Escape, the backdrop, the close button, Cancel, the system Back button): at once
	 * when nothing was typed, after the same discard question the client form asks when something was.
	 */
	dismissForm(dirty: boolean, close: () => void, message: string = t('confirm.discard_form')): void {
		if (!dirty) {
			close();
			return;
		}
		this.confirm({
			title: t('confirm.discard_title'),
			message,
			confirmLabel: t('confirm.discard_action'),
			cancelLabel: t('confirm.discard_keep'),
			onConfirm: close
		});
	}

	/** Asks before throwing away the draft; `after` runs once it was discarded. */
	askDiscard(after: () => void | Promise<void>): void {
		this.confirm({
			title: t('confirm.discard_title'),
			message: t(this.editor.isEditing ? 'confirm.discard_edit' : 'confirm.discard_new'),
			confirmLabel: t('confirm.discard_action'),
			cancelLabel: t('confirm.discard_keep'),
			onConfirm: async () => {
				this.resetEditor();
				await after();
			}
		});
	}

	askDeleteInvoice(id: number, invoiceNumber: string): void {
		this.confirm({
			title: t('confirm.delete_invoice_title'),
			message: t('confirm.delete_invoice_message', { number: invoiceNumber }),
			confirmLabel: t('confirm.delete_invoice_title'),
			textEntry: {
				label: t('confirm.delete_invoice_number', { number: invoiceNumber }),
				expectedValue: invoiceNumber,
				value: '',
				testId: 'confirm-required-text'
			},
			onConfirm: () => this.deleteInvoice(id)
		});
	}

	private async deleteInvoice(id: number): Promise<void> {
		const account = this.account;
		if (!account) return;
		const done = await this.take(this.invoiceService.delete(account, id).then(() => true));
		if (!done) return;
		this.toastOk(t('toast.invoice_deleted'));
		this.invoiceSelection.remove(id);
		if (this.detail?.invoice.id === id) this.detail = null;
		const wasEditingIt = this.editor.invoice.id === id;
		const deletedDirection = this.editor.invoice.direction;
		const gone = [...this.loadedCopies(), this.editor.invoice].find((invoice) => invoice.id === id);
		await this.refreshAfterInvoiceWrite(gone ?? null, true);
		if (wasEditingIt) {
			this.resetEditor();
			if (location.pathname.startsWith(paths.editor)) void goto(listPath(deletedDirection));
		}
	}

	askDeleteClient(id: number, name: string): void {
		this.confirm({
			title: t('confirm.delete_client_title'),
			message: t('confirm.delete_client_message', { name }),
			confirmLabel: t('confirm.delete_client_title'),
			onConfirm: async () => {
				const account = this.account;
				if (!account) return;
				const done = await this.take(this.clientService.delete(account, id).then(() => true));
				if (done) {
					this.toastOk(t('toast.client_deleted'));
					await this.refresh(['clients']);
				}
			}
		});
	}

	openClientForm(client: Client | null, fromEditor = false): void {
		if (!this.canWrite) return;
		const draft = structuredClone(client ? $state.snapshot(client) : newClient());
		this.clientForm = { client: draft, error: null, fromEditor, editorEpoch: this.editorEpoch, opened: JSON.stringify(draft) };
	}

	openTaxForm(tax: Tax | null): void {
		if (!this.canWrite) return;
		this.taxForm = { tax: structuredClone(tax ? $state.snapshot(tax) : newTax()), error: null };
	}

	openWithholdingForm(withholding: Withholding | null): void {
		if (!this.canWrite) return;
		this.withholdingForm = {
			withholding: structuredClone(withholding ? $state.snapshot(withholding) : newWithholding()),
			error: null
		};
	}

	/* Recurring invoices */

	/** Opens the "Automatic invoicing" dialog of a client and loads its templates. */
	async openRecurring(client: Client): Promise<void> {
		if (client.id === null) return;
		this.recurringPanel = {
			client: structuredClone($state.snapshot(client)),
			templates: [],
			loading: true,
			historyFor: null,
			runs: [],
			runsLoading: false,
			generated: null
		};
		await this.loadRecurring();
	}

	closeRecurring(): void {
		this.recurringPanel = null;
		this.recurringForm = null;
	}

	/** Reloads the templates (and the open history) of the client in the dialog. */
	async loadRecurring(): Promise<void> {
		const panel = this.recurringPanel;
		const account = this.account;
		if (!panel || !account || panel.client.id === null) return;
		const list = await this.take(this.recurringService.forClient(account, panel.client.id));
		if (this.recurringPanel !== panel) return;
		panel.loading = false;
		if (list) panel.templates = list;
		if (panel.historyFor !== null) await this.loadRuns(panel.historyFor);
	}

	private async loadRuns(id: number): Promise<void> {
		const panel = this.recurringPanel;
		const account = this.account;
		if (!panel || !account) return;
		panel.runsLoading = true;
		const runs = await this.take(this.recurringService.runs(account, id));
		if (this.recurringPanel !== panel || panel.historyFor !== id) return;
		panel.runsLoading = false;
		if (runs) panel.runs = runs;
	}

	/** Shows or hides the run history of a template. */
	async toggleRecurringHistory(id: number): Promise<void> {
		const panel = this.recurringPanel;
		if (!panel) return;
		if (panel.historyFor === id) {
			panel.historyFor = null;
			return;
		}
		panel.historyFor = id;
		panel.runs = [];
		await this.loadRuns(id);
	}

	openRecurringForm(template: RecurringInvoice | null): void {
		const panel = this.recurringPanel;
		if (!this.canWrite || !panel || panel.client.id === null) return;
		const base = template
			? structuredClone($state.snapshot(template))
			: {
					...newRecurring(panel.client.id),
					template: draftInvoice('issued', this.settings, this.taxes, '', this.withholdings)
				};
		this.recurringForm = { recurring: base, editor: templateEditor(base.template), error: null };
	}

	/** The template as edited: the form fields plus the invoice editor content. */
	async saveRecurring(): Promise<RecurringInvoice | null> {
		const account = this.account;
		const form = this.recurringForm;
		if (!account || !form) return null;
		const draft = applyTemplateEditor($state.snapshot(form.recurring), $state.snapshot(form.editor.invoice), $state.snapshot(form.editor.items));
		const saved = await this.recurringService.save(account, draft);
		this.recurringForm = null;
		await this.loadRecurring();
		this.toastOk(t('toast.recurring_saved', { name: saved.name }));
		return saved;
	}

	private replaceRecurring(updated: RecurringInvoice): void {
		const panel = this.recurringPanel;
		if (panel) panel.templates = panel.templates.map((item) => (item.id === updated.id ? updated : item));
	}

	async setRecurringActive(template: RecurringInvoice, active: boolean): Promise<void> {
		const account = this.account;
		if (!account || template.id === null) return;
		await this.runOnce(pendingKey.recurringActive(template.id), async () => {
			const updated = await this.take(this.recurringService.setActive(account, template.id as number, active));
			if (!updated) return;
			this.replaceRecurring(updated);
			this.toastOk(t(active ? 'toast.recurring_active_on' : 'toast.recurring_active_off', { name: updated.name }));
		});
	}

	async setRecurringAutoSend(template: RecurringInvoice, autoSend: boolean): Promise<void> {
		const account = this.account;
		if (!account || template.id === null) return;
		await this.runOnce(pendingKey.recurringAutoSend(template.id), async () => {
			const updated = await this.take(this.recurringService.setAutoSend(account, template.id as number, autoSend));
			if (!updated) return;
			this.replaceRecurring(updated);
			this.toastOk(t(autoSend ? 'toast.recurring_auto_send_on' : 'toast.recurring_auto_send_off', { name: updated.name }));
		});
	}

	askDeleteRecurring(template: RecurringInvoice): void {
		const id = template.id;
		if (id === null) return;
		this.confirm({
			title: t('recurring.confirm_delete_title'),
			message: t('recurring.confirm_delete_message', { name: template.name }),
			confirmLabel: t('recurring.confirm_delete_title'),
			onConfirm: async () => {
				const account = this.account;
				if (!account) return;
				const done = await this.take(this.recurringService.delete(account, id).then(() => true));
				if (!done) return;
				const panel = this.recurringPanel;
				if (panel?.historyFor === id) panel.historyFor = null;
				this.toastOk(t('toast.recurring_deleted'));
				await this.loadRecurring();
			}
		});
	}

	askGenerateRecurring(template: RecurringInvoice): void {
		const id = template.id;
		if (id === null) return;
		this.confirm({
			title: t('recurring.confirm_generate_title'),
			message: t('recurring.confirm_generate_message', { name: template.name }),
			confirmLabel: t('recurring.generate'),
			onConfirm: () => this.generateRecurring(id)
		});
	}

	/** Issues the invoice now; the result (invoice number and link, or the run outcome) stays in the dialog. */
	private async generateRecurring(id: number): Promise<void> {
		const account = this.account;
		if (!account) return;
		const result = await this.take(this.recurringService.generateNow(account, id));
		if (!result) return;
		const panel = this.recurringPanel;
		if (panel) {
			panel.generated = {
				templateId: id,
				invoiceId: result.invoice?.id ?? null,
				number: result.invoice?.invoiceNumber ?? '',
				status: result.run.status,
				error: result.run.error
			};
		}
		await this.loadRecurring();
		if (result.invoice) await this.refreshAfterInvoiceWrite(result.invoice, true);
	}

	/* Editor */

	resetEditor(direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION): void {
		this.replaceEditor(new EditorState(this.blankInvoice(direction)));
		this.editorPane = 'edit';
	}

	/** Installs another editor; answers still on their way for the previous one are no longer wanted. */
	private replaceEditor(editor: EditorState): void {
		this.editor = editor;
		this.editorEpoch++;
	}

	/**
	 * Saves the draft with its attachment changes; one save at a time, held until the whole flow settles. The editor takes
	 * the saved id the moment the invoice is written, so whatever happens next a save of this draft updates that invoice.
	 * Uploads that failed stay pending on the saved invoice, which stays open; otherwise the editor starts over and the
	 * saved invoice opens in the list.
	 */
	async saveEditor(): Promise<EditorSaveResult> {
		const account = this.account;
		if (this.saving || !account) return 'skipped';
		const target = this.editor;
		target.error = null;
		// The same rule the server applies (`invoice.exchange_rate_invalid`): refused here, with the message on the field.
		const rateProblem = exchangeRateProblem(target.invoice);
		if (rateProblem) {
			target.errors.exchangeRate = t(rateProblem);
			return 'skipped';
		}
		// The server computes the U.T. subtrahend itself on save; a preview that left it out is not final, so it is not saved on top of.
		if (target.taxUnit !== 'idle') {
			target.error = t(target.taxUnit === 'failed' ? 'editor.err_tax_unit_failed' : 'editor.err_tax_unit_pending');
			return 'failed';
		}
		this.saving = true;
		try {
			return await this.runEditorSave(account, target, this.user?.id);
		} finally {
			this.saving = false;
		}
	}

	private async runEditorSave(account: AccountAccess, target: EditorState, userId: number | undefined): Promise<EditorSaveResult> {
		const editing = target.isEditing;
		let outcome;
		try {
			outcome = await this.invoiceService.save(
				account,
				$state.snapshot(target.invoice),
				$state.snapshot(target.items),
				[...target.pendingFiles],
				$state.snapshot(target.removedAttachments)
			);
		} catch (error) {
			const text = this.fail(error);
			if (text) target.error = text;
			return text ? 'failed' : 'ended';
		}
		const { invoice, problems, failedFiles, failedRemovals } = outcome;
		this.toastOk(t(editing ? 'toast.invoice_updated' : 'toast.invoice_created', { number: invoice.invoiceNumber }));
		// The world may have moved on while the write was in flight (sign-out, another account, another editor): then it is saved, nothing more.
		const sameWorld = () => this.editor === target && this.user !== null && this.user.id === userId && this.sameAccount(account);
		if (!sameWorld()) return 'ended';
		// What was stored is no longer pending; what failed stays, with the saved id. Removals that went through leave the list.
		const stillStored = target.attachments.filter(
			(attachment) => !target.removedAttachments.some((gone) => gone.id === attachment.id) || failedRemovals.some((stuck) => stuck.id === attachment.id)
		);
		const saved = this.editorFor(invoice, stillStored);
		saved.pendingFiles = failedFiles;
		saved.removedAttachments = failedRemovals;
		this.replaceEditor(saved);
		let expired = false;
		for (const problem of problems) {
			if (problem.isUnauthorized) expired = true;
			else this.toastError(errorText(problem));
		}
		if (expired) {
			// The session end wipes the editor like any sign-out; the saved invoice waits in the list for the next sign-in.
			this.report(new AppError({ kind: 'unauthorized', message: '' }));
			return 'ended';
		}
		await this.refreshAfterInvoiceWrite(invoice, !editing);
		if (!this.sameAccount(account) || this.editor !== saved) return 'ended';
		if (failedFiles.length > 0 || failedRemovals.length > 0) {
			const stored = await this.attempt(this.invoiceService.attachments(account, invoice.id as number));
			if ('value' in stored && this.editor === saved) saved.attachments = stored.value;
			return 'kept';
		}
		this.resetEditor();
		await goto(listPath(invoice.direction));
		if (invoice.id !== null) await this.openDetail(invoice.id);
		return 'saved';
	}

	/** Whether `account` is still the active one: accounts are compared by id, never by object. */
	sameAccount(account: AccountAccess): boolean {
		return sameAccountId(this.account, account);
	}

	/** Picks the client saved from the quick-add form, but only in the editor the form was opened from. */
	assignClientFromForm(form: ClientFormState, clientId: number): void {
		if (!form.fromEditor || form.editorEpoch !== this.editorEpoch || this.saving) return;
		this.editor.invoice.clientId = clientId;
	}

	/** Opens a blank editor: Cobrar (issued, the default) or Pagar (received). */
	newInvoice(direction: InvoiceDirection = DEFAULT_INVOICE_DIRECTION): void {
		if (!this.canWrite) return;
		if (this.editor.isDirty) {
			this.askDiscard(() => {
				this.resetEditor(direction);
				return goto(editorPath(direction));
			});
			return;
		}
		this.resetEditor(direction);
		void goto(editorPath(direction));
	}

	editInvoice(id: number): void {
		if (!this.canWrite) return;
		if (this.editor.isDirty && this.editor.invoice.id !== id) {
			this.askDiscard(() => this.openEditorFor(id));
			return;
		}
		if (this.editor.invoice.id === id) {
			this.detail = null;
			void goto(editorPath(this.editor.invoice.direction, id));
			return;
		}
		void this.openEditorFor(id);
	}

	private async openEditorFor(id: number): Promise<void> {
		const account = this.account;
		if (!account) return;
		const loaded = await this.loadInvoiceWithAttachments(account, id, this.editorWanted(account));
		if (loaded.status !== 'ok') return;
		this.replaceEditor(this.editorFor(loaded.invoice, loaded.attachments));
		this.detail = null;
		void goto(editorPath(loaded.invoice.direction, id));
	}

	/**
	 * Fetches the invoice and its attachments together. The answer counts only while `wanted` still holds once it arrives
	 * (a newer request, an editor changed meanwhile, another user or account make it `dropped`); a failure is reported once.
	 */
	private async loadInvoiceWithAttachments(
		account: AccountAccess,
		id: number,
		wanted: () => boolean
	): Promise<{ status: 'ok'; invoice: Invoice; attachments: Attachment[] } | { status: 'failed' } | { status: 'dropped' }> {
		const settle = <T>(work: Promise<T>) => work.then((value) => ({ value }), (error: unknown) => ({ error }));
		const [found, listed] = await Promise.all([
			settle(this.invoiceService.get(account, id)),
			settle(this.invoiceService.attachments(account, id))
		]);
		if (!wanted()) return { status: 'dropped' };
		if (!('value' in found)) {
			this.report(found.error);
			return { status: 'failed' };
		}
		let attachments: Attachment[] = [];
		if ('value' in listed) attachments = listed.value;
		else this.report(listed.error);
		if (!this.signedIn) return { status: 'dropped' };
		return { status: 'ok', invoice: found.value, attachments };
	}

	/** Starts an editor load: it supersedes the previous ones and stays wanted until the editor changes, is edited, or the user or account change. */
	private editorWanted(account: AccountAccess): () => boolean {
		const epoch = ++this.editorEpoch;
		const userId = this.user?.id;
		return () =>
			this.editorEpoch === epoch &&
			this.user !== null &&
			this.user.id === userId &&
			this.sameAccount(account) &&
			!this.editor.isDirty &&
			!this.saving;
	}

	private editorFor(invoice: Invoice, attachments: Attachment[]): EditorState {
		return new EditorState(invoice, attachments, invoice.direction === 'received' ? this.nextPaymentNumber : this.nextNumber);
	}

	/**
	 * Opens the note named by the editor's address (a reload or a pasted link); false when it cannot be read
	 * (unknown or forbidden id, network error), so the editor can say so instead of showing a blank note.
	 */
	async openEditorFromAddress(id: number): Promise<boolean> {
		const account = this.account;
		if (!account) return false;
		const loaded = await this.loadInvoiceWithAttachments(account, id, this.editorWanted(account));
		if (loaded.status === 'failed') return false;
		// An answer that is no longer wanted is not a missing note: the view has nothing to report.
		if (loaded.status === 'ok') this.replaceEditor(this.editorFor(loaded.invoice, loaded.attachments));
		return true;
	}

	/* Invoice actions */

	async openDetail(id: number): Promise<void> {
		const account = this.account;
		if (!account) return;
		const seq = ++this.detailSeq;
		const userId = this.user?.id;
		const loaded = await this.loadInvoiceWithAttachments(
			account,
			id,
			() => this.detailSeq === seq && this.user !== null && this.user.id === userId && this.sameAccount(account)
		);
		if (loaded.status === 'ok') this.detail = { invoice: loaded.invoice, attachments: loaded.attachments };
	}

	async openAttachment(attachment: Attachment): Promise<void> {
		const account = this.account;
		if (!account) return;
		await this.runOnce(pendingKey.attachmentOpen(attachment.id), () => this.take(this.invoiceService.openAttachment(account, attachment)));
	}

	/** Queues the server-rendered PDF of the invoice. */
	async downloadInvoicePdf(invoice: Invoice): Promise<void> {
		const account = this.account;
		if (invoice.id === null || !account) return;
		const prefix = invoice.direction === 'received' ? t('file.pdf_prefix_received') : t('file.pdf_prefix');
		const fileName = pdfFileName(prefix, invoice.invoiceNumber);
		const id = invoice.id;
		await this.runOnce(pendingKey.invoicePdf(id), async () => {
			const created = await this.take(this.exportService.request(account, [id], new Date(), invoice.direction, { kind: 'invoice_pdf', fileName }));
			if (created) this.reportExportRequested();
		});
	}

	/** Changes the payment status and updates every loaded copy of the invoice. */
	async setInvoiceStatus(invoiceId: number, status: InvoiceStatus): Promise<void> {
		const account = this.account;
		if (!account) return;
		await this.runOnce(pendingKey.invoiceStatus(invoiceId), async () => {
			const updated = await this.take(this.invoiceService.setStatus(account, invoiceId, status));
			if (!updated) return;
			this.applyInvoiceStatus(invoiceId, updated.status);
			// The pending and voided figures of the summary moved; the page keeps its count, totals, ids and order.
			await this.refresh(['summary']);
			this.toastOk(t('toast.status_updated', { number: updated.invoiceNumber, status: invoiceStatusLabel(updated.status, updated.direction) }));
		});
	}

	/** Flips "attach to email" on a stored attachment and refreshes the loaded copies. */
	async setAttachmentSendByEmail(attachment: Attachment, value: boolean): Promise<void> {
		const account = this.account;
		if (!account) return;
		await this.runOnce(pendingKey.attachmentSend(attachment.id), async () => {
			const updated = await this.take(this.invoiceService.setAttachmentSendByEmail(account, attachment, value));
			if (!updated) return;
			const lists = [this.detail?.attachments, this.editor?.attachments];
			for (const item of lists.flatMap((list) => list ?? [])) if (item.id === updated.id) item.sendByEmail = updated.sendByEmail;
		});
	}

	/**
	 * Asks for confirmation, listing the PDF and the flagged attachments, before emailing the invoice.
	 * With several mail senders the dialog also asks which one sends it; with one it is used directly.
	 */
	async askSendInvoiceEmail(invoice: Invoice, recipient: string, attachments: readonly Attachment[] = []): Promise<void> {
		const id = invoice.id;
		if (id === null || !this.account) return;
		// Pending while the lookups run, so a second tap does not open a second dialog.
		await this.runOnce(pendingKey.invoiceEmail(id), () => this.openSendInvoiceEmail(invoice, id, recipient, attachments));
	}

	private async openSendInvoiceEmail(invoice: Invoice, id: number, recipient: string, attachments: readonly Attachment[]): Promise<void> {
		const account = this.account;
		if (!account) return;
		if (!hasSomethingToSend(invoice, attachments)) {
			this.toastError(t('invoice_email.nothing_to_send'));
			return;
		}
		// The two lists do not depend on one another. A failed lookup falls back to the server's own choice of sender, and
		// without templates (or when unreadable) the server sends its generic text.
		const [loaded, templates] = await Promise.all([
			this.attempt(this.api.listMailSenders(accountId(account))),
			this.attempt(this.api.listMailTemplates(accountId(account)))
		]);
		if (!this.sameAccount(account)) return;
		const choice = senderChoice('value' in loaded ? loaded.value.senders : [], invoice);
		const templateOptions = templateChoice('value' in templates ? templates.value : [], invoice);
		// Only the template that is shown is rendered; another one is when it gets selected, and once.
		const subjects = $state<Record<number, string>>({});
		const requested = new Set<number>();
		const showSubject = async (templateId: number): Promise<void> => {
			const item = templateOptions.options.find((candidate) => candidate.id === templateId);
			if (!item || requested.has(templateId)) return;
			requested.add(templateId);
			const result = await this.attempt(this.api.previewMailTemplate(accountId(account), item, id));
			if (!('value' in result)) requested.delete(templateId);
			else if (this.sameAccount(account)) subjects[templateId] = result.value.subject;
		};
		if (templateOptions.templateId !== null) await showSubject(templateOptions.templateId);
		if (!this.sameAccount(account)) return;
		const summary = emailSendSummary(attachments);
		// An unconfirmed earlier attempt may have reached the client: the dialog says so and confirming sends again knowingly.
		const resend = isEmailUnconfirmed(invoice);
		const lines = [t(resend ? 'invoice_email.resend_message' : 'invoice_email.confirm_message', { number: invoice.invoiceNumber, email: recipient })];
		lines.push(...emailRecipientLines(invoice.emailCc, invoice.emailBcc, t));
		lines.push(t(invoice.attachPdf ? 'invoice_email.confirm_pdf' : 'invoice_email.confirm_no_pdf'));
		for (const file of summary.files) lines.push(`• ${file.fileName} (${fileSize(file.sizeBytes, this.locale)})`);
		if (summary.files.length > 0) lines.push(t('invoice_email.confirm_total', { size: fileSize(summary.totalBytes, this.locale) }));
		if (summary.overLimit) lines.push(t('invoice_email.confirm_too_large', { limit: fileSize(EMAIL_ATTACHMENTS_LIMIT_BYTES, this.locale) }));
		const templateId = templateOptions.templateId;
		if (templateOptions.mode === 'single' && templateId !== null && subjects[templateId]) {
			lines.push(t('invoice_email.confirm_subject', { subject: subjects[templateId] }));
		}
		let picked = $state(templateId ?? 0);
		const extraSelect: ConfirmSelect | undefined =
			templateOptions.mode === 'choose' && templateId !== null
				? {
						label: t('invoice_email.template'),
						options: templateOptions.options.map((item) => ({ value: item.id, label: item.isDefault ? t('mail_templates.option_default', { name: item.name }) : item.name })),
						get value() {
							return picked;
						},
						set value(next: number) {
							picked = next;
							void showSubject(next);
						},
						testId: 'confirm-select-template',
						get hints() {
							return Object.fromEntries(Object.entries(subjects).map(([key, subject]) => [key, t('invoice_email.confirm_subject', { subject })]));
						}
					}
				: undefined;
		const select: ConfirmSelect | undefined =
			choice.mode === 'choose' && choice.senderId !== null
				? {
						label: t('invoice_email.sender'),
						options: choice.options.map((sender) => ({ value: sender.id, label: sender.isDefault ? t('mail_senders.option_default', { name: sender.name }) : sender.name })),
						value: choice.senderId
					}
				: undefined;
		this.confirm({
			title: t(resend ? 'invoice_email.resend_title' : 'invoice_email.confirm_title'),
			message: lines.join('\n'),
			confirmLabel: t(resend ? 'invoice_email.resend' : 'invoice_email.send'),
			select,
			extraSelect,
			onConfirm: (picked, pickedTemplate) => this.sendInvoiceEmail(id, picked ?? choice.senderId ?? undefined, pickedTemplate ?? templateId ?? undefined, resend)
		});
	}

	/**
	 * Emails the invoice; on failure the server keeps the reason, so the fresh copy shows it and allows a retry. A server that
	 * answers `invoice.email_unconfirmed` to a send believed to be a first one takes the same path: the message is shown, the
	 * refetch brings the unconfirmed state, and nothing is sent again until the user confirms it there.
	 * `resend` is true only for the one send the user confirmed as a resend; it is never kept for a later send.
	 */
	private async sendInvoiceEmail(invoiceId: number, senderId?: number, mailTemplateId?: number, resend = false): Promise<void> {
		const account = this.account;
		if (!account) return;
		const sending = resend
			? this.invoiceService.sendEmail(account, invoiceId, senderId, mailTemplateId, true)
			: this.invoiceService.sendEmail(account, invoiceId, senderId, mailTemplateId);
		const sent = await this.take(sending);
		if (sent) {
			this.applyInvoiceEmail(invoiceId, sent.email);
			this.toastOk(t('invoice_email.sent_toast', { number: sent.invoiceNumber, email: sent.email.sentTo ?? '' }));
			return;
		}
		const fresh = await this.take(this.invoiceService.get(account, invoiceId));
		if (fresh) this.applyInvoiceEmail(invoiceId, fresh.email);
	}

	private applyInvoiceEmail(invoiceId: number, email: InvoiceEmail): void {
		for (const invoice of this.loadedCopies()) {
			if (invoice.id === invoiceId) invoice.email = email;
		}
	}

	/** Every copy of a note the store holds: the page, the summary's recent notes and the open detail. */
	private loadedCopies(): Invoice[] {
		const summary = this.summary;
		return [
			...this.invoiceResults,
			...(summary ? [...summary.recent, ...summary.issued.recent, ...summary.received.recent] : []),
			...(this.detail ? [this.detail.invoice] : [])
		];
	}

	/** Updates every loaded copy of the invoice with its new payment status. */
	private applyInvoiceStatus(invoiceId: number, status: InvoiceStatus): void {
		for (const invoice of this.loadedCopies()) {
			if (invoice.id === invoiceId) invoice.status = status;
		}
		this.editor.syncStatus(invoiceId, status);
	}

	/** Re-reads the status of an invoice after the server may have changed it (a bank link marked it paid). */
	async refreshInvoiceStatus(invoiceId: number): Promise<void> {
		const account = this.account;
		if (!account) return;
		const fresh = await this.take(this.invoiceService.get(account, invoiceId));
		if (!fresh) return;
		this.applyInvoiceStatus(invoiceId, fresh.status);
		await this.refresh(['summary']);
	}

	/** Queues a ZIP export of the selected invoices of the list on screen; with nothing selected only warns. */
	async exportSelectedInvoices(): Promise<void> {
		const account = this.account;
		if (!account) return;
		await this.runOnce(pendingKey.exportInvoices(), async () => {
			const created = await this.take(this.exportService.request(account, this.invoiceSelection.ids(), new Date(), this.listDirection));
			if (created) this.reportExportRequested();
		});
	}

	private reportExportRequested(): void {
		this.toastOk(t('toast.export_requested'), { href: paths.exports, label: t('invoices.view_exports') });
		this.exports.loadedAt = null;
	}

	/** Queues the notes of `direction` as CSV, named `<base>_<date>.csv`. Waits for what the request needs (see `exportAllInvoices`). */
	private async exportCsv(ids: number[], baseName: string, direction: InvoiceDirection): Promise<void> {
		const account = this.account;
		if (!account) return;
		const fileName = `${baseName}_${isoDate(new Date())}.csv`;
		const created = await this.take(this.exportService.request(account, ids, new Date(), direction, { kind: 'invoice_csv', fileName }));
		if (created) this.reportExportRequested();
	}

	/**
	 * Queues every note of `direction` as CSV. The ids are those of an unfiltered first page (the server answers the ids of
	 * the whole set with it). When the server cut them at its export limit the export would be silently incomplete, so it is
	 * refused with the same notice the list shows.
	 */
	async exportAllInvoices(direction: InvoiceDirection, baseName: string): Promise<void> {
		const account = this.account;
		if (!account) return;
		await this.runOnce(pendingKey.exportCsv(direction), async () => {
			const first = await this.take(this.invoiceService.page(account, { direction, filter: emptyFilter(), page: 1, pageSize: 1, sort: DEFAULT_INVOICE_SORT }));
			if (!first || !this.sameAccount(account)) return;
			if (first.idsTruncated) {
				this.toastError(t('invoices.ids_truncated', { max: first.idsLimit, count: first.count }));
				return;
			}
			await this.exportCsv(first.ids, baseName, direction);
		});
	}

	/** Queues the checked movements as CSV; with nothing checked only warns. */
	async exportSelectedMovements(shown: BankMovement[]): Promise<void> {
		const account = this.account;
		if (!account) return;
		const selected = new Set(this.movementSelection.ids());
		const movementIds = shown.filter((movement) => selected.has(movement.id)).map((movement) => movement.id);
		if (movementIds.length === 0) {
			this.toastError(t('banks.export_none_selected'));
			return;
		}
		const fileName = `${t('banks.export_file')}_${isoDate(new Date())}.csv`;
		await this.runOnce(pendingKey.exportMovements(), async () => {
			const created = await this.take(this.exportService.requestMovements(account, { movementIds }, fileName));
			if (created) this.reportExportRequested();
		});
	}

	/** Queues every movement matching the filter as CSV. */
	async exportAllMovements(filter: MovementFilter): Promise<void> {
		const account = this.account;
		if (!account) return;
		const fileName = `${t('banks.export_file')}_${isoDate(new Date())}.csv`;
		const created = await this.take(this.exportService.requestMovements(account, { filter }, fileName));
		if (created) this.reportExportRequested();
	}

	/* Settings, sharing, users */

	/** Applies the theme at once and syncs it to the user's own account settings; a failed sync keeps the local choice and warns. */
	async setTheme(mode: ThemeMode): Promise<void> {
		if (this.ownSettings.theme === mode || !this.session) return;
		const previous = this.ownSettings;
		const updated = { ...$state.snapshot(previous), theme: mode };
		this.ownSettings = updated;
		if (this.isOwnActive) {
			this.settings.theme = mode;
			this.settingsDraft.theme = mode;
		}
		if (this.isPureAdmin) {
			try {
				storage()?.setItem(THEME_KEY, mode);
			} catch {
				// A device preference only.
			}
			return;
		}
		const saved = await this.take(this.settingsService.save(this.session.own, updated));
		if (!saved) return;
		// The answer only confirms the choice: a later toggle made meanwhile wins.
		if (this.ownSettings.theme !== mode) return;
		this.ownSettings = saved;
		if (this.isOwnActive) {
			this.settings.theme = saved.theme;
			this.settingsDraft.theme = saved.theme;
		}
	}

	/** Stores the saved settings of the active account (and the own copy). */
	applySavedSettings(saved: AppSettings): void {
		this.settings = saved;
		this.settingsDraft = structuredClone(saved);
		if (this.isOwnActive) {
			this.ownSettings = structuredClone(saved);
			this.applyLocale(saved.locale);
		}
	}

	/** Loads who can open the account the Sharing page manages (see `sharingScope`). */
	async loadSharing(): Promise<void> {
		const account = this.account;
		const scope = this.sharingScope;
		if (this.sharingStatus !== 'ready') this.sharingStatus = 'loading';
		const grants = await this.take(this.accountService.grants(scope));
		// An answer for an account that is no longer the active one is not this page's (the switch reset its state).
		if (!account || !this.sameAccount(account) || this.sharingScope !== scope) return;
		if (grants) {
			this.sharing.grants = grants;
			this.sharingStatus = 'ready';
		} else if (this.sharingStatus !== 'ready') {
			this.sharingStatus = 'error';
		}
		await this.refreshAccounts();
	}

	async loadUsers(): Promise<void> {
		const users = await this.take(this.userService.all());
		if (users) this.users.list = users;
	}

	/** Replaces a user of the admin list with the server's copy. */
	applyListedUser(user: User): void {
		this.users.list = this.users.list.map((item) => (item.id === user.id ? user : item));
		if (this.user?.id === user.id) this.applyUser(user);
	}

	/**
	 * Changes the own password. Resolves the error text, or null once changed (the session continues; after a forced
	 * change the data the blocked start skipped is loaded now).
	 */
	async changePassword(change: PasswordChange): Promise<string | null> {
		const problem = passwordChangeProblem(change);
		if (problem) return t(`password.err_${problem}`);
		const session = this.session;
		if (!session) return null;
		const forced = this.mustChangePassword;
		try {
			const user = await this.auth.changePassword(change.current, change.next);
			if (forced) {
				const loaded = await this.auth.completeStart(session, user, this.loginLocale);
				const settings = isPureAdmin(user) ? { ...loaded, theme: storedTheme() ?? loaded.theme } : loaded;
				this.ownSettings = settings;
				this.settings = structuredClone(settings);
				this.settingsDraft = structuredClone(settings);
				this.applyLocale(settings.locale);
				this.applyUser(user);
				void this.reload();
			} else {
				this.applyUser(user);
			}
			this.toastOk(t('toast.password_changed'));
			return null;
		} catch (error) {
			return this.fail(error);
		}
	}

	/** The locale the UI is showing right now. */
	get locale(): Locale {
		return activeLocale();
	}
}

/** The server's invoice counts of a collection by id. */
function usageOf(items: { id: number | null; invoiceCount?: number }[]): Map<number, number> {
	return new Map(items.flatMap((item) => (item.id === null ? [] : [[item.id, item.invoiceCount ?? 0] as [number, number]])));
}

export { AppError };

let instance: AppStore | null = null;

/** The single application store of this tab. */
export function app(): AppStore {
	instance ??= new AppStore();
	return instance;
}
