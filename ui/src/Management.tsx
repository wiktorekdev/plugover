import { useState, useEffect, useCallback } from "react";
import { toast } from "sonner";
import {
	Search,
	Server,
	CircleAlert,
	Copy,
	Download,
	KeyRound,
	Monitor,
	Radio,
	RefreshCw,
	ShieldCheck,
	Stethoscope,
	Usb,
} from "lucide-react";
import { KIND_ICON } from "./icons";
import { type Status, call } from "./api";
import { Button, Spinner, Switch } from "./controls";

function useRequest<T>(op: string, auto = true, poll = 0) {
	const [data, setData] = useState<T>();
	const [error, setError] = useState("");
	const [busy, setBusy] = useState(false);
	const load = useCallback(async () => {
		setBusy(true);
		try {
			setData(await call<T>(op, {}));
			setError("");
		} catch (e) {
			setError((e as Error).message);
		} finally {
			setBusy(false);
		}
	}, [op]);
	useEffect(() => {
		if (!auto) return;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		async function run() {
			await load();
			if (!stopped && poll) timer = setTimeout(run, poll);
		}
		void run();
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	}, [auto, load, poll]);
	return {
		data,
		load,
		busy,
		notice: error ? (
			<p className="notice" role="alert">
				{error}
			</p>
		) : busy && !data ? (
			<Spinner />
		) : null,
	};
}
function useAction() {
	const [pending, setPending] = useState(false);
	const [problem, setProblem] = useState("");
	async function perform(action: () => Promise<void>) {
		setPending(true);
		setProblem("");
		try {
			await action();
		} catch (e) {
			setProblem((e as Error).message);
		} finally {
			setPending(false);
		}
	}
	return {
		pending,
		perform,
		problem: problem && (
			<div className="notice" role="alert">
				{problem}
			</div>
		),
	};
}

type LogItem = { at: number; kind: string; message: string; slot: [string, string] | null };
export function ActivityLog({ status }: { status: Status }) {
	const { data, notice, load, busy } = useRequest<{ events: LogItem[] }>("activity", true, 5000);
	const [filter, setFilter] = useState("all");
	const [query, setQuery] = useState("");
	const [period, setPeriod] = useState(0);
	const since = period ? Date.now() / 1000 - period : 0;
	const names = new Map(status.relays.map((r) => [r.id, r.name]));
	const events = data?.events.filter((e) => {
		const [id, port] = e.slot ?? [];
		return (
			(filter === "all" || filter === e.kind) &&
			e.at >= since &&
			[e.message, e.kind, id, id && names.get(id), port && "Port " + port]
				.join(" ")
				.toLowerCase()
				.includes(query.trim().toLowerCase())
		);
	});
	return (
		<>
			<div className="actions filters">
				<label>
					<Search />
					<input
						type="search"
						aria-label="Search activity"
						placeholder="Search events, relays or ports"
						value={query}
						onChange={(e) => setQuery(e.target.value)}
					/>
				</label>
				<select aria-label="Filter events" value={filter} onChange={(e) => setFilter(e.target.value)}>
					<option value="all">All events</option>
					<option value="device">Devices</option>
					<option value="relay">Relays</option>
					<option value="stream">Streams</option>
					<option value="error">Errors</option>
				</select>
				<select aria-label="Time range" value={period} onChange={(e) => setPeriod(Number(e.target.value))}>
					<option value={0}>All time</option>
					<option value={300}>Last 5 minutes</option>
					<option value={3600}>Last hour</option>
					<option value={86400}>Last 24 hours</option>
				</select>
				<Button variant="secondary" size="icon" aria-label="Refresh activity" disabled={busy} onClick={load}>
					<RefreshCw />
				</Button>
			</div>
			{notice}
			{events && (
				<div className="panel">
					{!events.length && (
						<div className="empty">
							{data?.events.length ? (
								<>
									No matching events.{" "}
									<button
										className="link"
										onClick={() => {
											setFilter("all");
											setPeriod(0);
											setQuery("");
										}}
									>
										Clear filters
									</button>
								</>
							) : (
								"No events yet."
							)}
						</div>
					)}
					{events.map((e, i) => {
						const Icon =
							e.kind === "error" ? CircleAlert : e.kind === "stream" ? Radio : e.kind === "relay" ? Server : Usb;
						const time = new Date(1000 * e.at);
						return (
							<div className="row event" key={i}>
								<div className="tile" data-kind={e.kind}>
									<Icon />
								</div>
								<div className="grow event-content">
									<span>{e.message}</span>
									<small className="first-letter:uppercase">
										{e.kind}
										{e.slot && " · " + (names.get(e.slot[0]) ?? e.slot[0]) + " · Port " + e.slot[1]}
									</small>
								</div>
								<time dateTime={time.toISOString()}>
									{time.toLocaleTimeString()}
									<small>{time.toLocaleDateString()}</small>
								</time>
							</div>
						);
					})}
				</div>
			)}
		</>
	);
}

export function Diagnostics({ embedded, status }: { embedded: boolean; status?: Status }) {
	const { data, load, busy, notice } = useRequest<{ healthy: boolean; report: string }>("diagnose", false);
	const checks =
		data?.report
			.split(/\r?\n/)
			.map((line) => line.trim())
			.filter((line) => /^[✓!✗] /.test(line)) ?? [];
	const issues = checks.filter((line) => !line.startsWith("✓"));
	return (
		<div className="split-view">
			<section className="panel">
				<div className="row">
					<div className="tile">
						<Stethoscope />
					</div>
					<div className="grow">
						<h2>System check</h2>
						{embedded ? (
							<small>Run diagnostics in the standalone app.</small>
						) : data ? (
							<small className={data.healthy && !issues.length ? "text-success" : "text-warn"}>
								{issues.length ? issues.length + " flagged" : data.healthy ? "Passed" : "Action needed"}
							</small>
						) : (
							status && (
								<small>
									{status.host} · Plugover {status.version}
								</small>
							)
						)}
					</div>
					{!embedded && (
						<Button disabled={busy} onClick={load}>
							{busy ? <Spinner /> : <RefreshCw />}
							{data ? "Run again" : "Run diagnostics"}
						</Button>
					)}
				</div>
				{notice}
				{data && (
					<>
						{issues.map((line, i) => (
							<div className="row" key={i}>
								<CircleAlert className="text-warn shrink-0" />
								<span className="grow">{line.slice(2)}</span>
							</div>
						))}
						<div className="row">
							<details className="grow" key={data.report} open={!data.healthy && !issues.length}>
								<summary className="cursor-pointer">
									Full report{checks.length > 0 && " · " + checks.length + " checks"}
								</summary>
								<pre>{data.report}</pre>
								<small>Review device names and addresses before sharing.</small>
							</details>
							<Button
								variant="secondary"
								onClick={async () => {
									try {
										await navigator.clipboard.writeText(data.report);
										toast.success("Report copied");
									} catch {
										toast.error("Open the report and copy it manually");
									}
								}}
							>
								<Copy />
								Copy report
							</Button>
						</div>
					</>
				)}
			</section>
			{!!status?.relays.length && (
				<div className="flow-list">
					{status.relays.map((r) => (
						<section className="panel" key={r.id}>
							<div className="row">
								<div className="tile">
									<Server />
								</div>
								<div className="grow">
									<h2>{r.name}</h2>
									<small>
										{r.address}
										{r.version && " · Plugover " + r.version}
									</small>
								</div>
								<span className={r.online ? "badge" : "badge offline"}>{r.online ? "Online" : "Offline"}</span>
							</div>
							{r.error && <p className="notice">{r.error}</p>}
							{r.devices.map((d) => {
								const Icon = KIND_ICON[d.kind] ?? Usb;
								const issue = d.error || d.route_error || d.no_force_feedback?.advice || d.blocked;
								return (
									<div className="row" key={d.busid}>
										<Icon className="mx-2 shrink-0 text-muted-foreground" />
										<div className="grow">
											{d.title}
											<small>Port {d.busid}</small>
											{issue && <p className="text-warn">{issue}</p>}
											{d.history.drops > 0 && (
												<small>
													Disconnects · {d.history.drops}
													{d.history.last_drop && " · Last " + new Date(d.history.last_drop * 1000).toLocaleString()}
												</small>
											)}
											{d.history.last_error && d.history.last_error !== issue && (
												<details className="mt-1 text-muted-foreground text-xs">
													<summary className="cursor-pointer">
														Last error
														{d.history.last_error_at &&
															" · " + new Date(d.history.last_error_at * 1000).toLocaleString()}
													</summary>
													{d.history.last_error}
												</details>
											)}
										</div>
										{issue ? (
											<CircleAlert className="text-warn" />
										) : (
											r.online && (
												<span className={d.state === "here" ? "badge" : "dim"}>
													{d.state === "here" ? "Connected" : d.state === "elsewhere" ? "In use" : "Available"}
												</span>
											)
										)}
									</div>
								);
							})}
						</section>
					))}
				</div>
			)}
		</div>
	);
}

type AppInfo = {
	id: string;
	title: string;
	editable?: boolean;
	enabled: boolean;
	automatic?: boolean;
	flatpak: boolean;
};
export function Integrations({ status, embedded }: { status: Status; embedded: boolean }) {
	const { data, notice, load, busy } = useRequest<{ apps: AppInfo[] }>("integrations", !embedded);
	const { perform, pending, problem } = useAction();
	return (
		<div className="split-view">
			<div className="panel padded stack">
				<h2>
					<Radio />
					Stream detection
				</h2>
				<p>
					{status.session
						? "Active sources: " + status.sessions.join(", ")
						: status.watching
							? "Listening for streams"
							: "No active stream"}
				</p>
				<small>
					punktfunk reports sessions through its optional plugin. Steam Remote Play and Parsec are detected from local
					logs where available.
				</small>
			</div>
			{embedded ? (
				<p>Open Plugover on the host to edit streaming integrations.</p>
			) : (
				<div className="flow-list">
					<div className="spread">
						<h2>Installed apps</h2>
						<Button variant="secondary" disabled={busy || pending} onClick={load}>
							<RefreshCw />
							Scan again
						</Button>
					</div>
					{notice}
					{problem}
					<div className="panel">
						{data?.apps.length === 0 && (
							<div className="empty">No compatible configurations found. Start Sunshine once, then scan again.</div>
						)}
						{data?.apps.map((a) => (
							<div className="row" key={a.id + String(a.flatpak)}>
								<div className="tile">
									<Monitor />
								</div>
								<div className="grow">
									<strong>{a.title}</strong>
									<small>
										{a.automatic
											? "Automatic · Experimental"
											: a.editable
												? "Start and stop devices with a stream"
												: "Configuration unavailable"}
									</small>
								</div>
								{a.automatic ? (
									<span className="badge">Detected</span>
								) : (
									<Switch
										aria-label={"Stream hook for " + a.title}
										checked={a.enabled}
										disabled={!a.editable || pending}
										onCheckedChange={(enable) =>
											perform(async () => {
												await call("integration", { id: a.id, flatpak: a.flatpak, enable });
												await load();
												toast.success("Restart " + a.title + " to apply the change");
											})
										}
									/>
								)}
							</div>
						))}
					</div>
					<p className="hint">
						Restart the app after changing its stream commands. Plugover backs up the original settings.
					</p>
				</div>
			)}
		</div>
	);
}

type Release = { latest: string; available: boolean; packaged: boolean };
export function Updates({ current, update }: { current?: string; update?: string | null }) {
	const { data, notice, load, busy } = useRequest<Release>("release", false);
	const { pending, perform, problem } = useAction();
	const [confirm, setConfirm] = useState(false);
	const [done, setDone] = useState(false);
	return (
		<div className="panel padded stack update-panel">
			<h2>
				<ShieldCheck />
				Plugover {current}
			</h2>
			<p>
				{data
					? data.available
						? "Version " + data.latest + " is available."
						: "You have the latest release."
					: update
						? "Version " + update + " is available."
						: "Check GitHub for a newer release."}
			</p>
			{notice}
			{problem}
			{data?.packaged && <p>Use your package manager to update this installation.</p>}
			{done ? (
				<p>Update finished. Reopen Plugover to use the new version.</p>
			) : (
				<>
					{confirm && (
						<p className="notice">
							Updating can interrupt active devices. If the service restarts, reopen Plugover to verify the version.
						</p>
					)}
					<div className="actions">
						<Button
							disabled={busy || pending}
							variant="secondary"
							onClick={() => {
								setConfirm(false);
								void load();
							}}
						>
							<RefreshCw />
							Check for updates
						</Button>
						{data?.available && !data.packaged && (
							<Button
								disabled={pending || busy}
								onClick={() =>
									confirm
										? perform(async () => {
												try {
													await call("install", { confirm: true });
													setDone(true);
												} catch (e) {
													if (e instanceof TypeError)
														throw new Error(
															"The installer may have restarted the service. Reopen Plugover and check the version before trying again.",
														);
													throw e;
												}
											})
										: setConfirm(true)
								}
							>
								{pending ? <Spinner /> : <Download />}
								{pending ? "Updating…" : confirm ? "Confirm installation" : "Install update"}
							</Button>
						)}
						{confirm && !pending && (
							<Button variant="ghost" onClick={() => setConfirm(false)}>
								Cancel
							</Button>
						)}
					</div>
				</>
			)}
			<small>Updates keep your pairings and settings. You may need administrator access.</small>
		</div>
	);
}

type LocalInfo = {
	name: string;
	version: string;
	port: number;
	share: string[] | null;
	hosts: { id: string; name: string }[];
	devices: { id: string; title: string; busid: string; blocked?: string }[];
};
export function LocalRelay() {
	const { data, notice, load, busy } = useRequest<LocalInfo>("local_relay");
	const { pending, perform, problem } = useAction();
	const [code, setCode] = useState("");
	useEffect(() => {
		if (!code) return;
		const timer = setTimeout(() => setCode(""), 15 * 60 * 1000);
		return () => clearTimeout(timer);
	}, [code]);
	const [remove, setRemove] = useState("");
	const [selected, setSelected] = useState<string[] | null | undefined>();
	if (!data)
		return (
			<>
				{notice}
				<Button onClick={load}>Try again</Button>
			</>
		);
	const draft = selected === undefined ? data.share : selected;
	const ids = [...new Set([...data.devices.filter((d) => !d.blocked).map((d) => d.id), ...(data.share ?? [])])];
	return (
		<>
			<div className="split-view">
				<div className="flow-list">
					<div className="panel padded stack">
						<h2>
							<Radio />
							{data.name}
						</h2>
						<p>
							Plugover {data.version} · TCP {data.port}
						</p>
						<div className="actions">
							<Button
								disabled={pending}
								onClick={() =>
									perform(async () => {
										setCode((await call<{ code: string }>("code", {})).code);
									})
								}
							>
								<KeyRound />
								Generate pairing code
							</Button>
							<Button
								disabled={busy || pending}
								variant="secondary"
								onClick={() => {
									setSelected(undefined);
									void load();
								}}
							>
								Refresh
							</Button>
						</div>
						{code && (
							<div>
								<strong className="code">{code}</strong>
								<p>Enter this code on the host within 15 minutes. It works once on your local network or VPN.</p>
							</div>
						)}
					</div>
					{notice}
					{problem}
					<section>
						<h2 className="section-head">Paired hosts</h2>
						<div className="panel">
							{!data.hosts.length && <p className="empty">Generate a code to pair your first host.</p>}
							{data.hosts.map((h) => (
								<div className="row" key={h.id}>
									<Monitor />
									<div className="grow">
										{h.name}
										<small>{h.id}</small>
									</div>
									<Button
										variant="destructive"
										disabled={pending}
										onClick={() =>
											remove === h.id
												? perform(async () => {
														await call("unpair_host", { id: h.id });
														setRemove("");
														await load();
													})
												: setRemove(h.id)
										}
									>
										{remove === h.id ? "Confirm removal" : "Unpair"}
									</Button>
									{remove === h.id && (
										<Button variant="ghost" onClick={() => setRemove("")}>
											Cancel
										</Button>
									)}
								</div>
							))}
						</div>
					</section>
				</div>
				<section>
					<h2 className="section-head">USB sharing</h2>
					<div className="panel">
						<div className="row">
							<div className="grow">
								<strong>Share all eligible devices</strong>
								<small>Includes future devices. Hubs and storage stay local.</small>
							</div>
							<Switch
								aria-label="Share all eligible devices"
								checked={draft === null}
								disabled={pending}
								onCheckedChange={(on) => setSelected(on ? null : ids)}
							/>
						</div>
						{ids.map((id) => (
							<div className="row" key={id}>
								<div className="tile">
									<Usb />
								</div>
								<div className="grow">
									{data.devices.find((d) => d.id === id)?.title ?? "Unplugged model"}
									<small>{id} · All matching devices</small>
								</div>
								<Switch
									checked={draft === null || draft.includes(id)}
									aria-label={"Share " + id}
									disabled={draft === null || pending}
									onCheckedChange={(on) => setSelected(on ? [...(draft ?? []), id] : draft?.filter((k) => k !== id))}
								/>
							</div>
						))}
						{data.devices
							.filter((d) => d.blocked)
							.map((d) => (
								<div className="row" key={d.busid}>
									{d.title}
									<small>{d.blocked}</small>
								</div>
							))}
						{selected !== undefined && (
							<div className="row">
								<Button
									disabled={pending}
									onClick={() =>
										perform(async () => {
											await call("sharing", { share: selected, previous: data.share });
											setSelected(undefined);
											await load();
											toast.success("Sharing saved");
										})
									}
								>
									Save sharing
								</Button>
								<Button variant="ghost" disabled={pending} onClick={() => setSelected(undefined)}>
									Cancel
								</Button>
							</div>
						)}
					</div>
				</section>
			</div>
		</>
	);
}
