import { generateKeyPairSync } from 'node:crypto';
import { expect, test, type Page, type Route } from '@playwright/test';
import { USER } from './fixtures/data';
import { mockApi } from './fixtures/session';

const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
const HINT_KEY = 'facturador.passkey_hint';
const CREDENTIAL_ID = Buffer.from('e2e-credential-id-0001').toString('base64');

/** A virtual platform authenticator that already holds a resident credential for `localhost`. */
async function virtualAuthenticatorWithCredential(page: Page): Promise<void> {
	const cdp = await page.context().newCDPSession(page);
	await cdp.send('WebAuthn.enable');
	const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
		options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true }
	});
	const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
	await cdp.send('WebAuthn.addCredential', {
		authenticatorId,
		credential: {
			credentialId: CREDENTIAL_ID,
			isResidentCredential: true,
			rpId: 'localhost',
			privateKey: privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64'),
			userHandle: Buffer.from('1').toString('base64'),
			signCount: 0
		}
	});
}

interface Backend {
	starts: number;
	finishes: Array<{ challenge_id: string; credential: { id: string; response: Record<string, string> } }>;
	passwordLogins: number;
}

/** Fake passkey login endpoints: any credential of the virtual authenticator signs in, unless `unknown` is set. */
async function mockPasskeyLogin(page: Page, { unknown = false }: { unknown?: boolean } = {}): Promise<Backend> {
	const backend: Backend = { starts: 0, finishes: [], passwordLogins: 0 };
	await page.route('**/api/v1/auth/login', (route) => {
		backend.passwordLogins += 1;
		return route.fallback();
	});
	await page.route('**/api/v1/auth/login/passkey/start', (route) => {
		backend.starts += 1;
		return json(route, {
			challenge_id: `ch-${backend.starts}`,
			options: { publicKey: { challenge: 'AAECAwQFBgcICQoLDA0ODw', rpId: 'localhost', userVerification: 'required', timeout: 60000 } }
		});
	});
	await page.route('**/api/v1/auth/login/passkey/finish', (route) => {
		backend.finishes.push(route.request().postDataJSON());
		if (unknown) return json(route, { error: { code: 'passkey.unknown_credential', message: 'Esta llave ya no existe' } }, 401);
		return json(route, { token: 'e2e-token', expires_at: '2099-01-01T00:00:00Z', user: { ...USER, mfa_enabled: true, has_passkeys: true } });
	});
	return backend;
}

/** Stores the hint like a previous passkey login on this device would have. */
async function rememberPasskey(page: Page): Promise<void> {
	await page.addInitScript(([key, username]) => localStorage.setItem(key, JSON.stringify({ username })), [HINT_KEY, 'admin']);
}

/** Counts the modal prompts (`window.__prompts`) and refuses the first `refuse` of them like a dismissed dialog. */
async function watchPrompts(page: Page, refuse = 0): Promise<void> {
	await page.addInitScript((refusals) => {
		const original = navigator.credentials.get.bind(navigator.credentials);
		const counter = window as unknown as { __prompts: number };
		counter.__prompts = 0;
		navigator.credentials.get = (options) => {
			if (options?.mediation !== 'conditional') {
				counter.__prompts += 1;
				if (counter.__prompts <= refusals) return Promise.reject(new DOMException('dismissed', 'NotAllowedError'));
			}
			return original(options);
		};
	}, refuse);
}

const prompts = (page: Page) => page.evaluate(() => (window as unknown as { __prompts: number }).__prompts);

test.describe('Login with a passkey', () => {
	test('hint present: nothing opens by itself; the tap signs in with no password or code', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await watchPrompts(page);
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');

		await expect(page.getByTestId('passkey-step')).toBeVisible();
		await expect.poll(() => backend.starts).toBe(1);
		expect(await prompts(page)).toBe(0);
		expect(backend.finishes).toHaveLength(0);
		await page.getByTestId('passkey-signin').click();
		await expect(page).toHaveURL(/\/$/);
		expect(await prompts(page)).toBe(1);
		expect(backend.finishes).toHaveLength(1);
		expect(backend.finishes[0].credential.id).toBeTruthy();
		expect(backend.finishes[0].credential.response.signature).toBeTruthy();
		expect(backend.passwordLogins).toBe(0);
	});

	test('phone viewport: loading the passkey step opens no prompt until the button is tapped', async ({ page }) => {
		await page.setViewportSize({ width: 390, height: 780 });
		await mockApi(page, { signedIn: false });
		await watchPrompts(page);
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');

		await expect(page.getByTestId('passkey-signin')).toBeVisible();
		await page.waitForTimeout(500);
		expect(await prompts(page)).toBe(0);
		expect(backend.finishes).toHaveLength(0);
		await page.getByTestId('passkey-signin').click();
		await expect(page).toHaveURL(/\/$/);
		expect(await prompts(page)).toBe(1);
		expect(backend.finishes).toHaveLength(1);
	});

	test('a dismissed prompt shows a neutral notice, not an alert, and the next tap signs in', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await watchPrompts(page, 1);
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');

		await expect(page.getByRole('heading', { name: 'Hola de nuevo, admin' })).toBeVisible();
		await expect(page.getByLabel(/^Contraseña/)).toHaveCount(0);
		await page.getByTestId('passkey-signin').click();
		await expect(page.getByTestId('passkey-notice')).toBeVisible();
		await expect(page.getByRole('status').filter({ hasText: 'verificación' })).toBeVisible();
		await expect(page.getByRole('alert')).toHaveCount(0);
		await page.getByTestId('passkey-signin').click();
		await expect(page).toHaveURL(/\/$/);
		expect(backend.finishes).toHaveLength(1);
		expect(backend.passwordLogins).toBe(0);
	});

	test('«Usar contraseña» is remembered for the tab: the form with the username, and a passkey action', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await watchPrompts(page);
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');

		await page.getByTestId('passkey-use-password').click();
		await expect(page.getByLabel(/^Usuario/)).toHaveValue('admin');
		await page.reload();
		await expect(page.getByTestId('passkey-step')).toHaveCount(0);
		await expect(page.getByLabel(/^Usuario/)).toHaveValue('admin');
		expect(await prompts(page)).toBe(0);
		await page.getByLabel(/^Contraseña/).fill('secreto');
		await page.getByRole('button', { name: 'Iniciar sesión' }).click();
		await expect(page).toHaveURL(/\/$/);
		expect(backend.passwordLogins).toBe(1);
	});

	test('after a refusal the password step offers the passkey, started only from its tap', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await watchPrompts(page);
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');
		await page.getByTestId('passkey-use-password').click();
		await page.reload();

		expect(await prompts(page)).toBe(0);
		await page.getByTestId('passkey-signin-offer').click();
		await expect(page).toHaveURL(/\/$/);
		expect(await prompts(page)).toBe(1);
		expect(backend.finishes).toHaveLength(1);
	});

	test('no hint: the classic form, with the passkey autofill hint on the username', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await mockPasskeyLogin(page);
		await page.goto('/login');
		await expect(page.getByTestId('passkey-step')).toHaveCount(0);
		await expect(page.getByLabel(/^Usuario/)).toHaveAttribute('autocomplete', 'username webauthn');
		await expect(page.getByLabel(/^Contraseña/)).toBeVisible();
	});

	test('no hint: the conditional prompt from the username autofill signs in', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page);
		await page.goto('/login');
		await expect(page).toHaveURL(/\/$/);
		expect(backend.finishes).toHaveLength(1);
		expect(backend.passwordLogins).toBe(0);
	});

	test('an unknown credential clears the hint and shows the password step', async ({ page }) => {
		await mockApi(page, { signedIn: false });
		await virtualAuthenticatorWithCredential(page);
		const backend = await mockPasskeyLogin(page, { unknown: true });
		await rememberPasskey(page);
		await page.goto('/login');

		await page.getByTestId('passkey-signin').click();
		await expect(page.getByLabel(/^Usuario/)).toHaveValue('admin');
		await expect(page.getByRole('alert')).toContainText('Esta llave ya no existe');
		expect(await page.evaluate((key) => localStorage.getItem(key), HINT_KEY)).toBeNull();
		expect(backend.passwordLogins).toBe(0);
	});

	test('fits a phone viewport', async ({ page }) => {
		await page.setViewportSize({ width: 390, height: 780 });
		await mockApi(page, { signedIn: false });
		await virtualAuthenticatorWithCredential(page);
		await mockPasskeyLogin(page);
		await rememberPasskey(page);
		await page.goto('/login');

		const button = page.getByTestId('passkey-signin');
		await expect(button).toBeVisible();
		const box = await button.boundingBox();
		expect(box!.height).toBeGreaterThanOrEqual(44);
		expect(box!.x).toBeGreaterThanOrEqual(0);
		expect(box!.x + box!.width).toBeLessThanOrEqual(390);
		expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
	});
});
