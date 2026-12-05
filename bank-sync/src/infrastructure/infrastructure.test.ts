import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { buildExporter } from '../composition.ts';
import { loadConfig } from '../config.ts';
import { pickAccountOption, toBanescoDate } from './banks/banesco/banesco-format.ts';
import { BrowserProfiles } from './browser/browser-profiles.ts';
import { InMemoryKeyedLock, InMemorySlotPool } from './locking/in-memory.ts';

const KEY = Buffer.alloc(32, 7).toString('base64');
const REDIS = 'redis://localhost:6379';

test('pickAccountOption picks the single masked account ending with the suffix', () => {
	const options = [
		{ value: '', text: '' },
		{ value: '1', text: 'Cuenta Corriente 0134-****-**-******4508' },
		{ value: '2', text: 'Cuenta Ahorro 0134-****-**-******1234' }
	];
	assert.equal(pickAccountOption(options, '4508'), '1');
	assert.equal(pickAccountOption(options, '9999'), undefined);
	assert.equal(pickAccountOption([...options, { value: '3', text: 'Otra ******4508' }], '4508'), undefined);
});

test('toBanescoDate converts ISO to dd/mm/yyyy', () => {
	assert.equal(toBanescoDate('2026-11-07'), '07/11/2026');
});

test('BrowserProfiles gives each bank user a private directory without the username in it', async () => {
	const root = await mkdtemp(join(tmpdir(), 'bank-sync-profiles-'));
	try {
		const profiles = new BrowserProfiles(root);
		const dir = await profiles.prepare('banesco', 'user01');
		assert.equal(dir, await profiles.prepare('banesco', 'user01'));
		assert.notEqual(dir, await profiles.prepare('banesco', 'user02'));
		assert.notEqual(dir, await profiles.prepare('other', 'user01'));
		assert.ok(!dir.includes('user01'));
		assert.equal((await stat(dir)).mode & 0o777, 0o700);
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});

test('BrowserProfiles turns autofill off, keeps other prefs and removes session state', async () => {
	const root = await mkdtemp(join(tmpdir(), 'bank-sync-profiles-'));
	try {
		const profiles = new BrowserProfiles(root);
		const dir = await profiles.prepare('banesco', 'user01');
		const prefsPath = join(dir, 'Default', 'Preferences');
		// Chromium rewrote the file during a run and left session state behind.
		await writeFile(prefsPath, JSON.stringify({ autofill: { enabled: true, other: 1 }, keep: 'me' }));
		await mkdir(join(dir, 'Default', 'Sessions'));
		await writeFile(join(dir, 'Default', 'Sessions', 'Session_1'), 'typed answer');

		await profiles.prepare('banesco', 'user01');
		const prefs = JSON.parse(await readFile(prefsPath, 'utf8'));
		assert.equal(prefs.keep, 'me');
		assert.deepEqual(prefs.autofill, { enabled: false, other: 1, profile_enabled: false, credit_card_enabled: false });
		await assert.rejects(stat(join(dir, 'Default', 'Sessions')));

		await mkdir(join(dir, 'Default', 'Sessions'));
		await mkdir(join(dir, 'Default', 'Sessions_Encrypted'));
		await writeFile(join(dir, 'Default', 'Sessions_Encrypted', 'Tabs_1'), 'state');
		await profiles.scrub(dir);
		await assert.rejects(stat(join(dir, 'Default', 'Sessions')));
		await assert.rejects(stat(join(dir, 'Default', 'Sessions_Encrypted')));
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});

test('InMemoryKeyedLock is exclusive per key and release is idempotent', async () => {
	const lock = new InMemoryKeyedLock();
	const release = await lock.tryAcquire('a');
	assert.ok(release);
	assert.equal(await lock.tryAcquire('a'), undefined);
	assert.ok(await lock.tryAcquire('b'));
	await release();
	await release();
	assert.ok(await lock.tryAcquire('a'));
});

test('InMemorySlotPool bounds concurrent holders', () => {
	const pool = new InMemorySlotPool(2);
	const one = pool.tryAcquire();
	const two = pool.tryAcquire();
	assert.ok(one && two);
	assert.equal(pool.tryAcquire(), undefined);
	one();
	one();
	assert.ok(pool.tryAcquire());
	assert.equal(pool.tryAcquire(), undefined);
	assert.throws(() => new InMemorySlotPool(0));
});

test('loadConfig applies defaults and requires Redis and a 32-byte payload key', () => {
	const config = loadConfig({ REDIS_URL: REDIS, BANK_SYNC_PAYLOAD_KEY: KEY });
	assert.deepEqual(config, {
		port: 8090,
		redisUrl: REDIS,
		payloadKey: Buffer.from(KEY, 'base64'),
		profilesDir: '/data/profiles',
		maxBrowsers: 2,
		stepTimeoutMs: 20_000,
		exportTimeoutMs: 150_000,
		headless: true
	});
	assert.throws(() => loadConfig({ BANK_SYNC_PAYLOAD_KEY: KEY }), /REDIS_URL/);
	assert.throws(() => loadConfig({ REDIS_URL: REDIS }), /BANK_SYNC_PAYLOAD_KEY/);
	const short = Buffer.alloc(31, 1).toString('base64');
	assert.throws(() => loadConfig({ REDIS_URL: REDIS, BANK_SYNC_PAYLOAD_KEY: short }), (error: unknown) =>
		error instanceof Error && /32 bytes/.test(error.message) && !error.message.includes(short)
	);
	assert.throws(() => loadConfig({ REDIS_URL: REDIS, BANK_SYNC_PAYLOAD_KEY: KEY, MAX_BROWSERS: '0' }), /MAX_BROWSERS/);
	assert.equal(loadConfig({ REDIS_URL: REDIS, BANK_SYNC_PAYLOAD_KEY: KEY, HEADLESS: 'false', PORT: '9000' }).port, 9000);
});

test('the composition root registers Banesco, BDV and Mercantil', () => {
	const exporter = buildExporter({
		profilesDir: tmpdir(),
		maxBrowsers: 1,
		stepTimeoutMs: 1_000,
		exportTimeoutMs: 1_000,
		headless: true,
		log: () => undefined
	});
	assert.deepEqual(exporter.banks(), ['banesco', 'bdv', 'mercantil']);
});
