// The plugin's whole job: tell the daemon when a stream starts and stops.
import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

const state = mkdtempSync(join(tmpdir(), "plugover-plugin-"));
process.env.XDG_STATE_HOME = state;
const heard: unknown[] = [];
let server: Server;

beforeAll(async () => {
	mkdirSync(join(state, "plugover"));
	server = createServer((s) =>
		s.on("data", (line) => {
			heard.push(JSON.parse(line.toString()));
			s.end('{"ok":true}\n');
		}),
	);
	await new Promise<void>((ready) => server.listen(join(state, "plugover", "host.sock"), ready));
});
afterAll(() => {
	server.close();
	rmSync(state, { recursive: true });
});

test.skipIf(process.platform === "win32")("streams reach the daemon", async () => {
	const { followStreams } = await import("../src/streams");
	const on = new Map<string, () => Promise<void>>();
	let streams = 0;
	const timer = followStreams({
		events: { on: (name: string, f: () => Promise<void>) => on.set(name, f) },
		request: async () => ({ active_sessions: streams }),
	} as never);
	// It says how things are as soon as it starts.
	while (!heard.length) await Bun.sleep(1);
	streams = 1;
	await on.get("stream.started")?.();
	streams = 0;
	await on.get("stream.stopped")?.();
	clearInterval(timer);
	expect(heard.at(-2)).toEqual({ op: "session", active: true });
	expect(heard.at(-1)).toEqual({ op: "session", active: false });
});
