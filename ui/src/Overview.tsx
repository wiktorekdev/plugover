import { useId, useState } from "react";
import { LockKeyhole, WifiOff, Usb, Radio, Server, Monitor } from "lucide-react";
import { toast } from "sonner";
import { call, type Status, type Latency, type Relay, type Device, steady } from "./api";
import { KIND_ICON } from "./icons";
import { Button, Spinner } from "./controls";

type Samples = { status: Status; history: Map<string, Latency[]> };
function Chart({ points }: { points: number[] }) {
	const id = useId();
	if (points.length < 2) return <div className="collect">Waiting for samples…</div>;
	const peak = Math.max(1, ...points) * 1.15;
	const path = points
		.map((y, i) => (i ? "L" : "M") + (i * 500) / (points.length - 1) + " " + (94 - (88 * y) / peak))
		.join(" ");
	return (
		<svg
			className="plot"
			viewBox="0 0 500 100"
			preserveAspectRatio="none"
			role="img"
			aria-label={"Latency readings in milliseconds: " + points.map((n) => n.toFixed(1)).join(", ")}
		>
			<defs>
				<linearGradient id={id} x1="0" x2="0" y1="0" y2="1">
					<stop stopColor="currentColor" stopOpacity=".32" />
					<stop offset="1" stopColor="currentColor" stopOpacity="0" />
				</linearGradient>
			</defs>
			<path d={path + " L500 100H0Z"} fill={"url(#" + id + ")"} />
			<path d="M0 25H500M0 50H500M0 75H500" stroke="var(--line)" strokeDasharray="3 5" />
			<path
				d={path}
				fill="none"
				stroke="currentColor"
				strokeWidth="2"
				vectorEffect="non-scaling-stroke"
				strokeLinejoin="round"
			/>
		</svg>
	);
}

function LinkPanel({ relay: r, points, host }: { relay: Relay; points: number[]; host: string }) {
	const latency = r.online ? r.latency : null;
	return (
		<section className="panel link-panel">
			<Route r={r} host={host} />
			{latency ? (
				<>
					<div className="metrics">
						<div>
							<small>Round trip</small>
							<strong>
								{latency.average.toFixed(1)} <em>ms</em>
							</strong>
						</div>
						<div>
							<small>Jitter</small>
							<strong>
								{latency.jitter.toFixed(1)} <em>ms</em>
							</strong>
						</div>
						<span className={steady(latency) ? "badge" : "notice"}>{steady(latency) ? "Steady" : "Unsteady"}</span>
					</div>
					<Chart points={points} />
				</>
			) : (
				<p className="hint">{r.online ? "Measuring the link…" : (r.error ?? "Waiting for the relay")}</p>
			)}
		</section>
	);
}

function Route({ r, host }: { r: Relay; host: string }) {
	return (
		<div className="route">
			<div className="node" title={r.address}>
				<Server />
				<span>
					{r.name}
					<small>Relay</small>
				</span>
			</div>
			<div className={r.online ? "wire live" : "wire"}>
				{r.online ? <LockKeyhole aria-label="Encrypted" /> : <WifiOff aria-label="Offline" />}
			</div>
			<div className="node">
				<Monitor />
				<span>
					{host}
					<small>Host</small>
				</span>
			</div>
		</div>
	);
}

function MetricPlot({ label, points }: { label: string; points: number[] }) {
	return (
		<section className="panel padded metric-plot">
			<h2>{label}</h2>
			<div className="metrics">
				<strong>
					{points[points.length - 1].toFixed(1)} <em>ms</em>
				</strong>
			</div>
			<Chart points={points} />
			<div className="spread">
				<small>Min {Math.min(...points).toFixed(1)} ms</small>
				<small>Max {Math.max(...points).toFixed(1)} ms</small>
			</div>
		</section>
	);
}

export function Quality({ status, history }: Samples) {
	if (!status.relays.length) return <p>Pair a relay to measure the connection.</p>;
	return (
		<>
			{status.relays.map((r) => {
				const samples = history.get(r.id) ?? [];
				if (!r.online || !r.latency) return <LinkPanel key={r.id} relay={r} host={status.host} points={[]} />;
				const stable = steady(r.latency);
				return (
					<section key={r.id} className="network">
						<div className="panel padded">
							<Route r={r} host={status.host} />
							<div className="spread mt-4">
								<small>
									{r.address} · {samples.length} {samples.length === 1 ? "reading" : "readings"}
								</small>
								<span className={stable ? "badge" : "badge offline"}>{stable ? "Steady" : "Unsteady"}</span>
							</div>
							{!stable && <p className="notice">Try Ethernet on both computers to reduce latency spikes.</p>}
						</div>
						{samples.length > 0 && (
							<div className="plots">
								<MetricPlot label="Round trip" points={samples.map((p) => p.average)} />
								<MetricPlot label="Jitter" points={samples.map((p) => p.jitter)} />
							</div>
						)}
					</section>
				);
			})}
		</>
	);
}

function QuickDevice({ device: d, relay, refresh }: { device: Device; relay: Relay; refresh: () => Promise<void> }) {
	const [busy, setBusy] = useState(false);
	const here = d.state === "here";
	const Icon = KIND_ICON[d.kind] ?? Usb;
	async function change() {
		setBusy(true);
		try {
			await call(here ? "detach" : "attach", { relay: relay.id, busid: d.busid, take: false });
			toast.success(here ? "Returned " + d.title : "Connected " + d.title);
		} catch (e) {
			toast.error((e as Error).message);
		} finally {
			await refresh();
			setBusy(false);
		}
	}
	return (
		<div className="unit">
			<div className="tile">
				<Icon aria-hidden />
			</div>
			<div className="device-title">
				<strong>{d.title}</strong>
				<small>
					{relay.name} · {d.busid}
					{d.battery && " · " + d.battery.percent + "%" + (d.battery.charging ? " charging" : "")}
				</small>
				{d.error && <small className="text-destructive">{d.error}</small>}
			</div>
			{d.state === "elsewhere" ? (
				<span className="occupied">In use by {d.lent_to}</span>
			) : (
				<>
					<span className={here ? "badge" : "dim"}>{here ? "Connected" : "Available"}</span>
					<Button variant={here ? "secondary" : "primary"} size="sm" onClick={change} disabled={busy}>
						{busy ? <Spinner /> : here ? "Return" : "Connect"}
					</Button>
				</>
			)}
		</div>
	);
}

export function Overview({
	status,
	history,
	refresh,
	go,
}: Samples & { refresh: () => Promise<void>; go: (page: "Devices" | "Network" | "Relays") => void }) {
	const [selected, select] = useState("");
	const relay = status.relays.find((r) => r.id === selected) ?? status.relays.find((r) => r.online) ?? status.relays[0];
	const devices = status.relays.flatMap((r) => r.devices.filter((d) => !d.blocked).map((d) => ({ d, r })));
	const connected = devices.filter(({ d }) => d.state === "here").length;
	return (
		<div className="dashboard">
			<div className="overview">
				<div className="summary">
					<div className="panel stream">
						<h2>
							<Radio />
							Stream
						</h2>
						<p>
							{status.session
								? status.sessions?.join(", ") || "Active"
								: status.watching
									? "Waiting for a stream"
									: "No active stream"}
						</p>
					</div>
					<div className="panel counts">
						<button onClick={() => go("Devices")}>
							<span>
								<Usb />
								Connected
							</span>
							<strong>
								{connected}
								<em> / {devices.length}</em>
							</strong>
						</button>
						<button onClick={() => go("Relays")}>
							<span>
								<Server />
								Relays online
							</span>
							<strong>
								{status.relays.filter((r) => r.online).length}
								<em> / {status.relays.length}</em>
							</strong>
						</button>
					</div>
				</div>
				{relay && (
					<div className="panel connection">
						{status.relays.length > 1 && (
							<select value={relay.id} aria-label="Relay" onChange={(e) => select(e.target.value)}>
								{status.relays.map((r) => (
									<option key={r.id} value={r.id}>
										{r.name}
									</option>
								))}
							</select>
						)}
						<LinkPanel relay={relay} host={status.host} points={history.get(relay.id)?.map((p) => p.average) ?? []} />
					</div>
				)}
			</div>
			<section>
				<div className="spread section-head">
					<h2>USB devices</h2>
					<button className="link" onClick={() => go("Devices")}>
						Manage devices
					</button>
				</div>
				<div className="panel">
					{devices.length ? (
						devices.map(({ d, r }) => (
							<QuickDevice
								key={JSON.stringify([r.id, d.busid, d.id, d.serial])}
								device={d}
								relay={r}
								refresh={refresh}
							/>
						))
					) : (
						<p className="empty">No shared devices available.</p>
					)}
				</div>
				{devices.some(({ d }) => d.no_force_feedback || d.route_error) && (
					<button className="notice" onClick={() => go("Devices")}>
						Check device settings for driver or input errors
					</button>
				)}
			</section>
		</div>
	);
}
