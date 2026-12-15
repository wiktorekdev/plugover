import { LogSearch } from "./LogSearch";
import { portLabel } from "./port";
import { useState } from "react";
import { Radio, Server, Usb, CircleAlert, Search, RefreshCw, Pause, Play, ChevronRight, Copy } from "lucide-react";
import { toast } from "sonner";
import { useRequest } from "./Management";
import { Button, LoadingRows, Select, Sheet } from "./controls";
import {
	matchActivity,
	setFilter,
	tokens,
	type Field,
	groups,
	periods,
	type LogItem,
	type LogRow,
} from "./activity-filter";
import { KIND_LABEL, type Status } from "./api";

const icons = { stream: Radio, relay: Server, device: Usb, error: CircleAlert };
export function useActivity(visible: boolean, interval: number) {
	const [paused, pause] = useState(false);
	const [query, search] = useState("");
	const request = useRequest<{ events: LogItem[] }>("activity", visible && !paused, interval);
	return { paused, pause, query, search, request };
}
export function ActivityLog({ status, log }: { status: Status; log: ReturnType<typeof useActivity> }) {
	const {
		paused,
		pause,
		query,
		search,
		request: { data, load, busy, error },
	} = log;
	const now = Date.now() / 1000;
	const relays = new Map(status.relays.map((r) => [r.id, r]));
	const rows: LogRow[] = (data?.events ?? []).map((e) => {
		const [id, port] = e.slot ?? [];
		const relay = id ? relays.get(id) : undefined;

		return { ...e, relay: e.relay ?? relay?.name ?? id ?? "", port: port ?? "", device: e.device ?? "" };
	});
	const [event, detail] = useState<LogRow>();
	const filter = (key: Field, value: string) => search(setFilter(query, key, value));
	const parts = tokens(query);
	const active = parts.find((p) => p.field === "type")?.value.toLowerCase();
	const period = parts.find((p) => p.field === "since")?.value.toLowerCase();
	const results = rows.filter(matchActivity(query, now));
	return (
		<div className="activity">
			<div className="log-tools">
				<LogSearch query={query} search={search} rows={rows} />
				<Select
					aria-label="Time range"
					value={period && Object.hasOwn(periods, period) ? period : "all"}
					onValueChange={(v) => filter("since", v === "all" ? "" : v)}
				>
					<option value="all">All time</option>
					<option value="15m">Last 15 minutes</option>
					<option value="1h">Last hour</option>
					<option value="24h">Last 24 hours</option>
					<option value="7d">Last 7 days</option>
				</Select>
				<Button
					variant="secondary"
					disabled={!data}
					aria-label={paused ? "Resume activity" : "Pause activity"}
					onClick={() => pause(!paused)}
				>
					{paused ? <Play /> : <Pause />}
					{paused ? "Resume" : "Pause"}
				</Button>
				<Button size="icon" variant="ghost" disabled={busy} aria-label="Refresh activity" onClick={load}>
					<RefreshCw className={busy ? "animate-spin" : ""} />
				</Button>
			</div>
			<div className="log-kinds">
				{Object.entries(groups).map(([key, title]) => {
					const Icon = icons[key as keyof typeof icons];
					return (
						<button key={key} aria-pressed={active === key} onClick={() => filter("type", key === active ? "" : key)}>
							<Icon />
							{title}
							<span>{data ? rows.filter((e) => e.kind === key).length : "–"}</span>
						</button>
					);
				})}
				<small>
					{error
						? "Unavailable"
						: !data
							? "Loading events…"
							: (paused ? "Paused" : "Live") + " · " + results.length + " of " + rows.length}
				</small>
			</div>
			{error && (
				<p role="alert" className="notice">
					{error}
				</p>
			)}
			{!data && !error ? (
				<LoadingRows label="Loading events" count={4} />
			) : data && !results.length ? (
				<div className="empty-note">
					<Search />
					{query ? "No events match these filters." : "No activity since the host started."}
					{query && (
						<Button variant="connect" size="sm" onClick={() => search("")}>
							Clear filters
						</Button>
					)}
				</div>
			) : (
				<div className="log-list">
					{results.map((e, i) => {
						const Icon = icons[e.kind as keyof typeof icons] ?? Usb;
						const time = new Date(e.at * 1000),
							day = time.toDateString();

						return (
							<div key={e.at + "-" + i}>
								{(!i || new Date(results[i - 1].at * 1000).toDateString() !== day) && (
									<h3>{day === new Date().toDateString() ? "Today" : day}</h3>
								)}
								<div className="log-row" data-kind={e.kind}>
									<time title={time.toLocaleString()}>{time.toLocaleTimeString([], { hour12: false })}</time>
									<Icon />
									<button className="log-summary" onClick={() => detail(e)}>
										<strong>{e.device && e.kind === "device" ? e.device : e.message}</strong>
										<small>
											{[
												e.device && e.kind === "device" ? e.message : null,
												e.sources?.join(", "),
												e.total !== undefined ? e.total + " devices" : null,
												e.latency && e.latency.average.toFixed(1) + " ms",
											]
												.filter(Boolean)
												.join(" · ")}
										</small>
									</button>
									<div>
										{e.device && e.kind !== "device" && !e.message.includes(e.device) && (
											<button title="Filter by device" onClick={() => filter("device", e.device)}>
												{e.device}
											</button>
										)}
										{e.relay && <button onClick={() => filter("relay", e.relay)}>{e.relay}</button>}
										{e.port && <button onClick={() => filter("port", e.port)}>{e.port}</button>}
									</div>
									<Button variant="ghost" size="icon" aria-label={"Details for " + e.message} onClick={() => detail(e)}>
										<ChevronRight />
									</Button>
								</div>
							</div>
						);
					})}
				</div>
			)}
			{event && (
				<EventDetails
					event={event}
					close={() => detail(undefined)}
					filter={(key, value) => {
						filter(key, value);
						detail(undefined);
					}}
				/>
			)}
		</div>
	);
}
function EventDetails({
	event: e,
	close,
	filter,
}: {
	event: LogRow;
	close: () => void;
	filter: (key: Field, value: string) => void;
}) {
	const at = new Date(e.at * 1000).toLocaleString();
	const facts: [string, string | undefined, Field?][] = [
		["Event type", e.kind, "type"],
		["Device", e.device, "device"],
		["Category", e.category && KIND_LABEL[e.category]],
		["Model ID", e.model, "model"],
		["Relay", e.relay, "relay"],
		["Relay address", e.address],
		["Relay version", e.version],
		[
			"Devices",
			e.total !== undefined && e.available !== undefined ? e.available + " of " + e.total + " shared" : undefined,
		],
		["Connection", e.port && portLabel(e.port)],
		["Port ID", e.port, "port"],
		["Stream source", e.sources?.join(", "), e.sources?.length === 1 ? "source" : undefined],
		["Applies to", e.scope],
		["Timing", e.mode && { always: "Always", session: "During streams", auto: "Automatic" }[e.mode]],
		["Round trip", e.latency && e.latency.average.toFixed(2) + " ms"],
		["Jitter", e.latency && e.latency.jitter.toFixed(2) + " ms"],
	];
	const present = facts.filter(([, v]) => v);
	const text = [at, e.message, ...present.map(([k, v]) => k + " · " + v)].join("\n");
	return (
		<Sheet title="Event details" subtitle={at} close={close}>
			<strong>{e.message}</strong>
			<dl className="event-facts">
				{present.map(([key, value, f]) => (
					<div key={key}>
						<dt>{key}</dt>
						<dd>
							{f && value ? (
								<button title={"Filter by " + key.toLowerCase()} onClick={() => filter(f, value)}>
									{value}
									<Search />
								</button>
							) : (
								value
							)}
						</dd>
					</div>
				))}
			</dl>
			<Button
				variant="secondary"
				onClick={() =>
					toast.promise(
						Promise.resolve().then(() => navigator.clipboard.writeText(text)),
						{ success: "Event copied", error: "Clipboard unavailable" },
					)
				}
			>
				<Copy />
				Copy event
			</Button>
		</Sheet>
	);
}
