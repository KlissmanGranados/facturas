import { describe, expect, it } from 'vitest';
import {
	emptyMailSenderDraft,
	isMailSenderValid,
	sameMailSender,
	hasMailSenderName,
	senderBadges,
	senderChoice,
	senderIdentity,
	senderName,
	sortSenders,
	templateSenderChoice,
	emptySmtp,
	type MailSender
} from '.';

const sender = (id: number, name: string, extra: Partial<MailSender> = {}): MailSender => ({
	...emptySmtp(),
	id,
	name,
	isDefault: false,
	fromEmail: `${name.toLowerCase()}@example.com`,
	enabled: true,
	...extra
});

const principal = sender(1, 'Principal', { isDefault: true });
const ventas = sender(2, 'Ventas');
const alpha = sender(3, 'Alfa');

describe('sortSenders', () => {
	it('puts the default first and the rest by name', () => {
		expect(sortSenders([ventas, alpha, principal]).map((item) => item.id)).toEqual([1, 3, 2]);
	});

	it('does not mutate the input', () => {
		const input = [ventas, principal];
		sortSenders(input);
		expect(input[0]).toBe(ventas);
	});
});

describe('senderChoice (manual send, S2)', () => {
	it('uses the server fallback when the account has no senders', () => {
		expect(senderChoice([], { emailSenderId: null })).toEqual({ mode: 'none', senderId: null, options: [] });
	});

	it('uses the only sender directly, without a selector', () => {
		const choice = senderChoice([ventas], { emailSenderId: null });
		expect([choice.mode, choice.senderId]).toEqual(['single', 2]);
	});

	it('preselects the template sender when there are several', () => {
		const choice = senderChoice([principal, ventas], { emailSenderId: 2 });
		expect([choice.mode, choice.senderId]).toEqual(['choose', 2]);
		expect(choice.options.map((item) => item.id)).toEqual([1, 2]);
	});

	it('preselects the default when the invoice has no template sender', () => {
		expect(senderChoice([ventas, principal], { emailSenderId: null }).senderId).toBe(1);
	});

	it('falls back to the default when the template sender no longer exists', () => {
		expect(senderChoice([principal, ventas], { emailSenderId: 99 }).senderId).toBe(1);
	});
});

describe('templateSenderChoice', () => {
	it('is hidden with 0 or 1 senders', () => {
		expect(templateSenderChoice([]).visible).toBe(false);
		expect(templateSenderChoice([principal]).visible).toBe(false);
	});

	it('lists every sender and names the default with 2 or more', () => {
		const choice = templateSenderChoice([ventas, principal]);
		expect(choice.visible).toBe(true);
		expect(choice.defaultName).toBe('Principal');
		expect(choice.options.map((item) => item.id)).toEqual([1, 2]);
	});
});

describe('senderBadges', () => {
	it('flags default, reconnect required and disabled', () => {
		expect(senderBadges(principal)).toEqual(['default']);
		expect(senderBadges(sender(4, 'X', { enabled: false, oauthStatus: 'reconnect_required' }))).toEqual(['reconnect_required', 'disabled']);
		expect(senderBadges(sender(5, 'Y', { isDefault: true, enabled: false }))).toEqual(['default', 'disabled']);
		expect(senderBadges(ventas)).toEqual([]);
	});
});

describe('senderIdentity', () => {
	it('shows the connected mailbox for Microsoft and the from address otherwise', () => {
		expect(senderIdentity(sender(6, 'M', { authMethod: 'microsoft', oauthEmail: 'me@outlook.com' }))).toEqual({ kind: 'connected', email: 'me@outlook.com' });
		expect(senderIdentity(ventas)).toEqual({ kind: 'from', email: 'ventas@example.com' });
		expect(senderIdentity(sender(7, 'N', { authMethod: 'microsoft', oauthEmail: null, fromEmail: '' }))).toEqual({ kind: 'from', email: '' });
	});
});

describe('senderName / draft', () => {
	it('finds a sender name by id', () => {
		expect(senderName([principal, ventas], 2)).toBe('Ventas');
		expect(senderName([principal], null)).toBeNull();
		expect(senderName([principal], 9)).toBeNull();
	});

	it('starts an empty draft with a blank name', () => {
		expect(emptyMailSenderDraft().name).toBe('');
	});
});

describe('draft validation', () => {
	const draft = { ...emptyMailSenderDraft(), name: 'Ventas', host: 'smtp.example.com', fromEmail: 'v@example.com' };

	it('requires a name besides the SMTP rules', () => {
		expect(isMailSenderValid(draft)).toBe(true);
		expect(isMailSenderValid({ ...draft, name: '   ' })).toBe(false);
		expect(isMailSenderValid({ ...draft, host: '' })).toBe(false);
		expect(hasMailSenderName({ name: ' x ' })).toBe(true);
		expect(hasMailSenderName({ name: ' ' })).toBe(false);
	});

	it('compares the name too', () => {
		expect(sameMailSender(draft, { ...draft })).toBe(true);
		expect(sameMailSender(draft, { ...draft, name: 'Otro' })).toBe(false);
		expect(sameMailSender(draft, { ...draft, fromName: 'Otro' })).toBe(false);
	});
});
