import { useId, useState } from "react";
import type { Latency, Relay } from "./api";
import { percentile } from "./measurements";

export type Sample = { time: number; latency: Latency | null; offline: boolean; devices: string[]; lost: string[] };
export function append(history: Sample[], r: Relay, time: number) {
	const prev = history.at(-1);
	const devices = r.devices.filter((d) => d.state === "here").map((d) => d.busid);
	const lost =
		prev && !prev.offline
			? !r.online
				? ["Relay offline"]
				: prev.devices.filter((id) => !devices.includes(id)).map((id) => "Disconnected " + id)
			: [];
	return [
		...history.filter((p) => p.time > time - 3600000 && p.time < time),
		{ time, latency: r.online ? r.latency : null, offline: !r.online, devices, lost },
	];
}
const clock = (at: number) => new Date(at).toLocaleTimeString([], { hour12: false });
function Plot({
	label,
	samples,
	metric,
	focus,
	hover,
}: {
	label: string;
	samples: Sample[];
	metric: keyof Latency;
	focus?: number;
	hover: (time?: number) => void;
}) {
	const start = samples[0].time,
		end = samples.at(-1)!.time;
	const id = useId();
	const points = samples.flatMap((s) => (s.latency ? [s.latency[metric]] : []));
	// Shown before the first reading too, so the page below does not move when it comes.
	const stat = (of: (values: number[]) => number) => (points.length ? of(points).toFixed(1) : "-");
	const peak = Math.max(1, ...points) * 1.15;
	const x = (t: number) => (500 * (t - start)) / Math.max(1, end - start);
	const y = (value: number) => 94 - (88 * value) / peak;
	const segments: Sample[][] = [];
	samples.forEach((s, i) => {
		if (!s.latency) return;
		if (!i || !samples[i - 1].latency || s.time - samples[i - 1].time > 10000) segments.push([]);
		segments.at(-1)!.push(s);
	});
	const selected =
		focus == null
			? samples.at(-1)!
			: samples.reduce((a, b) => (Math.abs(a.time - focus) < Math.abs(b.time - focus) ? a : b));
	const current = selected.latency?.[metric];
	return (
		<section className="metric">
			<div className="reading">
				<h3>{label}</h3>
				{current != null ? (
					<strong>
						{current.toFixed(1)} <em>ms</em>
					</strong>
				) : (
					<small>{selected.offline ? "Offline" : "Measuring…"}</small>
				)}
				<small>
					P50 {stat((p) => percentile(p, 0.5))} · P95 {stat((p) => percentile(p, 0.95))} · Max{" "}
					{stat((p) => Math.max(...p))} ms
				</small>
			</div>
			<div className="plot-area">
				<svg
					className="plot"
					viewBox="0 0 500 100"
					preserveAspectRatio="none"
					role="img"
					aria-label={
						label +
						" in milliseconds: " +
						points
							.slice(-30)
							.map((n) => n.toFixed(1))
							.join(", ")
					}
					tabIndex={0}
					onPointerMove={(e) => {
						const box = e.currentTarget.getBoundingClientRect();
						hover(start + ((end - start) * (e.clientX - box.left)) / box.width);
					}}
					onPointerLeave={() => hover()}
					onBlur={() => hover()}
					onKeyDown={(e) => {
						if (e.key === "Escape") hover();
						if (["ArrowLeft", "ArrowRight"].includes(e.key)) {
							e.preventDefault();
							hover(
								samples[
									Math.min(
										samples.length - 1,
										Math.max(0, samples.indexOf(selected) + (e.key === "ArrowLeft" ? -1 : 1)),
									)
								].time,
							);
						}
					}}
				>
					<defs>
						<linearGradient id={id} x1="0" x2="0" y1="0" y2="1">
							<stop stopColor="currentColor" stopOpacity=".17" />
							<stop offset="1" stopColor="currentColor" stopOpacity="0" />
						</linearGradient>
					</defs>
					<path d="M0 25H500M0 50H500M0 75H500" stroke="var(--line)" strokeDasharray="3 5" />
					{segments.map((segment) => {
						const path = segment.map((s, i) => (i ? "L" : "M") + x(s.time) + " " + y(s.latency![metric])).join(" ");
						return (
							<g key={segment[0].time}>
								<path
									d={path + " L" + x(segment.at(-1)!.time) + " 100H" + x(segment[0].time) + "Z"}
									fill={"url(#" + id + ")"}
								/>
								<path
									d={path}
									fill="none"
									stroke="currentColor"
									strokeWidth="2"
									vectorEffect="non-scaling-stroke"
									strokeLinejoin="round"
									strokeLinecap="round"
								/>
							</g>
						);
					})}
					{samples
						.filter((s) => s.lost.length)
						.map((s) => (
							<path
								key={s.time}
								d={"M" + x(s.time) + " 0v100"}
								stroke="var(--danger)"
								strokeDasharray="4 2"
								vectorEffect="non-scaling-stroke"
							>
								<title>{s.lost.join(", ")}</title>
							</path>
						))}
					{focus != null && (
						<path d={"M" + x(selected.time) + " 0v100"} stroke="currentColor" vectorEffect="non-scaling-stroke" />
					)}
				</svg>
				{focus != null && (
					<output
						style={{
							left: x(selected.time) / 5 + "%",
							transform: x(selected.time) > 250 ? "translateX(-100%)" : "none",
						}}
					>
						{clock(selected.time)} · {current?.toFixed(2) ?? "-"} ms
						{selected.lost.length > 0 && <small>{selected.lost.join(", ")}</small>}
					</output>
				)}
			</div>
			<div className="time-axis">
				<span>{clock(start)}</span>
				<span>{clock(end)}</span>
			</div>
		</section>
	);
}
export function Network({ samples }: { samples: Sample[] }) {
	const [range, change] = useState(60);
	const [focus, hover] = useState<number>();
	const end = samples.at(-1)?.time ?? 0;
	const view = samples.filter((s) => s.time >= end - range * 1000);
	const lost = view.filter((s) => s.lost.length).length;
	return (
		<section className="network">
			<div className="spread">
				<div className="actions">
					<h3>Network</h3>
					{lost > 0 && (
						<small className="danger">
							{lost} disconnect{lost > 1 ? "s" : ""}
						</small>
					)}
				</div>
				<div className="ranges">
					{[60, 300, 900, 3600].map((t) => (
						<button
							key={t}
							aria-pressed={range === t}
							onClick={() => {
								change(t);
								hover(undefined);
							}}
						>
							{t === 3600 ? "1h" : t / 60 + "m"}
						</button>
					))}
				</div>
			</div>
			{view.length ? (
				<div className="plots">
					<Plot label="Round trip" metric="average" samples={view} focus={focus} hover={hover} />
					<Plot label="Jitter" metric="jitter" samples={view} focus={focus} hover={hover} />
				</div>
			) : (
				<small>Measuring…</small>
			)}
		</section>
	);
}
