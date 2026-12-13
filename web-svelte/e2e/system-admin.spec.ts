import { expect, test, type Page, type Route } from '@playwright/test';
import * as data from './fixtures/data';
import { mockApi } from './fixtures/session';

const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
const error = (route: Route, status: number, code: string, message: string) => json(route, { error: { code, message } }, status);
const noOverflow = () => document.documentElement.scrollWidth <= window.innerWidth;
const SESSION = { token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z' };

/** Signs in as `user` through the stored session (`/me` answers it). */
async function as(page: Page, user: object, accounts?: unknown[]) {
	await mockApi(page);
	await page.route('**/api/v1/me', (route) => (route.request().method() === 'GET' ? json(route, user) : route.fallback()));
	if (accounts) await page.route('**/api/v1/accounts', (route) => json(route, accounts));
}

/** Opens the account controls: the "More" sheet on phones, the account menu on desktop. */
const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 900;

async function openAccountControls(page: Page) {
	if (isPhone(page)) await page.getByRole('button', { name: 'Más', exact: true }).click();
	else await page.locator('button.account-trigger').click();
}

/** Goes to Compartir with in-app navigation (a reload would return to the own account). */
async function openSharing(page: Page) {
	if (isPhone(page)) {
		const sheet = page.getByRole('dialog', { name: 'Más opciones' });
		// Switching accounts leaves the sheet open.
		if (!(await sheet.isVisible())) await page.getByRole('button', { name: 'Más', exact: true }).click();
		await sheet.getByRole('link', { name: 'Compartir' }).click();
	} else {
		await mainNav(page).getByRole('link', { name: 'Compartir' }).click();
	}
}

async function switchTo(page: Page, label: string) {
	await openAccountControls(page);
	await page.getByTestId('account-switcher').selectOption({ label });
}

/** A label with its optional required marker, matched whole (so «Contraseña» is not «Contraseña actual»). */
const L = (text: string) => new RegExp(`^${text}\\s*\\*?$`);

const mainNav = (page: Page) => page.getByRole('navigation', { name: /principal/i }).first();

test.describe('first-run setup', () => {
	test('creates the administrator with the token and signs in', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await page.route('**/api/v1/setup/status', (route) => json(route, { needs_setup: true }));
		const attempts: unknown[] = [];
		await page.route('**/api/v1/setup/admin', (route) => {
			attempts.push(route.request().postDataJSON());
			return attempts.length === 1 ? error(route, 403, 'setup.token_invalid', 'El token de instalación no es válido') : json(route, data.PURE_ADMIN, 201);
		});
		await page.route('**/api/v1/auth/login', (route) => json(route, { ...SESSION, user: data.PURE_ADMIN }));
		await page.route('**/api/v1/me', (route) => json(route, data.PURE_ADMIN));
		await page.route('**/api/v1/accounts', (route) => json(route, []));

		await page.goto('/');
		await expect(page).toHaveURL(/\/setup$/);
		const form = page.getByTestId('setup-form');
		await expect(form.getByRole('heading', { name: 'Crear el administrador' })).toBeVisible();
		await expect(form.getByText(/log del backend/)).toBeVisible();

		await form.getByLabel('Token de instalación').fill('token-secreto');
		await form.getByLabel(L('Usuario')).fill('root');
		await form.getByLabel('Nombre').fill('Root');
		await form.getByLabel(L('Contraseña')).fill('clave-segura-1');
		await form.getByLabel('Confirma la nueva contraseña').fill('otra-clave');
		await form.getByRole('button', { name: 'Crear administrador' }).click();
		await expect(form.getByText('Las contraseñas no coinciden.')).toBeVisible();
		expect(attempts).toHaveLength(0);

		await form.getByLabel('Confirma la nueva contraseña').fill('clave-segura-1');
		await form.getByRole('button', { name: 'Crear administrador' }).click();
		await expect(form.getByRole('alert')).toHaveText('El token de instalación no es válido');
		await expect(page).toHaveURL(/\/setup$/);

		await form.getByRole('button', { name: 'Crear administrador' }).click();
		await expect(page).toHaveURL(/\/users$/);
		expect(attempts[1]).toEqual({ token: 'token-secreto', username: 'root', display_name: 'Root', password: 'clave-segura-1' });
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('/setup goes to the login once an administrator exists', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await page.goto('/setup');
		await expect(page).toHaveURL(/\/login$/);
	});
});

test.describe('contexts', () => {
	test('a pure administrator only sees Administration', async ({ page }) => {
		await as(page, data.PURE_ADMIN, []);
		const requests: string[] = [];
		page.on('request', (request) => requests.push(new URL(request.url()).pathname));
		await page.goto('/');
		await expect(page).toHaveURL(/\/users$/);
		const nav = mainNav(page);
		await expect(nav.getByRole('link', { name: 'Usuarios' })).toBeVisible();
		await expect(nav.getByRole('link', { name: 'Correo del sistema' })).toBeVisible();
		for (const business of ['Inicio', 'Notas', 'Bancos']) await expect(nav.getByRole('link', { name: business, exact: true })).toHaveCount(0);
		// Business routes bounce back to the Administration home.
		await page.goto('/invoices');
		await expect(page).toHaveURL(/\/users$/);
		await page.goto('/sharing');
		await expect(page).toHaveURL(/\/users$/);
		expect(requests.filter((path) => /\/accounts\/\d+\//.test(path))).toEqual([]);
		await openAccountControls(page);
		await expect(page.getByTestId('context-admin-only')).toHaveText('Administración');
		await expect(page.getByTestId('account-switcher')).toHaveCount(0);
	});

	test('the admin menu lists exactly the system pages', async ({ page }) => {
		await as(page, data.PURE_ADMIN, []);
		await page.goto('/users');
		const labels = ['Usuarios', 'Respaldos', 'Sincronización bancaria', 'Unidad tributaria', 'Correo del sistema'];
		if (isPhone(page)) {
			await page.getByRole('button', { name: 'Más', exact: true }).click();
			const sheet = page.getByRole('dialog', { name: 'Más opciones' });
			for (const label of labels) await expect(sheet.getByRole('link', { name: label })).toBeVisible();
			for (const business of ['Clientes', 'Impuestos', 'Compartir', 'Exportaciones']) await expect(sheet.getByRole('link', { name: business })).toHaveCount(0);
		} else {
			for (const label of labels) await expect(mainNav(page).getByRole('link', { name: label })).toBeVisible();
			for (const business of ['Inicio', 'Notas', 'Bancos', 'Exportaciones']) await expect(mainNav(page).getByRole('link', { name: business, exact: true })).toHaveCount(0);
		}
	});

	test('an admin-granted user switches between their account and Administration, and the choice is remembered', async ({ page }) => {
		await as(page, data.USER);
		await page.goto('/');
		await expect(page).toHaveURL(/\/$/);
		await expect(mainNav(page).getByRole('link', { name: 'Usuarios' })).toHaveCount(0);

		await switchTo(page, 'Administración');
		await expect(page).toHaveURL(/\/users$/);
		await expect(mainNav(page).getByRole('link', { name: 'Correo del sistema' })).toBeVisible();
		expect(await page.evaluate(() => localStorage.getItem('facturas.context'))).toBe('admin');

		// A reload keeps Administration, and business routes bounce back.
		await page.reload();
		await expect(page).toHaveURL(/\/users$/);
		await page.goto('/clients');
		await expect(page).toHaveURL(/\/users$/);

		await switchTo(page, 'Mi cuenta');
		await expect(page).toHaveURL(/\/$/);
		await expect(mainNav(page).getByRole('link', { name: 'Usuarios' })).toHaveCount(0);
		expect(await page.evaluate(() => localStorage.getItem('facturas.context'))).toBe('business');
	});

	test('opening an admin page from the account switches to Administration', async ({ page }) => {
		await as(page, data.USER);
		await page.goto('/backups');
		await expect(page).toHaveURL(/\/backups$/);
		await expect(mainNav(page).getByRole('link', { name: 'Usuarios' })).toBeVisible();
	});

	test('a normal user has no Administration option and sees the notice on admin pages', async ({ page }) => {
		await as(page, data.PLAIN_USER);
		await page.goto('/users');
		await expect(page.getByText('No tienes permiso para ver esta sección')).toBeVisible();
		await page.goto('/');
		await openAccountControls(page);
		await expect(page.getByTestId('account-switcher').getByRole('option', { name: 'Administración' })).toHaveCount(0);
	});

	test('tax unit management lives in Administration; accounts only read the history', async ({ page }) => {
		await as(page, data.USER);
		await page.goto('/tax-units');
		await expect(page.getByTestId('tax-unit-current')).toBeVisible();
		await expect(page.getByRole('button', { name: /Agregar|Registrar/ })).toHaveCount(0);
		await switchTo(page, 'Administración');
		await page.goto('/tax-units');
		await expect(page.getByTestId('tax-unit-current')).toBeVisible();
		expect(await page.evaluate(noOverflow)).toBe(true);
	});
});

test.describe('users administration', () => {
	async function mockUsers(page: Page) {
		const users = structuredClone(data.USERS) as Record<string, unknown>[];
		const calls: { path: string; body: unknown }[] = [];
		await page.route('**/api/v1/users', (route) => (route.request().method() === 'GET' ? json(route, users) : route.fallback()));
		await page.route('**/api/v1/users/*/*', (route) => {
			const request = route.request();
			const [, , id, action] = new URL(request.url()).pathname.replace('/api/v1', '').split('/');
			const body = request.postDataJSON();
			calls.push({ path: `${id}/${action}`, body });
			const user = users.find((item) => String(item.id) === id)!;
			if (action === 'admin' && body.granted === false && user.username === 'ultimo') return error(route, 409, 'users.last_admin', 'Debe quedar al menos un administrador');
			if (action === 'status') user.disabled = body.disabled;
			if (action === 'password') user.must_change_password = true;
			if (action === 'admin') {
				user.admin_granted = body.granted;
				user.can_admin = body.granted;
			}
			return json(route, user);
		});
		return { users, calls };
	}

	const rowOf = (page: Page, text: string) => page.locator('tr, li.item').filter({ hasText: text }).first();

	test('shows status badges and hides the actions on yourself and the admin toggle on a pure admin', async ({ page }) => {
		await as(page, data.USER);
		await mockUsers(page);
		await page.goto('/users');
		await expect(page.getByTestId('user-status')).toHaveCount(4);
		await expect(rowOf(page, 'lector.con')).toContainText('Activo');
		await expect(rowOf(page, 'inactivo')).toContainText('Desactivado');
		await expect(rowOf(page, 'root')).toContainText('Administrador');
		await expect(rowOf(page, data.USER.username)).toContainText('Usuario + administración');
		// Nothing to do on yourself: 3 rows have actions, and the pure admin has no admin toggle.
		await expect(page.getByTestId('user-toggle-disabled')).toHaveCount(3);
		await expect(page.getByTestId('user-set-password')).toHaveCount(3);
		await expect(page.getByTestId('user-toggle-admin')).toHaveCount(2);
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('deactivates (confirming) and reactivates a user', async ({ page }) => {
		await as(page, data.USER);
		const { calls } = await mockUsers(page);
		await page.goto('/users');
		await rowOf(page, 'lector.con').getByTestId('user-toggle-disabled').click();
		const dialog = page.getByRole('alertdialog');
		await expect(dialog).toContainText('cerrará sesión ahora');
		await dialog.getByRole('button', { name: 'Desactivar' }).click();
		await expect(rowOf(page, 'lector.con')).toContainText('Desactivado');
		expect(calls[0]).toEqual({ path: '2/status', body: { disabled: true } });
		await rowOf(page, 'inactivo').getByTestId('user-toggle-disabled').click();
		await expect(rowOf(page, 'inactivo')).toContainText('Activo');
		expect(calls[1]).toEqual({ path: '3/status', body: { disabled: false } });
	});

	test('sets a password with confirmation and flags the user', async ({ page }) => {
		await as(page, data.USER);
		const { calls } = await mockUsers(page);
		await page.goto('/users');
		await rowOf(page, 'lector.con').getByTestId('user-set-password').click();
		const dialog = page.getByRole('dialog');
		await dialog.getByLabel(L('Nueva contraseña')).fill('temporal-123');
		await dialog.getByLabel('Confirma la nueva contraseña').fill('distinta-123');
		await dialog.getByRole('button', { name: 'Asignar contraseña' }).click();
		await expect(dialog.getByText('Las contraseñas no coinciden.')).toBeVisible();
		expect(calls).toHaveLength(0);
		await dialog.getByLabel('Confirma la nueva contraseña').fill('temporal-123');
		await dialog.getByRole('button', { name: 'Asignar contraseña' }).click();
		await expect(dialog).toHaveCount(0);
		expect(calls[0]).toEqual({ path: '2/password', body: { password: 'temporal-123' } });
		await expect(rowOf(page, 'lector.con').getByTestId('user-must-change')).toBeVisible();
	});

	test('grants and revokes administration with confirmation, and shows the last-admin error', async ({ page }) => {
		await as(page, data.USER);
		const { users, calls } = await mockUsers(page);
		users.push({ ...data.USERS[1], id: 5, username: 'ultimo', display_name: 'Ultimo', admin_granted: true, can_admin: true });
		await page.goto('/users');
		await rowOf(page, 'lector.con').getByTestId('user-toggle-admin').click();
		await page.getByRole('alertdialog').getByRole('button', { name: 'Dar administración' }).click();
		await expect(rowOf(page, 'lector.con')).toContainText('Usuario + administración');
		expect(calls[0]).toEqual({ path: '2/admin', body: { granted: true } });
		await rowOf(page, 'lector.con').getByTestId('user-toggle-admin').click();
		await page.getByRole('alertdialog').getByRole('button', { name: 'Quitar administración' }).click();
		await expect(rowOf(page, 'lector.con')).not.toContainText('Usuario + administración');

		await page.reload();
		await rowOf(page, 'ultimo').getByTestId('user-toggle-admin').click();
		await page.getByRole('alertdialog').getByRole('button', { name: 'Quitar administración' }).click();
		await expect(page.getByText('Debe quedar al menos un administrador')).toBeVisible();
		await expect(rowOf(page, 'ultimo')).toContainText('Usuario + administración');
	});
});

test.describe('password', () => {
	const MUST_CHANGE = { ...data.PLAIN_USER, must_change_password: true };

	test('a forced change blocks the whole app until it is done', async ({ page }) => {
		await as(page, MUST_CHANGE);
		let body: unknown = null;
		await page.route('**/api/v1/me/password', (route) => {
			body = route.request().postDataJSON();
			return json(route, data.PLAIN_USER);
		});
		await page.goto('/');
		const screen = page.getByTestId('forced-password');
		await expect(screen.getByRole('heading', { name: 'Cambia tu contraseña' })).toBeVisible();
		await expect(page.getByRole('navigation')).toHaveCount(0);
		await page.goto('/clients');
		await expect(screen).toBeVisible();
		await expect(page.getByRole('navigation')).toHaveCount(0);

		await screen.getByLabel('Contraseña actual').fill('temporal-123');
		await screen.getByLabel(L('Nueva contraseña')).fill('corta');
		await screen.getByLabel('Confirma la nueva contraseña').fill('corta');
		await screen.getByRole('button', { name: 'Cambiar contraseña' }).click();
		await expect(screen.getByText('La contraseña debe tener al menos 8 caracteres.')).toBeVisible();
		expect(body).toBeNull();

		await screen.getByLabel(L('Nueva contraseña')).fill('definitiva-456');
		await screen.getByLabel('Confirma la nueva contraseña').fill('definitiva-456');
		await screen.getByRole('button', { name: 'Cambiar contraseña' }).click();
		await expect(screen).toHaveCount(0);
		expect(body).toEqual({ current_password: 'temporal-123', new_password: 'definitiva-456' });
		await expect(mainNav(page)).toBeVisible();
	});

	test('shows the server message when the current password is wrong', async ({ page }) => {
		await as(page, MUST_CHANGE);
		await page.route('**/api/v1/me/password', (route) => error(route, 422, 'users.current_password_invalid', 'La contraseña actual no es correcta'));
		await page.goto('/');
		const screen = page.getByTestId('forced-password');
		await screen.getByLabel('Contraseña actual').fill('mala-clave-1');
		await screen.getByLabel(L('Nueva contraseña')).fill('definitiva-456');
		await screen.getByLabel('Confirma la nueva contraseña').fill('definitiva-456');
		await screen.getByRole('button', { name: 'Cambiar contraseña' }).click();
		await expect(screen.getByRole('alert')).toHaveText('La contraseña actual no es correcta');
		await expect(screen).toBeVisible();
	});

	test('a 403 password_change_required from any call routes to the blocking screen', async ({ page }) => {
		await as(page, data.PLAIN_USER);
		await page.route('**/api/v1/accounts/1/clients', (route) => error(route, 403, 'auth.password_change_required', 'Debes cambiar tu contraseña'));
		await page.goto('/clients');
		await expect(page.getByTestId('forced-password')).toBeVisible();
	});

	test('Settings > Security changes the own password for everyone', async ({ page }) => {
		await as(page, data.PLAIN_USER);
		let body: unknown = null;
		await page.route('**/api/v1/me/password', (route) => {
			body = route.request().postDataJSON();
			return json(route, data.PLAIN_USER);
		});
		await page.goto('/settings#security');
		await page.getByTestId('password-change-open').click();
		const form = page.getByTestId('password-form');
		await form.getByLabel('Contraseña actual').fill('vieja-clave-1');
		await form.getByLabel(L('Nueva contraseña')).fill('nueva-clave-2');
		await form.getByLabel('Confirma la nueva contraseña').fill('nueva-clave-2');
		await form.getByRole('button', { name: 'Cambiar contraseña' }).click();
		await expect(page.getByText('Contraseña cambiada')).toBeVisible();
		expect(body).toEqual({ current_password: 'vieja-clave-1', new_password: 'nueva-clave-2' });
	});

	test('a pure administrator reaches their security under Administration', async ({ page }) => {
		await as(page, data.PURE_ADMIN, []);
		await page.goto('/settings');
		await expect(page).toHaveURL(/\/settings$/);
		await expect(page.getByTestId('password-change-open')).toBeVisible();
		await expect(page.getByText('Datos del emisor')).toHaveCount(0);
	});

	test('a disabled account shows the server message at login', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await page.route('**/api/v1/auth/login', (route) => error(route, 403, 'auth.account_disabled', 'Tu cuenta está desactivada'));
		await page.goto('/login');
		await page.getByLabel('Usuario').fill('inactivo');
		await page.getByLabel(L('Contraseña')).fill('lo-que-sea-1');
		await page.locator('button[type=submit]').click();
		await expect(page.getByRole('alert')).toHaveText('Tu cuenta está desactivada');
	});
});

test.describe('sharing levels', () => {
	test('shares with Full and changes the level of a grant', async ({ page }) => {
		await as(page, data.PLAIN_USER);
		const grants = structuredClone(data.GRANTS) as Record<string, unknown>[];
		const calls: { method: string; path: string; body: unknown }[] = [];
		await page.route('**/api/v1/me/grants**', (route) => {
			const request = route.request();
			const path = new URL(request.url()).pathname.replace('/api/v1', '');
			if (request.method() === 'GET') return json(route, grants);
			const body = request.postDataJSON();
			calls.push({ method: request.method(), path, body });
			if (request.method() === 'POST') {
				const grant = { reader: { id: 4, username: body.username, display_name: 'Nuevo' }, level: body.level, created_at: '2026-01-01T00:00:00Z' };
				grants.push(grant);
				return json(route, grant, 201);
			}
			const found = grants.find((item) => String((item.reader as { id: number }).id) === path.split('/').pop())!;
			found.level = body.level;
			return json(route, found);
		});
		await page.goto('/sharing');
		await expect(page.getByTestId('grant-level')).toHaveCount(1);
		await expect(page.getByTestId('sharing-level')).toHaveValue('read');
		await page.getByLabel(L('Usuario')).fill('nuevo');
		await page.getByTestId('sharing-level').selectOption({ label: 'Total' });
		await page.getByRole('button', { name: 'Dar acceso' }).click();
		await expect(page.getByTestId('grant-level')).toHaveCount(2);
		expect(calls[0]).toEqual({ method: 'POST', path: '/me/grants', body: { username: 'nuevo', level: 'full' } });
		await expect(page.getByTestId('grant-level').nth(1)).toHaveValue('full');

		await page.getByTestId('grant-level').first().selectOption({ label: 'Total' });
		await expect(page.getByText(/ahora tiene acceso Total/)).toBeVisible();
		expect(calls[1]).toEqual({ method: 'PUT', path: '/me/grants/2', body: { level: 'full' } });
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	const OWNER = { owner: { id: 1, username: 'admin', display_name: data.USER.display_name }, permission: 'owner' };
	const shared = (permission: string) => ({ owner: { id: 2, username: 'duena', display_name: 'Dueña de la Cuenta' }, permission });

	test('a full grantee works like the owner and manages the sharing of that account', async ({ page }) => {
		await as(page, data.PLAIN_USER, [OWNER, shared('full')]);
		const scoped: string[] = [];
		await page.route('**/api/v1/accounts/2/grants', (route) => {
			scoped.push(route.request().method());
			return json(route, [{ reader: { id: 7, username: 'contador', display_name: 'Contador' }, level: 'read', created_at: '2026-01-01T00:00:00Z' }]);
		});
		await page.goto('/');
		await switchTo(page, 'Dueña de la Cuenta (@duena) · acceso total');
		await expect(page.getByRole('button', { name: 'Nueva', exact: true }).first()).toBeVisible();
		await expect(page.getByText('Solo lectura · cuenta compartida')).toHaveCount(0);
		await openSharing(page);
		await expect(page.getByRole('heading', { name: 'Dar acceso a la cuenta de Dueña de la Cuenta' })).toBeVisible();
		await expect(page.getByText('contador', { exact: true })).toBeVisible();
		expect(scoped).toContain('GET');
	});

	test('a read-only grantee keeps the write actions hidden and manages only their own sharing', async ({ page }) => {
		await as(page, data.PLAIN_USER, [OWNER, shared('read')]);
		let scopedCalls = 0;
		await page.route('**/api/v1/accounts/2/grants', (route) => {
			scopedCalls += 1;
			return json(route, []);
		});
		await page.goto('/');
		await switchTo(page, 'Dueña de la Cuenta (@duena) · solo lectura');
		await expect(page.getByRole('button', { name: 'Nueva', exact: true })).toHaveCount(0);
		await openSharing(page);
		await expect(page.getByRole('heading', { name: 'Dar acceso a tu cuenta' })).toBeVisible();
		expect(scopedCalls).toBe(0);
	});
});

test.describe('system mail', () => {
	test('saves keeping the stored password, and clears it on request', async ({ page }) => {
		await as(page, data.USER);
		const saves: Record<string, unknown>[] = [];
		await page.route('**/api/v1/admin/mail/settings', (route) => {
			if (route.request().method() === 'GET') return json(route, data.SYSTEM_MAIL);
			const body = route.request().postDataJSON();
			saves.push(body);
			return json(route, { ...data.SYSTEM_MAIL, host: body.host, password_set: body.clear_password ? false : data.SYSTEM_MAIL.password_set, updated_at: '2026-03-04T12:00:00Z' });
		});
		await page.goto('/system-mail');
		await expect(page.getByRole('heading', { name: 'Servidor de correo saliente' })).toBeVisible();
		await expect(page.getByLabel('Servidor SMTP')).toHaveValue('smtp.sistema.example.com');
		await expect(page.locator('#system-mail-password')).toHaveAttribute('placeholder', '••••• (guardada)');
		await expect(page.getByTestId('system-mail-updated')).toContainText('2026');
		await expect(page.getByRole('button', { name: 'Guardar correo saliente' })).toBeDisabled();

		await page.getByLabel('Servidor SMTP').fill('smtp.nuevo.example.com');
		await page.getByRole('button', { name: 'Guardar correo saliente' }).click();
		await expect(page.getByText('Correo del sistema guardado')).toBeVisible();
		expect(saves[0]).toMatchObject({ host: 'smtp.nuevo.example.com', port: 587, tls: 'starttls', username: 'sistema@example.com', clear_password: false, from_email: 'no-responder@example.com', enabled: true });
		expect('password' in saves[0]).toBe(false);

		await page.getByTestId('system-mail-clear-password').check();
		await page.getByTestId('system-mail-enabled').uncheck();
		await page.getByRole('button', { name: 'Guardar correo saliente' }).click();
		await expect(page.getByTestId('system-mail-clear-password')).toHaveCount(0);
		expect(saves[1]).toMatchObject({ clear_password: true, enabled: false });
		expect('password' in saves[1]).toBe(false);
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('sends a test with the form values without saving', async ({ page }) => {
		await as(page, data.USER);
		let tested: Record<string, unknown> | null = null;
		let saved = false;
		await page.route('**/api/v1/admin/mail/settings', (route) => {
			if (route.request().method() === 'PUT') saved = true;
			return json(route, data.SYSTEM_MAIL);
		});
		await page.route('**/api/v1/admin/mail/test', (route) => {
			tested = route.request().postDataJSON();
			return route.fulfill({ status: 204 });
		});
		await page.goto('/system-mail');
		await page.getByLabel('Servidor SMTP').fill('smtp.prueba.example.com');
		await page.locator('#system-mail-password').fill('clave-smtp');
		await page.getByTestId('system-mail-test-open').click();
		const dialog = page.getByRole('dialog');
		await dialog.getByLabel('Enviar la prueba a').fill('no-es-un-correo');
		await dialog.getByRole('button', { name: 'Enviar correo de prueba' }).click();
		await expect(dialog.getByText('Escribe un correo válido.')).toBeVisible();
		await dialog.getByLabel('Enviar la prueba a').fill('destino@example.com');
		await dialog.getByRole('button', { name: 'Enviar correo de prueba' }).click();
		await expect(page.getByText('Correo de prueba enviado a destino@example.com')).toBeVisible();
		expect(tested).toMatchObject({ to: 'destino@example.com', settings: { host: 'smtp.prueba.example.com', password: 'clave-smtp', from_email: 'no-responder@example.com' } });
		expect(saved).toBe(false);
	});

	test('shows the server message when the test fails', async ({ page }) => {
		await as(page, data.USER);
		await page.route('**/api/v1/admin/mail/test', (route) => error(route, 503, 'smtp.test_failed', 'No se pudo conectar con el servidor'));
		await page.goto('/system-mail');
		await page.getByTestId('system-mail-test-open').click();
		const dialog = page.getByRole('dialog');
		await dialog.getByLabel('Enviar la prueba a').fill('destino@example.com');
		await dialog.getByRole('button', { name: 'Enviar correo de prueba' }).click();
		await expect(dialog.getByRole('alert')).toHaveText('No se pudo conectar con el servidor');
	});
});
