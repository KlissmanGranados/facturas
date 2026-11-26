import { describe, expect, it } from 'vitest';
import {
	insertVariable,
	isMailTemplateValid,
	recurringTemplateChoice,
	sortTemplates,
	templateChoice,
	templateName,
	templateVariablesIn,
	unknownInDraft,
	unknownVariables,
	type MailTemplate
} from '.';

const CATALOG = ['client_name', 'invoice_number', 'invoice_date', 'invoice_month'];
const SUBJECT = '{{client_name}} Factura {{invoice_number}} : {{invoice_date}}';
const BODY = 'Hola, aquí le estoy dejando la factura de {{invoice_month}}';

const tpl = (id: number, name: string, isDefault = false): MailTemplate => ({ id, name, subject: 's', body: 'b', isDefault });

describe('templateVariablesIn', () => {
	it('finds names with optional inner spaces, once each, in order', () => {
		expect(templateVariablesIn('{{ a }} {{b}} {{a}} {{  c}}')).toEqual(['a', 'b', 'c']);
	});

	it('leaves single braces and malformed placeholders alone', () => {
		expect(templateVariablesIn('{a} {{b} {c}} {{ }} {{}}')).toEqual([]);
	});
});

describe('unknownVariables', () => {
	it('lists the names missing from the catalog', () => {
		expect(unknownVariables('{{client_name}} {{ nope }} {{nope}} {{x_1}}', CATALOG)).toEqual(['nope', 'x_1']);
	});

	it('finds no unknown name in the spec example', () => {
		expect(unknownVariables(SUBJECT, CATALOG)).toEqual([]);
		expect(unknownVariables(BODY, CATALOG)).toEqual([]);
		expect(unknownInDraft({ subject: SUBJECT, body: BODY }, CATALOG)).toEqual([]);
	});

	it('joins subject and body without repeating', () => {
		expect(unknownInDraft({ subject: '{{a}}', body: '{{a}} {{b}}' }, CATALOG)).toEqual(['a', 'b']);
	});
});

describe('insertVariable', () => {
	it('inserts at the cursor and moves it after the token', () => {
		expect(insertVariable('Hola ', 5, 5, 'client_name')).toEqual({ text: 'Hola {{client_name}}', cursor: 20 });
		expect(insertVariable('ab', 1, 1, 'x')).toEqual({ text: 'a{{x}}b', cursor: 6 });
	});

	it('replaces the selection', () => {
		expect(insertVariable('Hola XXX!', 5, 8, 'a')).toEqual({ text: 'Hola {{a}}!', cursor: 10 });
	});

	it('clamps out-of-range positions', () => {
		expect(insertVariable('ab', 99, 120, 'x').text).toBe('ab{{x}}');
	});
});

describe('templates choice', () => {
	it('sorts the default first, then by name, without mutating', () => {
		const input = [tpl(2, 'Zeta'), tpl(1, 'Beta', true), tpl(3, 'Alfa')];
		expect(sortTemplates(input).map((item) => item.id)).toEqual([1, 3, 2]);
		expect(input[0].id).toBe(2);
	});

	it('uses the generic text without templates', () => {
		expect(templateChoice([], { emailTemplateId: null })).toMatchObject({ mode: 'none', templateId: null });
	});

	it('uses the only template directly', () => {
		expect(templateChoice([tpl(4, 'Solo', true)], { emailTemplateId: 9 })).toMatchObject({ mode: 'single', templateId: 4 });
	});

	it('asks with several, preselecting the invoice template, else the default', () => {
		const list = [tpl(1, 'A', true), tpl(2, 'B')];
		expect(templateChoice(list, { emailTemplateId: 2 })).toMatchObject({ mode: 'choose', templateId: 2 });
		expect(templateChoice(list, { emailTemplateId: null })).toMatchObject({ mode: 'choose', templateId: 1 });
		expect(templateChoice(list, { emailTemplateId: 99 })).toMatchObject({ mode: 'choose', templateId: 1 });
	});
});

describe('recurringTemplateChoice', () => {
	it('shows the select only with 2+ templates and names the default', () => {
		expect(recurringTemplateChoice([]).visible).toBe(false);
		expect(recurringTemplateChoice([tpl(1, 'A', true)]).visible).toBe(false);
		const two = recurringTemplateChoice([tpl(2, 'B'), tpl(1, 'A', true)]);
		expect(two).toMatchObject({ visible: true, defaultName: 'A' });
		expect(two.options.map((item) => item.id)).toEqual([1, 2]);
	});
});

describe('templateName / isMailTemplateValid', () => {
	it('resolves names', () => {
		expect(templateName([tpl(1, 'A')], 1)).toBe('A');
		expect(templateName([tpl(1, 'A')], 2)).toBeNull();
		expect(templateName([tpl(1, 'A')], null)).toBeNull();
	});

	it('needs a name, a subject and only known variables', () => {
		const ok = { name: 'Mensual', subject: SUBJECT, body: BODY };
		expect(isMailTemplateValid(ok, CATALOG)).toBe(true);
		expect(isMailTemplateValid({ ...ok, name: '  ' }, CATALOG)).toBe(false);
		expect(isMailTemplateValid({ ...ok, subject: '' }, CATALOG)).toBe(false);
		expect(isMailTemplateValid({ ...ok, body: '{{zzz}}' }, CATALOG)).toBe(false);
	});
});
