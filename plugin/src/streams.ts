import type { Punktfunk } from "@punktfunk/host";
import { daemon } from "./daemon";

const RESYNC_MS = 10_000;
const LEASE_SECONDS = 40;

/** Keeps the daemon's idea of "a stream is running" in step with punktfunk. */
export function followStreams(pf: Punktfunk) {
	// A status read can finish after a newer stream event. Order by when the
	// read started, and let only one request to the daemon run at a time.
	let sequence = 0;
	let latest = 0;
	let pending = Promise.resolve();
	const tell = (revision: number, active: boolean) => {
		if (revision < latest) return pending;
		latest = revision;
		pending = pending.then(async () => {
			if (revision !== latest) return;
			try {
				const reply = await daemon({ op: "session", active, ttl: active ? LEASE_SECONDS : undefined });
				if (!reply.ok) throw new Error(reply.error ?? "session update failed");
			} catch (e) {
				console.warn(`plugover: ${(e as Error).message}`);
			}
		});
		return pending;
	};
	const resync = async () => {
		const revision = ++sequence;
		try {
			const status = (await pf.request("GET", "/status")) as { active_sessions?: number };
			await tell(revision, (status.active_sessions ?? 0) > 0);
		} catch (e) {
			console.warn(`plugover: could not read the stream state (${(e as Error).message})`);
		}
	};
	pf.events.on("stream.started", () => tell(++sequence, true));
	pf.events.on("stream.stopped", resync);
	pf.events.on("session.ended", resync);
	// Renew the lease even if nothing changed. A crash then needs no stop event.
	const timer = setInterval(resync, RESYNC_MS);
	void resync();
	return timer;
}
