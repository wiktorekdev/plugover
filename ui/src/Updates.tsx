import { useEffect, useState, useRef } from "react";
import { Download, RefreshCw, Undo2 } from "lucide-react";
import { call } from "./api";
import { Button, Sheet, Spinner } from "./controls";
import mark from "./mark.svg";

type Info = {
	current: string;
	latest?: string;
	available?: boolean;
	packaged: boolean;
	installable: boolean;
	stage: string;
	rollback?: string;
	failure?: string;
	hostname?: string;
	platform: string;
	arch: string;
	hosts: number;
	uptime: number;
	port: number;
	reconnect_seconds?: number;
	preview?: boolean;
};
const stages = ["checking", "downloading", "verifying", "installing", "restarting"];
const titles = ["Checking release", "Downloading", "Verifying signature", "Installing", "Restarting service"];
export function useUpdates(relay?: string, observed?: string | null) {
	const [data, set] = useState<Info>();
	const [error, fail] = useState("");
	const [pending, busy] = useState("");
	const [checked, stamp] = useState<Date>();
	const [target, expect] = useState("");
	const [finished, finish] = useState("");
	const lock = useRef(false);
	const index = stages.indexOf(data?.stage ?? "");
	const running = index >= 0 || !!target;
	const serial = useRef(0);
	useEffect(() => {
		if (!target || target !== observed || !relay) return;
		++serial.current;
		lock.current = false;
		busy("");
		set(undefined);
		finish("Updated to " + observed);
		expect("");
		stamp(undefined);
		fail("");
	}, [target, observed, relay]);
	async function send(action: string, version?: string, seconds?: number) {
		if (lock.current && action === "info") return;
		lock.current = true;
		const id = ++serial.current;
		if (action !== "info") {
			busy(action);
			fail("");
			finish("");
		}
		try {
			const result = await call<Info>("manage", { relay, action, version, seconds, confirm: !!version });
			if (serial.current !== id) return;
			if (action === "check") stamp(new Date());
			if (version) expect(version);
			if (result.stage === "reopen" && !relay) {
				finish("Restart requested · Reopen with plugover ui --relay");
				expect("");
				fail("");
			} else if (result.stage === "failed" && action !== "check") {
				fail(result.failure || "Update failed");
				expect("");
			} else if (target && result.stage === "idle" && target === result.current) {
				finish("Updated to " + result.current);
				expect("");
				stamp(undefined);
				fail("");
			} else fail("");
			set((old) =>
				(action === "info" || action === "reconnect_interval") && result.current === old?.current
					? { ...old, ...result }
					: result,
			);
		} catch (e) {
			if (serial.current === id) {
				const message = (e as Error).message;
				if (!relay && running && message.includes("403")) {
					set(undefined);
					expect("");
					stamp(undefined);
					fail("The service restarted. Open the panel again with plugover ui.");
				} else fail(message);
			}
		} finally {
			if (serial.current === id) {
				lock.current = false;
				busy("");
			}
		}
	}
	useEffect(() => {
		if (!running) return;
		const start = Date.now();
		const t = setInterval(() => {
			if (Date.now() - start > 760000) {
				clearInterval(t);
				expect("");
				set(undefined);
				fail("Could not verify the installed version. Reopen Plugover.");
				return;
			}
			void send("info");
		}, 1150);
		return () => clearInterval(t);
	}, [running, target, relay]);
	return { data, checked, pending, error, send, index, running, finished };
}

export function UpdatePanel({
	updates,
	current,
	hint,
	name,
	remote = false,
}: {
	updates: ReturnType<typeof useUpdates>;
	current?: string;
	hint?: string;
	name: string;
	remote?: boolean;
}) {
	const { data, checked, pending, error, send, index, running, finished } = updates;
	const [choice, choose] = useState<{ action: string; version: string }>();
	const latest = data?.available ? data.latest : data?.latest ? undefined : hint;
	useEffect(() => {
		if (!data && !running && !error) void send("info");
	}, [data, running, error]);
	const active = !!pending || running;
	const summary = running
		? error
			? remote
				? "Waiting for relay…"
				: "Service restarting · Reopen with plugover ui"
			: (titles[index] ?? "Waiting for service…")
		: pending === "check"
			? "Checking GitHub…"
			: finished || (latest ? "Version " + latest + " available" : checked ? "Up to date" : "Installed version");
	return (
		<>
			<div className="row">
				<img className="app-mark" src={mark} alt="" />
				<div className="grow">
					<strong>Plugover {data?.current ?? current}</strong>
					<small role="status">
						{summary}
						{!active && checked && !error && " · Checked " + checked.toLocaleTimeString()}
					</small>
				</div>
				{active ? (
					<Spinner />
				) : (
					<Button variant="secondary" size="sm" onClick={() => send("check")}>
						<RefreshCw />
						{checked ? "Check again" : "Check for updates"}
					</Button>
				)}
			</div>
			{running && (
				<div className="install-progress" aria-label="Update progress">
					{stages.map((s, i) => (
						<span key={s} data-lit={i <= index} />
					))}
				</div>
			)}
			{error && !running && (
				<p role="alert" className="notice">
					{error}
				</p>
			)}
			{!running && latest && (
				<div className="release-line">
					<a
						className="external"
						target="_blank"
						rel="noreferrer"
						href={"https://github.com/wiktorekdev/plugover/releases/tag/v" + encodeURIComponent(latest)}
					>
						What’s new in {latest} ↗
					</a>
					{data?.available &&
						(data.packaged ? (
							<small>Update with your package manager.</small>
						) : !data.installable ? (
							<small>Run setup on this computer to enable updates.</small>
						) : (
							<Button size="sm" disabled={active} onClick={() => choose({ action: "install", version: latest })}>
								<Download />
								Install update
							</Button>
						))}
				</div>
			)}
			{!active && data?.rollback && (
				<div className="release-line">
					<small>Previous version</small>
					<Button variant="secondary" size="sm" onClick={() => choose({ action: "rollback", version: data.rollback! })}>
						<Undo2 />
						Roll back to {data.rollback}
					</Button>
				</div>
			)}
			{choice && (
				<Sheet
					title={(choice.action === "install" ? "Update " : "Roll back ") + name + " to " + choice.version + "?"}
					subtitle={
						data?.preview
							? "Preview only. This simulates the update without installing software."
							: "The service will restart. Active devices may disconnect."
					}
					close={() => choose(undefined)}
				>
					<div className="actions">
						<Button
							onClick={() => {
								choose(undefined);
								void send(choice.action, choice.version);
							}}
						>
							{choice.action === "install" ? "Update now" : "Roll back"}
						</Button>
						<Button variant="secondary" onClick={() => choose(undefined)}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</>
	);
}
