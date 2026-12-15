import type { Punktfunk } from "@punktfunk/host";
import { daemon } from "./daemon";

const RESYNC_MS = 10_000;

/** Keeps the daemon's idea of "a stream is running" in step with punktfunk. */
export function followStreams(pf: Punktfunk) {
	let told: boolean | undefined;
	const tell = async (active: boolean) => {
		if (told === active) return;
		try {
			await daemon({ op: "session", active });
			told = active;
		} catch (e) {
			console.warn(`plugover: ${(e as Error).message}`);
		}
	};
	const resync = async () => {
		try {
			const status = (await pf.request("GET", "/status")) as { active_sessions?: number };
			await tell((status.active_sessions ?? 0) > 0);
		} catch (e) {
			console.warn(`plugover: could not read the stream state (${(e as Error).message})`);
		}
	};
	pf.events.on("stream.started", () => tell(true));
	pf.events.on("stream.stopped", resync);
	pf.events.on("session.ended", resync);
	// Covers a missed event and a daemon that restarted mid-stream.
	const timer = setInterval(() => {
		told = undefined;
		void resync();
	}, RESYNC_MS);
	void resync();
	return timer;
}
