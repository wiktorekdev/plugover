import { useUpdates } from "./Updates";
import { useSegment } from "./useSegment";
import { usePreferences } from "./Preferences";
import { lazy, Suspense, useState, useEffect } from "react";
import { CircleHelp, Monitor, Server, Plus, SlidersHorizontal, History, Cable } from "lucide-react";
import { Toaster } from "sonner";
import { Button, LoadingRows } from "./controls";
import { Brand } from "./Brand";
import { useHost } from "./useHost";
import { Setup } from "./Pairing";
import { LocalRelay } from "./LocalRelay";
import { quote } from "./activity-filter";
import { ActivityLog, useActivity } from "./Activity";
import { Settings, useSettings } from "./Settings";
import { recordLevels } from "./BatteryHistory";
import { append, type Sample } from "./Network";
import mark from "./mark.svg";

const RelayView = lazy(() => import("./Devices").then((m) => ({ default: m.RelayView })));
const local = new URLSearchParams(location.search).has("relay");
const embedded = window.self !== window.top || location.pathname.includes("/plugin-ui/");
const pages = local ? (["Devices", "Settings"] as const) : (["Devices", "Activity", "Settings"] as const);
type Page = (typeof pages)[number];

export function App() {
	const release = useUpdates();
	const [page, setPage] = useState<Page>("Devices");
	const { status, at, error, refresh, adding, setAdding, waitingFor, paired, forgot } = useHost(!local);
	const settings = useSettings(!!status && !embedded);
	const nav = useSegment<HTMLElement>(page);
	const preferences = usePreferences(status);
	const { light, options } = preferences;
	const log = useActivity(page === "Activity" && !!status, options.interval);
	const [history, setHistory] = useState<Map<string, Sample[]>>(new Map());
	useEffect(() => {
		if (!status || !at) return;
		recordLevels(status);
		setHistory((prev) => new Map(status.relays.map((r) => [r.id, append(prev.get(r.id) ?? [], r, at.getTime())])));
	}, [status, at]);

	const go = (p: Page) => {
		setAdding(false);
		setPage(p);
		window.scrollTo(0, 0);
	};
	const setup = !local && page === "Devices" && !status?.relays.length && !waitingFor.length;
	const host = local ? "Local relay" : error ? "Host unavailable" : (status?.host ?? "Connecting…");
	return (
		<div className="shell" data-compact={options.compact}>
			<header className="topbar">
				<div className="brand">
					<img src={mark} alt="" />
					Plugover
				</div>
				<nav ref={nav} className="segmented" aria-label="Main">
					{pages.map((p) => (
						<button key={p} aria-current={page === p ? "page" : undefined} onClick={() => go(p)}>
							{p === "Devices" ? <Cable /> : p === "Activity" ? <History /> : <SlidersHorizontal />}
							{p}
							{p === "Settings" && !embedded && status?.update && <i aria-label="Update available" />}
						</button>
					))}
				</nav>
				<div className="host" title={host}>
					{local ? <Server aria-hidden /> : <Monitor aria-hidden />}
					<strong>{host}</strong>
					{status && (
						<span className={status.session ? "stream active" : "stream"}>
							<Brand name={status.sessions?.[0] ?? ""} />
							<span>
								{status.session
									? (status.sessions?.join(", ") || "Stream") + " active"
									: status.watching
										? "Waiting for a stream"
										: "No active stream"}
							</span>
						</span>
					)}
				</div>
				<div className="tools">
					<a
						href="https://wiktorekdev.github.io/plugover/"
						aria-label="Documentation"
						title="Documentation"
						target="_blank"
						rel="noreferrer"
					>
						<CircleHelp />
					</a>
				</div>
				{status && !setup && (
					<Button className="add-relay" variant="secondary" onClick={() => setAdding(true)}>
						<Plus />
						Pair relay
					</Button>
				)}
			</header>
			<main key={page} className="workspace">
				{error && (
					<div role="alert" className="notice">
						{error.message} {at && "Last updated " + at.toLocaleTimeString()}
					</div>
				)}
				{waitingFor.map((r) => (
					<p key={r.id} role="status">
						Waiting for {r.name}…
					</p>
				))}
				{!local && !status ? (
					error ? (
						<Button onClick={refresh}>Retry</Button>
					) : (
						<LoadingRows label="Loading devices" count={3} />
					)
				) : setup ? (
					<Setup onPaired={paired} />
				) : (
					<>
						<h1 className={page === "Devices" ? "sr-only" : undefined}>
							{local && page === "Devices" ? "Local relay" : page}
						</h1>
						{page === "Devices" &&
							(local ? (
								<LocalRelay />
							) : (
								<Suspense fallback={<LoadingRows label="Loading devices" count={3} />}>
									{status?.relays.map((r) => (
										<RelayView
											key={r.id}
											relay={r}
											status={status}
											graphs={options.graphs}
											onActivity={(d) => {
												log.search("relay:" + quote(r.name) + " port:" + quote(d.busid) + " model:" + quote(d.id));
												log.pause(false);
												go("Activity");
											}}
											samples={history.get(r.id) ?? []}
											refresh={refresh}

											onForgot={() => forgot(r.id)}
										/>
									))}
								</Suspense>
							))}
						{page === "Activity" && status && <ActivityLog log={log} status={status} />}
						{adding && (
							<Setup
								onPaired={(...args) => {
									go("Devices");
									paired(...args);
								}}
								onCancel={() => setAdding(false)}
							/>
						)}
						{page === "Settings" && (
							<Settings
								settings={settings}
								preferences={preferences}
								release={release}
								status={status}
								embedded={embedded}
							/>
						)}
					</>
				)}
			</main>
			<Toaster
				closeButton
				expand
				gap={8}
				position="bottom-right"
				visibleToasts={3}
				toastOptions={{ className: "plug-toast" }}
				theme={light ? "light" : "dark"}
			/>
		</div>
	);
}
