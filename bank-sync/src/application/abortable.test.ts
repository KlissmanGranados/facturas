import assert from 'node:assert/strict';
import { test } from 'node:test';

import { launchWithin } from './abortable.ts';
import { safePageUrl } from './page-url.ts';

test('launchWithin returns the launched value and disposes nothing', async () => {
	const disposed: string[] = [];
	const value = await launchWithin(async () => 'context', new AbortController().signal, async (v) => void disposed.push(v));
	assert.equal(value, 'context');
	assert.deepEqual(disposed, []);
});

test('launchWithin does not start a launch when the signal is already aborted', async () => {
	const controller = new AbortController();
	controller.abort(new Error('deadline'));
	let started = false;
	await assert.rejects(
		launchWithin(async () => ((started = true), 'x'), controller.signal, async () => undefined),
		/deadline/
	);
	assert.equal(started, false);
});

test('a deadline that fires while the browser is still launching rejects at once and closes the context that arrives late', async () => {
	const controller = new AbortController();
	const disposed: string[] = [];
	let finishLaunch!: (value: string) => void;
	const launching = new Promise<string>((resolve) => (finishLaunch = resolve));
	const result = launchWithin(() => launching, controller.signal, async (v) => void disposed.push(v));
	controller.abort(new Error('deadline'));
	await assert.rejects(result, /deadline/);
	assert.deepEqual(disposed, [], 'nothing to close yet');
	finishLaunch('late-context');
	await new Promise((resolve) => setImmediate(resolve));
	assert.deepEqual(disposed, ['late-context']);
});

test('a launch that fails after the abort is swallowed', async () => {
	const controller = new AbortController();
	let failLaunch!: (error: Error) => void;
	const launching = new Promise<string>((_resolve, reject) => (failLaunch = reject));
	const result = launchWithin(() => launching, controller.signal, async () => undefined);
	controller.abort(new Error('deadline'));
	await assert.rejects(result, /deadline/);
	failLaunch(new Error('browser died'));
	await new Promise((resolve) => setImmediate(resolve)); // an unhandled rejection would fail the run
});

test('a launch error without an abort is passed on', async () => {
	await assert.rejects(
		launchWithin(async () => Promise.reject(new Error('no chromium')), new AbortController().signal, async () => undefined),
		/no chromium/
	);
});

test('safePageUrl keeps origin and path and drops query and fragment', () => {
	assert.equal(safePageUrl('https://bank.example/app/home?token=abc&session=1#frag'), 'https://bank.example/app/home');
	assert.equal(safePageUrl('https://bank.example/a.aspx'), 'https://bank.example/a.aspx');
	assert.equal(safePageUrl(undefined), undefined);
	assert.equal(safePageUrl('not a url?secret=1'), undefined);
});
