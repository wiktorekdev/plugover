import { expect, test } from "bun:test";
import { percentile, stickStats, estimate } from "../src/measurements";
import { append } from "../src/Network";
import type { Relay } from "../src/api";
test("Incomplete circles never produce a circularity score", () => {
	const rim = Array.from({ length: 36 }, (_, i) => ({
		x: 0.9 * Math.cos((i * Math.PI) / 18),
		y: 0.9 * Math.sin((i * Math.PI) / 18),
	}));
	expect(stickStats(rim.slice(1)).error).toBeNull();
	expect(stickStats(rim).error).toBeCloseTo(0.1);
	expect(stickStats([{ x: 0.03, y: 0.04 }]).peak).toBeCloseTo(0.05);
});
test("Battery estimates require a continuous period of discharge", () => {
	const levels = [90, 88, 85].map((percent, i) => ({ percent, at: i * 300000, charging: false }));
	expect(estimate(levels)).toBe(170);
	expect(estimate(levels.slice(1))).toBeUndefined();
	expect(estimate([...levels, { at: 800000, percent: 87, charging: true }])).toBeUndefined();
	expect(estimate([...levels, { at: 3600000, percent: 70, charging: false }])).toBeUndefined();
});
test("Record disconnections once and trim old samples", () => {
	const relay = {
		online: true,
		devices: [{ busid: "1-4", state: "here" }],
		latency: { average: 2, jitter: 0.3 },
	} as Relay;
	const offline = { ...relay, online: false, devices: [] };
	let samples = append([], relay, 0);
	samples = append(samples, offline, 2000);
	samples = append(samples, offline, 4000);
	expect(samples.flatMap((s) => s.lost)).toEqual(["Relay offline"]);
	expect(append(samples, relay, 3605000)).toHaveLength(1);
	expect(percentile([3, 5, 4, 1, 2], 0.5)).toBe(3);
	expect(percentile([3, 5, 4, 1, 2], 0.95)).toBe(5);
});
