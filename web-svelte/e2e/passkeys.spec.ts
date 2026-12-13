import { expect, test, type Page, type Route } from '@playwright/test';
import { USER } from './fixtures/data';
import { mockApi } from './fixtures/session';

const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });

interface Stored {
	id: string;
	name: string;
	created_at: string;
	last_used_at: string | null;
}

/** Chromium's virtual authenticator: a platform authenticator with biometrics that always verifies. */
async function virtualAuthenticator(page: Page): Promise<void> {
	const cdp = await page.context().newCDPSession(page);
	await cdp.send('WebAuthn.enable');
	await cdp.send('WebAuthn.addVirtualAuthenticator', {
		options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true }
	});
}

/** Fake `/me/passkeys` backend: registration options valid for the real browser, list and delete in memory. */
async function mockPasskeys(page: Page, initial: Stored[] = []) {
	const passkeys = [...initial];
	const finished: unknown[] = [];
	await page.route('**/api/v1/me/passkeys**', async (route) => {
		const request = route.request();
		const path = new URL(request.url()).pathname.replace('/api/v1', '');
		if (request.method() === 'GET') return json(route, passkeys);
		if (request.method() === 'DELETE') {
			const id = decodeURIComponent(path.split('/').pop() ?? '');
			passkeys.splice(0, passkeys.length, ...passkeys.filter((item) => item.id !== id));
			return route.fulfill({ status: 204 });
		}
		if (path.endsWith('/register/start')) {
			if (request.postDataJSON().password !== 'secreto') {
				return json(route, { error: { code: 'passkey.password_invalid', message: 'Contraseña incorrecta' } }, 422);
			}
			return json(route, {
				challenge_id: 'ch-1',
				options: {
					publicKey: {
						rp: { id: 'localhost', name: 'Facturas' },
						user: { id: 'AQIDBA', name: USER.username, displayName: USER.display_name },
						challenge: 'AAECAwQFBgcICQoLDA0ODw',
						pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
						authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
						timeout: 60000,
						attestation: 'none'
					}
				}
			});
		}
		if (path.endsWith('/register/finish')) {
			const body = request.postDataJSON();
			finished.push(body);
			const created = { id: `pk-${passkeys.length + 1}`, name: body.name, created_at: '2026-03-04T10:00:00Z', last_used_at: null };
			passkeys.push(created);
			return json(route, created, 201);
		}
		return route.fallback();
	});
	return { passkeys, finished };
}

test.describe('Security > passkeys', () => {
	test('lists, adds with the virtual authenticator and deletes a passkey', async ({ page }) => {
		await mockApi(page);
		await virtualAuthenticator(page);
		const backend = await mockPasskeys(page, [{ id: 'pk-0', name: 'Pixel 8', created_at: '2026-01-02T03:04:05Z', last_used_at: '2026-02-03T00:00:00Z' }]);
		await page.goto('/settings#security');

		const items = page.getByTestId('passkey-item');
		await expect(page.getByRole('heading', { name: 'Llaves de acceso' })).toBeVisible();
		await expect(items).toHaveCount(1);
		await expect(items.first()).toContainText('Pixel 8');
		await expect(items.first()).toContainText('02/01/2026');
		await expect(items.first()).toContainText('03/02/2026');

		await page.getByTestId('passkey-add').click();
		const dialog = page.getByRole('dialog');
		await expect(dialog.getByLabel('Nombre')).not.toHaveValue('');
		await dialog.getByLabel('Contraseña').fill('equivocada');
		await dialog.getByLabel('Nombre').fill('Mi teléfono');
		await dialog.getByTestId('passkey-continue').click();
		await expect(dialog.getByText('Contraseña incorrecta')).toBeVisible();

		await dialog.getByLabel('Contraseña').fill('secreto');
		await dialog.getByTestId('passkey-continue').click();
		await expect(dialog).toBeHidden();
		await expect(items).toHaveCount(2);
		await expect(items.nth(1)).toContainText('Mi teléfono');
		await expect(items.nth(1)).toContainText('Nunca usada');

		const credential = (backend.finished[0] as { challenge_id: string; name: string; credential: { id: string; type: string; response: Record<string, string> } });
		expect(credential.challenge_id).toBe('ch-1');
		expect(credential.name).toBe('Mi teléfono');
		expect(credential.credential.type).toBe('public-key');
		expect(credential.credential.response.attestationObject).toBeTruthy();
		expect(credential.credential.response.clientDataJSON).toBeTruthy();

		await items.first().getByRole('button', { name: /Eliminar/ }).click();
		await page.getByRole('alertdialog').getByRole('button', { name: 'Eliminar' }).click();
		await expect(items).toHaveCount(1);
		await expect(items.first()).toContainText('Mi teléfono');
	});

	test('shows no passkeys block without WebAuthn', async ({ page }) => {
		await mockApi(page);
		await mockPasskeys(page);
		await page.addInitScript(() => {
			Object.defineProperty(window, 'PublicKeyCredential', { value: undefined, configurable: true });
		});
		await page.goto('/settings#security');
		await expect(page.getByRole('heading', { name: 'Seguridad' })).toBeVisible();
		await expect(page.getByRole('heading', { name: 'Llaves de acceso' })).toHaveCount(0);
	});

	test('keeps the dialog open and silent when the browser prompt is cancelled', async ({ page }) => {
		await mockApi(page);
		await mockPasskeys(page);
		await page.addInitScript(() => {
			navigator.credentials.create = () => Promise.reject(new DOMException('cancelled', 'NotAllowedError'));
		});
		await page.goto('/settings#security');
		await page.getByTestId('passkey-add').click();
		const dialog = page.getByRole('dialog');
		await dialog.getByLabel('Contraseña').fill('secreto');
		await dialog.getByTestId('passkey-continue').click();
		await expect(dialog.getByTestId('passkey-continue')).toBeEnabled();
		await expect(dialog.getByRole('alert')).toHaveCount(0);
		await expect(page.getByTestId('passkey-item')).toHaveCount(0);
	});

	test('post-login offer: «Ahora no» is remembered, «Activar» opens the add dialog', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await virtualAuthenticator(page);
		await mockPasskeys(page);

		const signIn = async () => {
			await page.goto('/login');
			await page.getByLabel(/^Usuario/).fill('admin');
			await page.getByLabel(/^Contraseña/).fill('secreto');
			await page.getByRole('button', { name: 'Iniciar sesión' }).click();
		};

		await signIn();
		const offer = page.getByTestId('passkey-offer');
		await expect(offer).toBeVisible();
		await expect(offer).toContainText('Entra más rápido la próxima vez');
		await page.getByTestId('passkey-offer-later').click();
		await expect(offer).toBeHidden();

		await page.evaluate(() => localStorage.clear());
		await page.reload();
		await page.evaluate(() => localStorage.setItem('facturador.passkey_offer_dismissed', '["admin"]'));
		await signIn();
		// Wait for the session before touching storage: the sign-in answer stores the token when it arrives, and one that lands
		// after the clear below would be restored by the reload and redirect the next /login away from its form.
		await expect(page).not.toHaveURL(/\/login/);
		await expect(page.getByRole('navigation', { name: 'Navegación principal' })).toBeVisible();
		await expect(page.getByTestId('passkey-offer')).toHaveCount(0);

		// Drop the session of the previous sign-in too: a stored token restores it and redirects away from /login mid-fill.
		await page.evaluate(() => localStorage.clear());
		await page.reload();
		await signIn();
		await page.getByTestId('passkey-offer-enable').click();
		await expect(page).toHaveURL(/\/settings#security/);
		await expect(page.getByRole('dialog', { name: 'Nueva llave de acceso' })).toBeVisible();
	});
});
