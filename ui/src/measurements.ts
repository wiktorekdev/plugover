export type Point = { x: number; y: number };
export function stickStats(samples: Point[]) {
	const bins = new Array<number>(36).fill(0);
	let peak = 0,
		sum = 0;
	for (const { x, y } of samples) {
		const radius = Math.hypot(x, y);
		sum += radius;
		peak = Math.max(peak, radius);
		if (radius < 0.5) continue;
		const bin = (Math.round((Math.atan2(y, x) * 18) / Math.PI) + 36) % 36;
		bins[bin] = Math.max(bins[bin], radius);
	}
	const covered = bins.filter(Boolean).length;
	return {
		peak,
		mean: samples.length ? sum / samples.length : 0,
		covered,
		error: covered === 36 ? bins.reduce((s, v) => s + Math.abs(v - 1), 0) / 36 : null,
		bins,
	};
}
export type Charge = { at: number; percent: number; charging: boolean };
export function estimate(points: Charge[]) {
	const last = points.at(-1);
	if (!last || last.charging) return;
	let first = last;
	for (let i = points.length - 2; i >= 0; i--) {
		const p = points[i];
		if (p.charging || p.percent < first.percent || first.at - p.at > 15 * 60000) break;
		first = p;
	}
	const drop = first.percent - last.percent;
	if (drop >= 3 && last.at - first.at >= 10 * 60000)
		return Math.round((((last.at - first.at) / 60000) * last.percent) / drop);
}
export function percentile(values: number[], p: number) {
	return [...values].sort((a, b) => a - b)[Math.max(0, Math.ceil(p * values.length) - 1)];
}
