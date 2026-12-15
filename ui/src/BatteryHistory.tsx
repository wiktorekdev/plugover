import { estimate, type Charge } from "./measurements";
import type { Device, Status } from "./api";
const key = (r: string, d: Device) => JSON.stringify([r, d.id, d.serial || d.busid]);
const cache = new Map<string, Charge[]>();
const lifetime = 7 * 86400000;
function read(id: string) {
	if (!cache.has(id)) {
		let list: Charge[] = [];
		try {
			list = JSON.parse(localStorage.getItem("plugover-charge:" + id) ?? "[]").filter(
				(p: Charge) =>
					p.at > Date.now() - lifetime &&
					p.at <= Date.now() &&
					Number.isFinite(p.percent) &&
					p.percent >= 0 &&
					p.percent <= 100,
			);
		} catch {}
		cache.set(id, list);
	}
	return cache.get(id)!;
}
export function recordLevels(status: Status) {
	const at = Date.now();
	for (const r of status.relays)
		if (r.online)
			for (const d of r.devices) {
				if (!d.battery) continue;
				const id = key(r.id, d),
					list = read(id),
					prev = list.at(-1);
				if (prev && at - prev.at < 300000 && d.battery.percent === prev.percent && d.battery.charging === prev.charging)
					continue;
				list.push({ at, ...d.battery });
				while (list[0]?.at < at - lifetime || list.length > 2500) list.shift();
				try {
					localStorage.setItem("plugover-charge:" + id, JSON.stringify(list));
				} catch {}
			}
}
export function BatteryHistory({ relay, device }: { relay: string; device: Device }) {
	const points = read(key(relay, device));
	const minutes = estimate(points);
	const start = points[0]?.at ?? 0;
	const end = points.at(-1)?.at ?? start;
	return (
		<div className="battery-history">
			<strong>
				{device.battery?.percent}%{" "}
				{device.battery?.charging
					? " · Charging"
					: minutes != null
						? " · About " + Math.floor(minutes / 60) + "h " + (minutes % 60) + "m left"
						: ""}
			</strong>
			{points.length < 2 ? (
				<small>Collecting battery history…</small>
			) : (
				<>
					<svg viewBox="0 0 300 58" preserveAspectRatio="none" role="img" aria-label="Battery level history">
						<path stroke="var(--line)" d="M0 29H300M0 55H300" strokeDasharray="3 3" />
						<path
							stroke="var(--good)"
							fill="none"
							strokeWidth="2"
							vectorEffect="non-scaling-stroke"
							d={points
								.map(
									(p, i) =>
										(i && p.at - points[i - 1].at < 900000 ? "L" : "M") +
										(300 * (p.at - start)) / Math.max(1, end - start) +
										" " +
										(54 - 0.5 * p.percent),
								)
								.join(" ")}
						/>
					</svg>
					<div className="time-axis">
						<span>{new Date(start).toLocaleString()}</span>
						<span>Now</span>
					</div>
				</>
			)}
		</div>
	);
}
