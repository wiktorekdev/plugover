import { Preferences, type usePreferences } from "./Preferences";
import { useState } from "react";
import { ArrowUpRight, Check, CircleAlert, Copy, RefreshCw, Stethoscope } from "lucide-react";
import { toast } from "sonner";
import { Brand } from "./Brand";
import { Button, LoadingRows, Sheet, Spinner, Switch } from "./controls";
import { useAction, useRequest } from "./Management";
import { call, type Status } from "./api";
import { UpdatePanel, type useUpdates } from "./Updates";

type AppInfo = {
	id: string;
	title: string;
	editable?: boolean;
	enabled: boolean;
	automatic?: boolean;
	flatpak?: boolean;
};
export function useSettings(enabled: boolean) {
	const integrations = useRequest<{ apps: AppInfo[]; punktfunk: boolean }>("integrations", enabled);
	const diagnostics = useRequest<{ healthy: boolean; report: string }>("diagnose", false);
	const [changed, setChanged] = useState<string[]>([]);
	return { integrations, diagnostics, changed, setChanged };
}
type SettingsState = ReturnType<typeof useSettings>;

function Streams({ status, settings }: { status: Status; settings: SettingsState }) {
	const {
		integrations: { data, error, load, busy, checked },
		changed,
		setChanged,
	} = settings;
	const { pending, perform, problem } = useAction();
	const live = (id: string) => status.sessions.some((s) => s.toLowerCase() === id.toLowerCase());
	const plugin = live("punktfunk") || data?.punktfunk;
	return (
		<section className="settings-section">
			<div className="spread">
				<h2>Stream detection</h2>
				<Button variant="ghost" size="sm" disabled={busy || pending} onClick={load}>
					<RefreshCw className={busy ? "animate-spin" : ""} />
					{busy ? "Scanning…" : "Rescan"}
				</Button>
			</div>
			{(!error || data) && (
				<div className="panel">
					{!data && !error && (
						<div className="row scan-status" role="status">
							<Spinner />
							Looking for streaming apps…
						</div>
					)}
					{data?.apps.map((a) => {
						const id = a.id + String(a.flatpak);
						const active = live(a.id);
						return (
							<div key={id} className="row">
								<Brand name={a.id} />
								<div className="grow">
									<strong>{a.title}</strong>
									<small>
										{active
											? "Streaming now"
											: changed.includes(id)
												? "Restart " + a.title + " to apply changes"
												: a.automatic
													? "Detected from logs · Experimental"
													: !a.editable
														? "Configuration unavailable"
														: a.enabled
															? "Follows stream start and stop"
															: "Stream commands disabled"}
									</small>
								</div>
								{a.automatic ? (
									<span className="tag">Automatic</span>
								) : (
									<Switch
										aria-label={"Stream hook for " + a.title}
										checked={a.enabled}
										disabled={!a.editable || active || pending || busy}
										title={active ? "End this stream to make changes" : undefined}
										onCheckedChange={(enable) =>
											perform(async () => {
												await call("integration", { id: a.id, flatpak: a.flatpak, enable });
												setChanged((prev) => [...prev, id]);
												await load();
												toast.success(a.title + " " + (enable ? "enabled" : "disabled"), {
													description: "Restart " + a.title + " to apply changes.",
												});
											})
										}
									/>
								)}
							</div>
						);
					})}
					{data && (
						<div className="row">
							<Brand name="punktfunk" />
							<div className="grow">
								<strong>punktfunk</strong>
								<small>
									{live("punktfunk")
										? "Streaming now"
										: plugin
											? "Plugin reported recently"
											: "Optional plugin · No recent signal"}
								</small>
							</div>
							{plugin ? (
								<span className="paired">
									<Check />
									Detected
								</span>
							) : (
								<a
									className="external"
									target="_blank"
									rel="noreferrer"
									href="https://wiktorekdev.github.io/plugover/install.html#what-setup-does"
								>
									Setup guide <ArrowUpRight />
								</a>
							)}
						</div>
					)}
				</div>
			)}
			{error && (
				<p role="alert" className="notice">
					{error}
				</p>
			)}
			{problem}
			{checked && (
				<small>
					Scanned at {checked.toLocaleTimeString()} ·{" "}
					{status.watching
						? "Automatic devices follow your streams."
						: "Automatic devices stay connected until a stream is detected."}
				</small>
			)}
		</section>
	);
}

export function Settings({
	settings,
	preferences,
	status,
	embedded,
	release,
}: {
	settings: SettingsState;
	preferences: ReturnType<typeof usePreferences>;
	status?: Status;
	embedded: boolean;
	release: ReturnType<typeof useUpdates>;
}) {
	const local = useRequest<{ version: string; name: string }>("local_relay", !status && !embedded);
	const [report, setReport] = useState(false);
	const { diagnostics } = settings;
	const checks =
		diagnostics.data?.report
			.split(/\r?\n/)
			.map((s) => s.trim())
			.filter((s) => /^[✓!✗] /.test(s)) ?? [];
	const issues = checks.filter((s) => !s.startsWith("✓")).length;
	const summary = issues ? issues + " flagged" : diagnostics.data?.healthy ? "Passed" : "Action needed";
	const current = status?.version ?? local.data?.version;
	const host = status?.host ?? local.data?.name ?? "this computer";
	if (embedded)
		return (
			<>
				<Preferences preferences={preferences} host={!!status} />
				<section className="panel row">
					<Brand name="punktfunk" />
					<div>
						<h2>Plugover {current}</h2>
						<small>Open the standalone page on {host} to manage streaming apps, updates and diagnostics.</small>
					</div>
				</section>
			</>
		);
	return (
		<div className="settings-grid">
			{status && <Streams settings={settings} status={status} />}
			<section className="settings-section">
				<div className="spread">
					<h2>{host}</h2>
					<small>{status ? "Host" : "Relay"}</small>
				</div>
				{local.error && <p className="notice">{local.error}</p>}
				<div className="panel">
					<UpdatePanel updates={release} name={host} current={current} hint={status?.update ?? undefined} />
					<div className="row">
						<Stethoscope />
						<div className="grow">
							<strong>Diagnostics</strong>
							<small>
								{diagnostics.data
									? summary + " · " + diagnostics.checked?.toLocaleTimeString()
									: "Drivers, permissions and connectivity"}
							</small>
						</div>
						<Button
							size="sm"
							variant="secondary"
							onClick={() => {
								setReport(true);
								if (!diagnostics.data) void diagnostics.load();
							}}
						>
							{diagnostics.data ? "View report" : "Run diagnostics"}
						</Button>
					</div>
				</div>
			</section>
			<Preferences preferences={preferences} host={!!status} />
			{report && (
				<Sheet
					title="Diagnostics"
					subtitle={
						host + " · " + (diagnostics.busy ? "Checking system…" : diagnostics.error ? "Check failed" : summary)
					}
					close={() => setReport(false)}
				>
					{diagnostics.busy && !diagnostics.data ? (
						<LoadingRows label="Running diagnostics" count={3} />
					) : diagnostics.error ? (
						diagnostics.notice
					) : (
						diagnostics.data && (
							<>
								<div className="checks">
									{checks.map((line, i) => (
										<div key={i}>
											{line.startsWith("✓") ? <Check /> : <CircleAlert className="text-warn" />}
											{line.slice(2)}
										</div>
									))}
								</div>
								<details open={!checks.length}>
									<summary>Full report</summary>
									<pre>{diagnostics.data.report}</pre>
								</details>
							</>
						)
					)}
					<div className="spread">
						<Button variant="secondary" disabled={diagnostics.busy} onClick={diagnostics.load}>
							<RefreshCw className={diagnostics.busy ? "animate-spin" : ""} />
							{diagnostics.busy ? "Running…" : "Run again"}
						</Button>
						{diagnostics.data && (
							<Button
								variant="ghost"
								onClick={() =>
									toast.promise(
										Promise.resolve().then(() => navigator.clipboard.writeText(diagnostics.data!.report)),
										{ success: "Report copied", error: "Clipboard unavailable" },
									)
								}
							>
								<Copy />
								Copy report
							</Button>
						)}
					</div>
				</Sheet>
			)}
		</div>
	);
}
