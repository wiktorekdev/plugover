import { expect, test } from "bun:test";
import { call } from "../src/api";

test("a stalled status response times out and the next poll can succeed", async () => {
	const original = globalThis.fetch;
	const timeout = AbortSignal.timeout;
	const deadlines: number[] = [];
	try {
		AbortSignal.timeout = (ms) => {
			deadlines.push(ms);
			return timeout(5);
		};
		globalThis.fetch = (async (_, options) => {
			const signal = options!.signal!;
			return new Promise<Response>((_, reject) => {
				signal.addEventListener("abort", () => reject(signal.reason), { once: true });
			});
		}) as typeof fetch;
		await expect(call("status")).rejects.toThrow("too long");
		globalThis.fetch = (async () => Response.json({ ok: true })) as typeof fetch;
		expect(await call("status")).toEqual({ ok: true });
		await call("bt_scan", { seconds: 8 });
		await call("bt_pair", {});
		expect(deadlines).toEqual([8000, 8000, 25000, 80000]);
	} finally {
		globalThis.fetch = original;
		AbortSignal.timeout = timeout;
	}
});
