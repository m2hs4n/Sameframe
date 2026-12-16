import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from './client';
import { CHUNK_STALL_MS, uploadChunk } from './uploads';

/** Just enough XMLHttpRequest for uploadChunk(). */
class FakeXhr {
	static last: FakeXhr;
	status = 0;
	responseText = '';
	aborted = false;
	upload: { onprogress: ((ev: { loaded: number }) => void) | null; onload: (() => void) | null } = {
		onprogress: null,
		onload: null
	};
	onload: (() => void) | null = null;
	onerror: (() => void) | null = null;
	onabort: (() => void) | null = null;
	constructor() {
		FakeXhr.last = this;
	}
	open() {}
	setRequestHeader() {}
	getAllResponseHeaders() {
		return 'content-type: application/json';
	}
	send() {}
	abort() {
		this.aborted = true;
		this.onabort?.();
	}
	progress(loaded: number) {
		this.upload.onprogress?.({ loaded });
	}
	respond(received: number) {
		this.upload.onload?.();
		this.status = 200;
		this.responseText = JSON.stringify({ received });
		this.onload?.();
	}
}

describe('uploadChunk stall watchdog', () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.stubGlobal('XMLHttpRequest', FakeXhr);
	});
	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	it('aborts a chunk without progress for 30 s as a network error (retryable)', async () => {
		const p = uploadChunk('up1', 0, new Blob(['x']));
		const caught = p.catch((e: unknown) => e);
		FakeXhr.last.progress(100);
		await vi.advanceTimersByTimeAsync(CHUNK_STALL_MS - 1000);
		expect(FakeXhr.last.aborted).toBe(false);
		await vi.advanceTimersByTimeAsync(10_000);
		expect(FakeXhr.last.aborted).toBe(true);
		const e = await caught;
		expect(e).toBeInstanceOf(ApiError);
		expect(e).toMatchObject({ code: 'network' });
	});

	it('lets a slow chunk run as long as it keeps moving', async () => {
		const p = uploadChunk('up1', 0, new Blob(['x']));
		for (let i = 1; i <= 20; i++) {
			await vi.advanceTimersByTimeAsync(20_000);
			FakeXhr.last.progress(i * 1000);
		}
		expect(FakeXhr.last.aborted).toBe(false);
		FakeXhr.last.respond(20_000);
		await expect(p).resolves.toBe(20_000);
	});

	it('still reports a pause as aborted', async () => {
		const ctl = new AbortController();
		const p = uploadChunk('up1', 0, new Blob(['x']), { signal: ctl.signal });
		ctl.abort();
		await expect(p).rejects.toMatchObject({ code: 'aborted' });
		await expect(
			uploadChunk('up1', 0, new Blob(['x']), { signal: ctl.signal })
		).rejects.toMatchObject({ code: 'aborted' });
	});
});
