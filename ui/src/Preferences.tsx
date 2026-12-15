import { useSegment } from "./useSegment";
import { useLayoutEffect, useEffect, useRef, useState } from "react";
import { BatteryLow, ChartNoAxesCombined, Clock, List, Monitor, Moon, Sun } from "lucide-react";
import { toast } from "sonner";
import { Select, Switch } from "./controls";
import type { Status } from "./api";

type Options = {
	theme: "system" | "light" | "dark";
	compact: boolean;
	graphs: boolean;
	interval: number;
	threshold: number;
	alerts: boolean;
};
function stored(): Options {
	const defaults: Options = {
		theme: "system",
		compact: false,
		graphs: true,
		interval: 5000,
		alerts: true,
		threshold: 15,
	};
	try {
		const old = localStorage.getItem("plugover-theme");
		if (old === "dark" || old === "light") defaults.theme = old;
		const saved = JSON.parse(localStorage.getItem("plugover-view") ?? "{}");
		if (["system", "light", "dark"].includes(saved.theme)) defaults.theme = saved.theme;
		if ([5, 10, 15, 20, 25, 30].includes(saved.threshold)) defaults.threshold = saved.threshold;
		if ([2000, 5000, 15000, 30000].includes(saved.interval)) defaults.interval = saved.interval;
		for (const key of ["graphs", "alerts", "compact"] as const)
			if (typeof saved[key] === "boolean") defaults[key] = saved[key];
	} catch {}
	return defaults;
}
export function usePreferences(status?: Status) {
	const [options, set] = useState(stored);
	const [dark, setDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
	const light = options.theme === "system" ? !dark : options.theme === "light";
	useEffect(() => {
		const mq = matchMedia("(prefers-color-scheme: dark)");
		const sync = () => setDark(mq.matches);
		mq.addEventListener("change", sync);
		return () => mq.removeEventListener("change", sync);
	}, []);
	useLayoutEffect(() => {
		document.documentElement.classList.toggle("light", light);
		document.documentElement.classList.toggle("dark", !light);
		try {
			localStorage.setItem("plugover-view", JSON.stringify(options));
		} catch {}
	}, [options, light]);
	const notified = useRef(new Set<string>());
	useEffect(() => {
		if (!status || !options.alerts) return;
		for (const r of status.relays)
			for (const d of r.devices) {
				const key = JSON.stringify([r.id, d.busid, d.id]);
				if (!d.battery || d.blocked) continue;
				if (d.battery.charging || d.battery.percent > options.threshold) notified.current.delete(key);
				else if (!notified.current.has(key)) {
					notified.current.add(key);
					toast.warning(d.title + " · " + d.battery.percent + "% battery", { description: r.name });
				}
			}
	}, [status, options.alerts, options.threshold]);
	return { options, light, change: (patch: Partial<Options>) => set((prev) => ({ ...prev, ...patch })) };
}

export function Preferences({
	preferences: { options, change },
	host,
}: {
	preferences: ReturnType<typeof usePreferences>;
	host: boolean;
}) {
	const indicator = useSegment<HTMLDivElement>(options.theme);
	return (
		<>
			<section className="settings-section">
				<div className="spread">
					<h2>Appearance</h2>
					<small>This browser</small>
				</div>
				<div className="panel">
					<div className="row">
						<Sun />
						<div className="grow">
							<strong>Theme</strong>
							<small>Use the system theme or choose your own.</small>
						</div>
						<div ref={indicator} className="segmented" aria-label="Theme" role="group">
							{(["system", "light", "dark"] as const).map((theme, i) => {
								const Icon = [Monitor, Sun, Moon][i];
								return (
									<button key={theme} aria-pressed={options.theme === theme} onClick={() => change({ theme })}>
										<Icon />
										{theme}
									</button>
								);
							})}
						</div>
					</div>
					<div className="row">
						<List />
						<div className="grow">
							<strong>Compact device rows</strong>
							<small>Fit more devices on screen.</small>
						</div>
						<Switch
							aria-label="Compact device rows"
							checked={options.compact}
							onCheckedChange={(compact) => change({ compact })}
						/>
					</div>
					{host && (
						<div className="row">
							<ChartNoAxesCombined />
							<div className="grow">
								<strong>Network graphs</strong>
								<small>Show round trip and jitter under each relay.</small>
							</div>
							<Switch
								aria-label="Network graphs"
								checked={options.graphs}
								onCheckedChange={(graphs) => change({ graphs })}
							/>
						</div>
					)}
				</div>
			</section>
			{host && (
				<section className="settings-section">
					<div className="spread">
						<h2>Activity & alerts</h2>
					</div>
					<div className="panel">
						<div className="row">
							<Clock />
							<div className="grow">
								<strong>Refresh activity</strong>
								<small>While the log is open</small>
							</div>
							<Select
								aria-label="Refresh interval"
								value={String(options.interval)}
								onValueChange={(n) => change({ interval: Number(n) })}
							>
								{[2, 5, 15, 30].map((n) => (
									<option key={n} value={String(n * 1000)}>
										Every {n} seconds
									</option>
								))}
							</Select>
						</div>
						<div className="row">
							<BatteryLow />
							<div className="grow">
								<strong>Low battery alerts</strong>
								<small>While this page is open</small>
							</div>
							{options.alerts && (
								<Select
									aria-label="Battery warning threshold"
									value={String(options.threshold)}
									onValueChange={(v) => change({ threshold: Number(v) })}
								>
									{[5, 10, 15, 20, 25, 30].map((n) => (
										<option key={n} value={String(n)}>
											{n}%
										</option>
									))}
								</Select>
							)}
							<Switch
								aria-label="Low battery alerts"
								checked={options.alerts}
								onCheckedChange={(alerts) => change({ alerts })}
							/>
						</div>
					</div>
				</section>
			)}
		</>
	);
}
