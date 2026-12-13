import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { ApiError, call, type Relay, type Status } from "./api";
import { latestRefresh } from "./latest-refresh";

const POLL_MS = 2000;
type PairedRelay = Pick<Relay, "id" | "name">;
export function useHost(enabled = true) {
	const [lastStatus, setLastStatus] = useState<{ status: Status; at: Date }>();
	const [error, setError] = useState<ApiError>();
	const [adding, setAdding] = useState(false);
	const [waitingFor, setWaitingFor] = useState<PairedRelay[]>([]);
	const pendingPairings = useRef(new Map<string, PairedRelay>());

	const [{ refresh, invalidate }] = useState(() =>
		latestRefresh(
			async () => {
				try {
					return { status: await call<Status>("status") } as const;
				} catch (e) {
					return { error: e instanceof ApiError ? e : new ApiError(String(e), false) } as const;
				}
			},
			(result) => {
				if (!result.status) {
					setError(result.error);
					return;
				}
				setLastStatus({ status: result.status, at: new Date() });
				setError(undefined);

				const pending = pendingPairings.current;
				const before = pending.size;
				for (const [id, paired] of pending) {
					const relay = result.status.relays.find((relay) => relay.id === id);
					if (relay && !relay.online) continue;
					pending.delete(id);
					if (relay) {
						const count = relay.devices.filter((device) => !device.blocked).length;
						toast.success(`Paired with ${paired.name} · ${count} ${count === 1 ? "device" : "devices"} available`);
					}
				}
				if (pending.size !== before) setWaitingFor([...pending.values()]);
			},
		),
	);

	const paired = (relay: PairedRelay) => {
		pendingPairings.current.set(relay.id, relay);
		setWaitingFor([...pendingPairings.current.values()]);
		setAdding(false);
		void refresh();
	};
	const forgot = (id: string) => {
		if (pendingPairings.current.delete(id)) setWaitingFor([...pendingPairings.current.values()]);
	};

	// The next poll waits for the last answer, so a slow daemon is not sent a pile of requests.
	useEffect(() => {
		if (!enabled) return;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		const poll = async () => {
			await refresh();
			if (!stopped) timer = setTimeout(poll, POLL_MS);
		};
		void poll();
		return () => {
			stopped = true;
			clearTimeout(timer);
			invalidate();
		};
	}, [enabled, invalidate, refresh]);

	return { status: lastStatus?.status, at: lastStatus?.at, error, refresh, adding, setAdding, waitingFor, paired, forgot };
}
