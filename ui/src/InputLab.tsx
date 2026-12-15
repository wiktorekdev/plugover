import { useEffect, useState } from "react";
import { Activity, Crosshair, Orbit, Vibrate } from "lucide-react";
import { Button, Spinner } from "./controls";
import { call, type InputNode } from "./api";
import { stickStats, type Point } from "./measurements";
type Rate = { reports: number; hz?: number; mean: number; jitter: number; p95: number };
type Props = { relay: string; busid: string; node: InputNode; index: number; pad: boolean };
const pct = (v: number) => (v * 100).toFixed(1) + "%";
function Scope({ samples, label, drift, zone }: { samples: Point[]; label: string; drift: boolean; zone: number }) {
	const stats = stickStats(samples);
	const dot = samples.at(-1);
	const zoom = drift && stats.peak <= 0.24 ? 5 : 1;
	const scale = (x: number) => Math.max(-66, Math.min(66, x * 50 * zoom));
	return (
		<div className="scope">
			<strong>{label}</strong>
			<svg viewBox="-70 -70 140 140" aria-label={label + " trace"} role="img">
				<circle r="50" fill="var(--base)" stroke="var(--line)" />
				<circle r="25" fill="none" stroke="var(--line)" strokeDasharray="2 3" />
				{drift && <circle r={zone * 0.5 * zoom} fill="var(--tint)" stroke="var(--violet)" strokeDasharray="2 2" />}
				<path d="M-65 0H65M0-65V65" stroke="var(--line)" />
				{!drift &&
					stats.bins.map((radius, i) => (
						<path
							key={i}
							d="M54 0h4"
							transform={"rotate(" + 10 * i + ")"}
							strokeWidth="3"
							stroke={radius ? "var(--good)" : "var(--line)"}
						/>
					))}
				<polyline
					fill="none"
					stroke="var(--violet)"
					strokeWidth="1.4"
					points={samples.map((v) => scale(v.x) + "," + scale(v.y)).join(" ")}
				/>
				{dot && <circle r="3" cx={scale(dot.x)} cy={scale(dot.y)} fill="var(--good)" />}
			</svg>
			{drift && samples.length > 0 && (
				<small className={stats.peak * 100 > zone ? "danger" : "paired"}>
					{stats.peak * 100 > zone ? "Outside dead zone" : "Inside dead zone"}
				</small>
			)}
			<b>
				{drift
					? "Average " + (dot ? pct(stats.mean) : "—")
					: stats.error === null
						? stats.covered + " / 36 sectors"
						: "Error " + pct(stats.error)}
			</b>
			<small>
				{drift
					? "Peak " + (dot ? pct(stats.peak) : "—") + " · " + zoom + "× zoom"
					: "Peak radius " + (dot ? pct(stats.peak) : "—")}
			</small>
		</div>
	);
}
export function InputLab({ node, relay, busid, index, pad }: Props) {
	const [mode, set] = useState("");
	const [points, trace] = useState<Point[][]>([]);
	const [until, stop] = useState(0);
	const [busy, wait] = useState(false);
	const [rate, result] = useState<Rate>();
	const [level, strength] = useState(5);
	const [zone, setZone] = useState(5);
	const [message, note] = useState("");
	const [error, fail] = useState("");
	const drift = mode === "Drift";
	const axes = node.axes;
	useEffect(() => {
		if (!until) return;
		const t = setTimeout(() => stop(0), Math.max(0, until - Date.now()));
		return () => clearTimeout(t);
	}, [until]);
	useEffect(() => {
		if (!until) return;
		function normalized(code: number) {
			const a = axes.find((a) => a.code === code);
			return a && a.max > a.min ? (2 * (a.value - a.min)) / (a.max - a.min) - 1 : 0;
		}
		trace((old) => [0, 3].map((c, i) => [...(old[i] ?? []), { x: normalized(c), y: normalized(c + 1) }]));
	}, [axes, until]);
	const tools = [
		...(pad
			? ([
					["Drift", Crosshair],
					["Circularity", Orbit],
				] as const)
			: []),
		["Report rate", Activity],
		...(node.feedback && window.self === window.top && !location.pathname.includes("/plugin-ui/")
			? ([["Feedback", Vibrate]] as const)
			: []),
	] as const;
	async function run() {
		fail("");
		note("");
		if (drift || mode === "Circularity") {
			trace([]);
			stop(Date.now() + (drift ? 3000 : 20000));
			return;
		}
		wait(true);
		result(undefined);
		const body = { relay, busid, node: index };
		try {
			if (mode === "Report rate") result(await call<Rate>("measure", body));
			else {
				const r = await call<{ preview?: boolean }>("pulse", { ...body, level, confirm: true });
				note(r.preview ? "Preview · Pulse simulated" : "Pulse sent");
			}
		} catch (e) {
			fail((e as Error).message);
		} finally {
			wait(false);
		}
	}
	return (
		<div className="lab">
			<div className="lab-tools">
				{tools.map(([name, Icon]) => (
					<Button
						key={name}
						disabled={busy}
						size="sm"
						variant={mode === name ? "connect" : "secondary"}
						aria-pressed={mode === name}
						onClick={() => {
							stop(0);
							set(mode === name ? "" : name);
							fail("");
							note("");
							trace([]);
						}}
					>
						<Icon />
						{name}
					</Button>
				))}
			</div>
			{mode && (
				<div className="lab-body">
					<div className="lab-command">
						<small>
							{drift
								? "Release both sticks for 3 seconds."
								: mode === "Circularity"
									? "Slowly trace the outer edge until all sectors light up."
									: mode === "Report rate"
										? "Move a control continuously for 3 seconds. Idle reports may be suppressed."
										: node.feedback === "constant"
											? "The wheel will turn. Keep hands clear. One 180 ms pulse."
											: "One 180 ms vibration."}
						</small>
						<Button size="sm" disabled={busy} onClick={until ? () => stop(0) : run}>
							{busy ? <Spinner /> : null}
							{until ? "Stop" : mode === "Feedback" ? "Send pulse" : mode === "Report rate" ? "Measure" : "Start"}
						</Button>
					</div>
					{drift && (
						<label>
							Dead zone{" "}
							<input
								aria-label="Dead zone"
								type="range"
								min="0"
								max="20"
								value={zone}
								onChange={(e) => setZone(+e.target.value)}
							/>{" "}
							{zone}%
						</label>
					)}
					{mode === "Feedback" && (
						<label>
							Strength{" "}
							<input
								aria-label="Feedback strength"
								type="range"
								min="1"
								max="15"
								value={level}
								onChange={(e) => strength(+e.target.value)}
							/>{" "}
							{level}%
						</label>
					)}
					{(drift || mode === "Circularity") && (
						<div className="scope-grid">
							{[0, 3].map(
								(c, i) =>
									axes.some((a) => a.code === c) &&
									axes.some((a) => a.code === c + 1) && (
										<Scope
											zone={zone}
											key={c}
											label={i ? "Right stick" : "Left stick"}
											samples={points[i] ?? []}
											drift={drift}
										/>
									),
							)}
						</div>
					)}
					{mode === "Report rate" &&
						rate &&
						(rate.hz ? (
							<div className="rate-grid">
								{[
									["Report rate", rate.hz.toFixed(1) + " Hz"],
									["Mean interval", rate.mean.toFixed(2) + " ms"],
									["P95 interval", rate.p95.toFixed(2) + " ms"],
									["Jitter", rate.jitter.toFixed(2) + " ms"],
								].map(([k, v]) => (
									<div key={k}>
										<small>{k}</small>
										<strong>{v}</strong>
									</div>
								))}
							</div>
						) : (
							<small>Too few reports. Move a stick and try again.</small>
						))}
					{message && <small role="status">{message}</small>}
					{error && (
						<p role="alert" className="notice">
							{error}
						</p>
					)}
				</div>
			)}
		</div>
	);
}
