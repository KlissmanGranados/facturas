import { expect, test, type Page, type Route } from '@playwright/test';
import { mockApi } from './fixtures/session';
import * as data from './fixtures/data';

const noOverflow = () => document.documentElement.scrollWidth <= window.innerWidth;
const mobile = (page: Page) => (page.viewportSize()?.width ?? 0) < 768;
const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
const method = (route: Route, name: string) => route.request().method() === name;

const RUNNING = { id: 'cycle-4', trigger: 'manual', triggered_by: 1, status: 'running', created_at: '2026-11-27T10:00:00Z', started_at: '2026-11-27T10:00:01Z', finished_at: null, runs_total: 4, runs_succeeded: 1, runs_failed: 1 };

test.describe('admin view', () => {
	test('shows the schedule and the cycle history without horizontal overflow', async ({ page }) => {
		await mockApi(page);
		await page.goto('/bank-sync');
		await expect(page.getByRole('heading', { name: 'Sincronización bancaria', level: 1 })).toBeVisible();
		await expect(page.getByLabel('Días a consultar (1-31)')).toHaveValue('5');
		await expect(page.getByLabel('Reintentos (0-5)')).toHaveValue('1');
		await expect(page.getByLabel('Espera entre reintentos, en minutos (1-1440)')).toHaveValue('10');
		await expect(page.getByLabel('Suspender tras N fallos seguidos (0-20)')).toHaveValue('4');
		await expect(page.getByText('0 = nunca suspender.')).toBeVisible();
		await expect(page.getByText('Mostrando 1–3 de 3')).toBeVisible();
		await expect(page.getByTestId('bank-sync-unavailable')).toHaveCount(0);
		await expect(page.getByTestId('bank-sync-run-now')).toBeEnabled();
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('warns when the queue is unavailable', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/admin/bank-sync/settings', (route) => json(route, { ...data.BANK_SYNC_SETTINGS, available: false }));
		await page.goto('/bank-sync');
		await expect(page.getByTestId('bank-sync-unavailable')).toContainText('no tiene la cola de mensajes configurada');
	});

	test('saves the settings with the retry and suspension fields', async ({ page }) => {
		await mockApi(page);
		let body: unknown = null;
		await page.route('**/api/v1/admin/bank-sync/settings', async (route) => {
			if (!method(route, 'PUT')) return route.fallback();
			body = route.request().postDataJSON();
			return json(route, { ...data.BANK_SYNC_SETTINGS, ...(body as object), next_run_at: '2099-01-02T06:00:00Z', available: true });
		});
		await page.goto('/bank-sync');
		// The saved values replace the form when they arrive: wait for them before typing.
		await expect(page.getByLabel('Suspender tras N fallos seguidos (0-20)')).toHaveValue('4');
		await page.getByLabel('Suspender tras N fallos seguidos (0-20)').fill('0');
		await page.getByLabel('Reintentos (0-5)').fill('4');
		await page.getByRole('button', { name: 'Guardar programación' }).click();
		await expect(page.getByText('Programación de sincronización guardada.')).toBeVisible();
		expect(body).toEqual({ enabled: true, frequency: 'daily', weekday: null, day_of_month: null, time: '02:00', timezone: 'America/Caracas', lookback_days: 5, max_retries: 4, retry_delay_minutes: 10, suspend_after_failures: 0 });
	});

	test('rejects an out-of-range value before calling the server', async ({ page }) => {
		await mockApi(page);
		let puts = 0;
		await page.route('**/api/v1/admin/bank-sync/settings', (route) => {
			if (method(route, 'PUT')) puts++;
			return route.fallback();
		});
		await page.goto('/bank-sync');
		await expect(page.getByLabel('Días a consultar (1-31)')).toHaveValue('5');
		await page.getByLabel('Días a consultar (1-31)').fill('40');
		await page.getByRole('button', { name: 'Guardar programación' }).click();
		await expect(page.getByRole('alert').filter({ hasText: 'Los días a consultar deben estar entre 1 y 31.' })).toBeVisible();
		expect(puts).toBe(0);
	});

	test('disables Ejecutar ahora while a cycle is active, shows its progress and polls only then', async ({ page }) => {
		await mockApi(page);
		await page.clock.install();
		let polls = 0;
		await page.route('**/api/v1/admin/bank-sync/cycles/active', (route) => {
			polls++;
			// Active on the first two reads, finished afterwards.
			return json(route, polls <= 2 ? RUNNING : null);
		});
		await page.goto('/bank-sync');
		const runNow = page.getByTestId('bank-sync-run-now');
		await expect(runNow).toBeDisabled();
		await expect(page.getByTestId('bank-sync-progress')).toContainText('2 de 4 cuentas procesadas');
		expect(polls).toBe(1);
		// Every 5 seconds while active: the third answer has no cycle and ends the polling.
		await expect(async () => {
			await page.clock.fastForward(5_000);
			await expect(runNow).toBeEnabled({ timeout: 500 });
		}).toPass();
		await expect(page.getByTestId('bank-sync-progress')).toHaveCount(0);
		const settled = polls;
		expect(settled).toBeGreaterThanOrEqual(3);
		await page.clock.fastForward(30_000);
		await page.waitForTimeout(200);
		expect(polls).toBe(settled);
	});

	test('starts a cycle and shows the localized message when one is already running', async ({ page }) => {
		await mockApi(page);
		let posts = 0;
		await page.route('**/api/v1/admin/bank-sync/cycles', (route) => {
			if (!method(route, 'POST')) return route.fallback();
			posts++;
			return posts === 1
				? json(route, RUNNING, 202)
				: json(route, { error: { code: 'bank_sync.already_running', message: 'texto del servidor' } }, 409);
		});
		await page.goto('/bank-sync');
		await page.getByTestId('bank-sync-run-now').click();
		await expect(page.getByText('Ciclo de sincronización iniciado.')).toBeVisible();
		await expect(page.getByTestId('bank-sync-run-now')).toBeDisabled();

		// Another admin started a cycle meanwhile: the button was enabled in this tab's stale view.
		await page.route('**/api/v1/admin/bank-sync/cycles/active', (route) => json(route, null));
		await page.reload();
		await page.getByTestId('bank-sync-run-now').click();
		await expect(page.getByText('Ya hay un ciclo de sincronización bancaria en cola o en ejecución')).toBeVisible();
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('lists the runs of a cycle with their localized failure', async ({ page }) => {
		await mockApi(page);
		await page.goto('/bank-sync');
		await page.getByRole('button', { name: 'Ver detalle' }).first().click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByText(/^Banesco operaciones principales/)).toBeVisible();
		await expect(dialog.getByText('Exitosa', { exact: true })).toBeVisible();
		await expect(dialog.getByText('Fallida', { exact: true })).toBeVisible();
		await expect(dialog.getByText('"Nombre de su primera mascota"', { exact: false })).toBeVisible();
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('is not offered to non-admin users', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/me', (route) => json(route, { ...data.USER, role: 'user' }));
		await page.goto('/bank-sync');
		await expect(page.getByText('No tienes permiso para ver esta sección')).toBeVisible();
		await expect(page).toHaveURL(/\/bank-sync$/);
	});
});

async function openAutomation(page: Page) {
	await page.goto('/banks');
	await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
	await page.getByRole('button', { name: 'Automatización' }).first().click();
	await expect(page.getByRole('dialog')).toBeVisible();
}

test.describe('client automation', () => {
	test('offers the action and a status only for accounts the server offers it for', async ({ page }) => {
		await mockApi(page);
		await page.goto('/banks');
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
		await expect(page.getByRole('button', { name: 'Automatización' })).toHaveCount(1);
		await expect(page.getByTestId('bank-sync-indicator')).toHaveCount(1);
		await expect(page.getByTestId('bank-sync-indicator')).toHaveText('Activa');
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('editing keeps the saved secrets: nothing blank is sent', async ({ page }) => {
		await mockApi(page);
		let body: Record<string, unknown> | null = null;
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) => {
			if (!method(route, 'PUT')) return route.fallback();
			body = route.request().postDataJSON();
			return json(route, { ...data.BANK_SYNC_CONFIG, username: body?.username });
		});
		await openAutomation(page);
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByLabel('Clave')).toHaveAttribute('placeholder', '••••• (guardada)');
		await expect(dialog.getByLabel('Clave')).toHaveAttribute('autocomplete', 'new-password');
		await expect(dialog.getByLabel('Respuesta 1')).toHaveAttribute('placeholder', '••••• (guardada)');
		await expect(dialog.getByLabel('Pregunta 1')).toHaveValue('Nombre de su primera mascota');
		const save = dialog.getByRole('button', { name: 'Guardar automatización' });
		await expect(save).toBeDisabled();
		await dialog.getByLabel('Usuario').fill('ana.nueva');
		await expect(save).toBeEnabled();
		await save.click();
		await expect(page.getByText('Automatización guardada.')).toBeVisible();
		expect(body).toEqual({ username: 'ana.nueva', security_answers: [{ question: 'Nombre de su primera mascota' }], account_suffix: '4508', enabled: true });
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('a new configuration prefills the digits, adds and removes questions and sends the typed secrets', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) => {
			if (method(route, 'PUT')) {
				const sent = route.request().postDataJSON();
				return json(route, { ...data.BANK_SYNC_CONFIG, username: sent.username });
			}
			return json(route, null);
		});
		let body: Record<string, unknown> | null = null;
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) => {
			if (method(route, 'PUT')) body = route.request().postDataJSON();
			return route.fallback();
		});
		await openAutomation(page);
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByLabel('Últimos dígitos de la cuenta')).toHaveValue('4508');
		await dialog.getByLabel('Usuario').fill('ana');
		await dialog.getByLabel('Clave').fill('s3creta');
		await dialog.getByLabel('Pregunta 1').fill('Mascota');
		await dialog.getByLabel('Respuesta 1').fill('Rex');
		await dialog.getByRole('button', { name: 'Agregar pregunta' }).click();
		await expect(dialog.getByTestId('bank-sync-question')).toHaveCount(2);
		await dialog.getByRole('button', { name: 'Quitar pregunta 2' }).click();
		await expect(dialog.getByTestId('bank-sync-question')).toHaveCount(1);
		await dialog.getByRole('button', { name: 'Guardar automatización' }).click();
		await expect(page.getByText('Automatización guardada.')).toBeVisible();
		expect(body).toEqual({ username: 'ana', password: 's3creta', security_answers: [{ question: 'Mascota', answer: 'Rex' }], account_suffix: '4508', enabled: true });
	});

	test('a 422 highlights the field it names', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) =>
			method(route, 'PUT')
				? json(route, { error: { code: 'bank_sync.field_invalid', message: 'texto del servidor', params: { field: 'accountSuffix' } } }, 422)
				: route.fallback()
		);
		await openAutomation(page);
		const dialog = page.getByRole('dialog');
		await dialog.getByLabel('Usuario').fill('ana.otra');
		await dialog.getByRole('button', { name: 'Guardar automatización' }).click();
		await expect(dialog.getByLabel('Últimos dígitos de la cuenta')).toHaveAttribute('aria-invalid', 'true');
		await expect(dialog.getByRole('alert').filter({ hasText: 'El campo "Últimos dígitos de la cuenta" no es válido' })).toBeVisible();
		await expect(dialog.getByLabel('Usuario')).not.toHaveAttribute('aria-invalid', 'true');
	});

	test('shows why it was turned off and re-enables it', async ({ page }) => {
		await mockApi(page);
		const off = { ...data.BANK_SYNC_CONFIG, enabled: false, disabled_reason: 'login_rejected', disabled_at: '2026-11-27T06:01:00Z' };
		await page.route('**/api/v1/accounts/*/bank-sync/configs', (route) => json(route, [{ ...data.BANK_SYNC_CONFIG_SUMMARY, enabled: false, disabled_reason: 'login_rejected' }]));
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) => json(route, off));
		let enables = 0;
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync/enable', (route) => {
			enables++;
			return json(route, data.BANK_SYNC_CONFIG);
		});
		await page.goto('/banks');
		await expect(page.getByTestId('bank-sync-indicator')).toHaveText('Credenciales rechazadas');
		await page.getByRole('button', { name: 'Automatización' }).first().click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByTestId('bank-sync-reason')).toContainText('El banco rechazó las credenciales');
		await dialog.getByTestId('bank-sync-reenable').click();
		await expect(page.getByText('Automatización reactivada.')).toBeVisible();
		await expect(dialog.getByTestId('bank-sync-reason')).toHaveCount(0);
		expect(enables).toBe(1);
	});

	test('names the suspension in the notice', async ({ page }) => {
		await mockApi(page);
		const off = { ...data.BANK_SYNC_CONFIG, enabled: false, disabled_reason: 'suspended_after_failures', consecutive_failures: 3 };
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync', (route) => json(route, off));
		await openAutomation(page);
		await expect(page.getByTestId('bank-sync-reason')).toContainText('Se suspendió tras 3 ejecuciones fallidas seguidas');
	});

	test('a read-only grantee sees the configuration but cannot change it', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts', (route) => json(route, [...data.ACCOUNTS, { owner: { id: 2, username: 'beto', display_name: 'Beto' }, permission: 'read' }]));
		// Open the shared account in the app (a reload would go back to the own one).
		await page.goto('/sharing');
		await page.getByRole('button', { name: 'Abrir' }).click();
		await page.getByRole('link', { name: 'Bancos' }).first().click();
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
		await page.getByRole('button', { name: 'Automatización' }).first().click();
		await expect(page.getByRole('dialog')).toBeVisible();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByText('Puedes consultar la configuración de esta cuenta, pero no puedes modificarla.')).toBeVisible();
		await expect(dialog.getByLabel('Usuario')).toBeDisabled();
		await expect(dialog.getByRole('button', { name: 'Guardar automatización' })).toHaveCount(0);
		await expect(dialog.getByRole('button', { name: 'Agregar pregunta' })).toHaveCount(0);
		await expect(dialog.getByLabel('Pregunta 1')).toHaveValue('Nombre de su primera mascota');
	});
});

test.describe('sync history tab', () => {
	async function openHistory(page: Page) {
		await page.goto('/banks');
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
		await page.getByRole('tab', { name: 'Sincronización' }).click();
		await expect(page.getByRole('heading', { name: 'Sincronización automática' })).toBeVisible();
	}

	test('lists every run with its status, movements and localized reason', async ({ page }) => {
		await mockApi(page);
		await openHistory(page);
		const reasons = page.getByTestId('bank-sync-run-reason');
		await expect(reasons).toHaveCount(2);
		await expect(reasons.nth(0)).toHaveText('Intento 2 de 3: se reintentará automáticamente a las 14:15');
		await expect(reasons.nth(1)).toContainText('El banco rechazó el usuario o la clave (Clave incorrecta).');
		await expect(page.getByText('Exitosa', { exact: true })).toBeVisible();
		await expect(page.getByText('Reintento programado')).toBeVisible();
		await expect(page.getByText('Nuevos: 6 · Duplicados: 2')).toBeVisible();
		await expect(page.getByText('Mostrando 1–3 de 3')).toBeVisible();
		expect(await page.evaluate(noOverflow)).toBe(true);
	});

	test('expands the attempts of a run and links to the statement import', async ({ page }) => {
		await mockApi(page);
		await openHistory(page);
		await page.getByRole('button', { name: 'Ver intentos (1)' }).nth(1).click();
		const attempts = page.getByTestId('bank-sync-attempts');
		await expect(attempts).toContainText('Intento 1');
		await expect(attempts).toContainText('El sitio del banco no está disponible en este momento (HTTP 503).');
		await expect(attempts).toContainText('Próximo intento');
		expect(await page.evaluate(noOverflow)).toBe(true);
		await page.getByRole('button', { name: 'Ver importación' }).click();
		await expect(page.getByRole('heading', { name: /Historial de importaciones/ })).toBeVisible();
		await expect(page.getByRole('tab', { name: 'Importaciones' })).toHaveAttribute('aria-selected', 'true');
	});

	test('shows an empty state when the account has no runs yet', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/bank-accounts/1/sync/runs*', (route) => json(route, { items: [], total: 0, limit: 10, offset: 0 }));
		await openHistory(page);
		await expect(page.getByText('Aún no hay ejecuciones.')).toBeVisible();
	});

	test('asks for the automation to be set up when no account has it', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/bank-sync/configs', (route) => json(route, []));
		await openHistory(page);
		await expect(page.getByText('Ninguna cuenta tiene la automatización configurada.')).toBeVisible();
	});

	test('the Sincronización tab is hidden when the server offers the automation for no account', async ({ page }) => {
		await mockApi(page);
		await page.route('**/api/v1/accounts/*/bank-accounts/*/sync/providers', (route) => json(route, { providers: [], default_account_suffix: null }));
		await page.goto('/banks');
		await expect(page.getByText('Banesco operaciones principales').first()).toBeVisible();
		await expect(page.getByRole('heading', { name: 'Sincronización automática' })).toHaveCount(0);
		await expect(page.getByRole('button', { name: 'Automatización' })).toHaveCount(0);
		await expect(page.getByRole('tab', { name: 'Sincronización' })).toHaveCount(0);
	});
});
