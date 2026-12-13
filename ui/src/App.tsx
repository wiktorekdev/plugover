import { lazy, Suspense, useState, useEffect } from "react";
import {
	CircleHelp,
	Menu,
	Moon,
	Plus,
	Sun,
	X,
	LayoutGrid,
	Usb,
	Server,
	Activity,
	History,
	Stethoscope,
	Cable,
	Download,
} from "lucide-react";
import { Toaster } from "sonner";
import { Button, Spinner } from "./controls";
import { useHost } from "./useHost";
import { Setup } from "./Pairing";
import { Overview, Quality } from "./Overview";
import { ActivityLog, Diagnostics, Integrations, Updates, LocalRelay } from "./Management";
import type { Latency } from "./api";
import mark from "./mark.svg";

const RelayView = lazy(() => import("./Devices").then((m) => ({ default: m.RelayView })));
const icons = {
	Overview: LayoutGrid,
	Devices: Usb,
	Relays: Server,
	Network: Activity,
	Activity: History,
	Diagnostics: Stethoscope,
	Integrations: Cable,
	Updates: Download,
};
type Page = keyof typeof icons;
const pages = Object.keys(icons) as Page[];
const local = new URLSearchParams(location.search).has("relay");
const embedded = window.self !== window.top || location.pathname.includes("/plugin-ui/");
const allowed = pages.filter((p) =>
	local ? ["Relays", "Diagnostics", "Updates"].includes(p) : !embedded || p !== "Updates",
);

export function App() {
	const [page, setPage] = useState<Page>(local ? "Relays" : "Overview");
	const [menu, setMenu] = useState(false);
	const [light, setLight] = useState(() => {
		try {
			return localStorage.getItem("plugover-theme") === "light";
		} catch {
			return false;
		}
	});
	useEffect(() => {
		document.documentElement.classList.toggle("light", light);
		document.documentElement.classList.toggle("dark", !light);
		try {
			localStorage.setItem("plugover-theme", light ? "light" : "dark");
		} catch {
			/* Storage may be disabled in an embedded tab. */
		}
	}, [light]);
	const { status, at, error, refresh, adding, setAdding, waitingFor, paired, forgot } = useHost(!local);

	const [finishing, setFinishing] = useState(false);
	useEffect(() => {
		const close = (event: KeyboardEvent) => {
			if (event.key === "Escape") setMenu(false);
		};
		window.addEventListener("keydown", close);
		return () => window.removeEventListener("keydown", close);
	}, []);
	const go = (p: Page) => {
		setAdding(false);
		setFinishing(false);
		setMenu(false);

		setPage(p);
		window.scrollTo(0, 0);
	};
	const setup =
		!local &&
		(adding ||
			(!finishing && !status?.relays.length && (page === "Overview" || page === "Relays" || page === "Devices")));
	const connect = () => {
		setAdding(true);
	};
	const [history, setHistory] = useState<Map<string, Latency[]>>(new Map());
	useEffect(() => {
		if (!status) return;
		setHistory(
			(prev) =>
				new Map(
					status.relays.map((r) => [
						r.id,
						r.online && r.latency ? [...(prev.get(r.id) ?? []).slice(-29), r.latency] : [],
					]),
				),
		);
	}, [status]);
	const pairedNow = (r: Parameters<typeof paired>[0]) => {
		paired(r);
		go("Devices");
		setFinishing(true);
	};
	const deviceList = status?.relays.map((r) => (
		<RelayView
			key={r.id}
			manage={page === "Relays"}
			relay={r}
			hostVersion={status.version}
			session={status.session}
			watching={status.watching}
			bluetooth={status.bluetooth}
			screens={status.screens}
			refresh={refresh}
			onPaired={pairedNow}
			onForgot={forgot}
		/>
	));
	return (
		<div className="shell">
			<div className="mobile-header">
				<Button variant="ghost" size="icon" aria-label="Menu" aria-expanded={menu} onClick={() => setMenu(true)}>
					<Menu />
				</Button>
				<strong>Plugover</strong>
			</div>
			{menu && <button className="scrim" aria-label="Close navigation" onClick={() => setMenu(false)} />}
			<aside className={menu ? "shown" : ""}>
				<div className="brand">
					<img src={mark} alt="" />
					Plugover
					<Button className="mobile" variant="ghost" size="icon" aria-label="Close" onClick={() => setMenu(false)}>
						<X />
					</Button>
				</div>
				<nav>
					{allowed.map((p) => {
						const Icon = icons[p];
						return (
							<button key={p} aria-current={page === p ? "page" : undefined} onClick={() => go(p)}>
								<Icon />
								{local && p === "Relays" ? "Local relay" : p}
								{p === "Updates" && status?.update && <i aria-label="Update available" />}
							</button>
						);
					})}
				</nav>
				<div className="sidebar-bottom">
					<div className="host">
						<i className={local || (!error && status) ? "" : "off"} />
						<div>
							<strong>{local ? "Local relay" : error ? "Host unavailable" : (status?.host ?? "Connecting…")}</strong>
							{status?.version && <small>v{status.version}</small>}
						</div>
					</div>
					<div className="tools">
						<Button
							variant="ghost"
							size="icon"
							aria-label={light ? "Dark appearance" : "Light appearance"}
							title={light ? "Dark mode" : "Light mode"}
							onClick={() => setLight(!light)}
						>
							{light ? <Moon /> : <Sun />}
						</Button>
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
				</div>
			</aside>
			<main>
				<div className="workspace">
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
							<Spinner />
						)
					) : setup ? (
						<section className="wizard">
							<Setup onPaired={pairedNow} onCancel={status?.relays.length ? () => setAdding(false) : undefined} />
						</section>
					) : (
						<>
							<header className="heading">
								<h1>{local && page === "Relays" ? "Local relay" : page}</h1>
								{!local && ["Relays", "Overview", "Devices"].includes(page) && (
									<Button onClick={connect}>
										<Plus />
										Pair relay
									</Button>
								)}
							</header>
							<Suspense fallback={<Spinner />}>
								{local && page === "Relays" && <LocalRelay />}
								{status && (
									<>
										{page === "Overview" && <Overview history={history} status={status} refresh={refresh} go={go} />}
										{page === "Devices" && (
											<>
												{finishing && (
													<div className="spread setup-note">
														<p>Relay paired. Choose which devices should connect automatically.</p>
														<Button disabled={!status.relays.length} onClick={() => go("Overview")}>
															Finish setup
														</Button>
													</div>
												)}
												<div className="relay-grid">{deviceList}</div>
											</>
										)}
										{page === "Relays" && <div className="relay-grid">{deviceList}</div>}
										{page === "Network" && <Quality status={status} history={history} />}
										{page === "Activity" && <ActivityLog status={status} />}
										{page === "Integrations" && <Integrations status={status} embedded={embedded} />}
									</>
								)}
								{page === "Diagnostics" && <Diagnostics embedded={embedded} status={status} />}
								{page === "Updates" && <Updates current={status?.version} update={status?.update} />}
							</Suspense>
						</>
					)}
				</div>
			</main>
			<Toaster toastOptions={{ className: "plug-toast" }} theme={light ? "light" : "dark"} />
		</div>
	);
}
