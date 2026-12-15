import { BatteryHistory } from "./BatteryHistory";
import { DeviceLabels } from "./DeviceLabels";
import { portLabel } from "./port";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { History, Usb, LockKeyhole, Zap, Bluetooth, ChevronDown, X } from "lucide-react";
import { Button, Card, Select, Spinner, Switch, cn } from "./controls";
import {
	type Battery,
	type Status,
	call,
	type Device,
	type Kind,
	KIND_LABEL,
	type Latency,
	type Missing,
	type Mode,
	newer,
	type Relay,
	SOURCE_LABEL,
	steady,
} from "./api";
import { Equipment } from "./Equipment";
import { Network, type Sample } from "./Network";
import { ShareButton, useSharing } from "./ShareButton";
import { WITHHELD } from "./sharing";
import { BluetoothPairing } from "./Bluetooth";
import { hasTwin, missingKey, oneDevice, toggleScope } from "./device-rules";
import { RelayMenu } from "./RelayMenu";
import { InputTest } from "./Inputs";

/** `watching`: something on this host reports streams, which decides what auto does. */
const MODE_LABEL: Record<Mode, (watching: boolean) => string> = {
	auto: (watching) => `Automatically (${watching ? "during streams" : "always, nothing reports streams"})`,
	session: () => "Only during streams",
	always: () => "Always",
};
/** Kinds in the order they are declared, game devices first. */
const KIND_ORDER = Object.keys(KIND_LABEL) as Kind[];
/** An off switch is the card's own color; the outline keeps it visible. */
const OFF_RING = "data-[state=unchecked]:ring-1 data-[state=unchecked]:ring-muted-foreground/40";

/** Resolves to whether the operation succeeded; refreshes either way. */
async function act(op: string, body: object, done: string | undefined, refresh: () => Promise<void>) {
	let ok = false;
	try {
		await call(op, body);
		if (done) toast.success(done);
		ok = true;
	} catch (e) {
		toast.error((e as Error).message);
	}
	await refresh();
	return ok;
}

export function RelayView({
	onActivity,
	relay,
	status,
	graphs = true,
	samples,
	refresh,

	onForgot,
}: {
	relay: Relay;
	status: Status;
	graphs?: boolean;
	onActivity?: (device: Device) => void;
	samples: Sample[];
	refresh: () => Promise<void>;

	onForgot: () => void;
}) {
	const { version: hostVersion, session, watching, bluetooth, screens } = status;
	// Game devices come first, in a fixed order, so rows do not jump around when turned on or off.
	const access = useSharing(relay, refresh);

	const devices = relay.devices
		.filter((d) => !d.blocked || (d.blocked === WITHHELD && d.state === "here"))
		.sort((a, b) => KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind) || a.title.localeCompare(b.title));
	const excluded = relay.devices.filter((d) => d.blocked && !(d.blocked === WITHHELD && d.state === "here"));
	const missing = relay.missing ?? [];
	const unpaired = relay.pairing_required ?? relay.error?.includes("pair again") ?? false;
	const mismatch = relay.online && relay.version && hostVersion && relay.version !== hostVersion;
	const relayOlder = !!relay.version && hostVersion !== undefined && newer(hostVersion, relay.version);
	const slow = relay.online && relay.latency && !steady(relay.latency);

	const [panel, setPanel] = useState<"bluetooth">();
	const canPair = relay.online && bluetooth && relay.bluetooth !== false;
	const sharing = relay.online && relay.sharing;
	const toggle = (name: typeof panel) => setPanel((current) => (current === name ? undefined : name));
	useEffect(() => {
		if (!relay.online) setPanel(undefined);
	}, [relay.online]);

	const twins = (d: Device) => hasTwin(d, devices, missing);

	return (
		<section className="relay" aria-label={relay.name}>
			<header className="relay-head">
				<div className="relay-id">
					<h2>
						<span>{relay.name}</span>
						<i className={relay.online ? "" : "off"} aria-label={relay.online ? "Online" : "Offline"} />
					</h2>
					<small>
						{relay.online ? <LockKeyhole aria-label="Encrypted" /> : unpaired ? "Unpaired · " : "Offline · "}
						{relay.address}
					</small>
				</div>
				<div className="actions">
					{canPair && (
						<Button variant="primary" aria-expanded={panel === "bluetooth"} onClick={() => toggle("bluetooth")}>
							<Bluetooth />
							Bluetooth
						</Button>
					)}
					<RelayMenu relay={relay} access={access} refresh={refresh} onForgot={onForgot} />
				</div>
			</header>
			{!relay.online && (
				<Card muted>
					<p className="font-medium">
						{unpaired
							? `${relay.name} no longer knows this computer.`
							: `${relay.name} is not responding at ${relay.address}.`}
					</p>
					{relay.error && !unpaired && <p className="mt-1 break-words text-sm text-muted-foreground">{relay.error}</p>}
					<p className="mt-3 max-w-prose text-sm text-muted-foreground">
						{unpaired ? (
							"Use Pair relay with a new code to restore access."
						) : (
							<>
								Check that it is on, that the relay service runs and that its firewall allows TCP 7275 from this
								computer. <Cmd>plugover doctor</Cmd> on either machine says what is wrong.
							</>
						)}
					</p>
				</Card>
			)}

			{mismatch && (
				<Card muted className="border border-warn/50">
					<p className="text-sm">
						{relay.name} runs Plugover {relay.version} and this computer {hostVersion}.{" "}
						{relayOlder ? (
							<>
								Run <Cmd>plugover update</Cmd> on {relay.name}.
							</>
						) : (
							<>
								Run <Cmd>plugover update</Cmd> on this computer.
							</>
						)}
					</p>
				</Card>
			)}

			{panel === "bluetooth" && canPair && (
				<BluetoothPairing access={access} relay={relay} onClose={() => setPanel(undefined)} refresh={refresh} />
			)}

			{slow && relay.latency && <SlowLink relay={relay.name} latency={relay.latency} />}

			<div className="device-list" hidden={!relay.online && !missing.length}>
				<Card padding={false}>
					{devices.length > 0 && (
						<div className="device-grid device-labels">
							<span>Device</span>
							<span>Connection</span>
							<span>Status</span>
							<span>Auto-connect</span>
						</div>
					)}
					{devices.map((d) => (
						<DeviceRow
							onActivity={onActivity}
							access={access}
							key={JSON.stringify([d.busid, d.id, d.serial])}
							relay={relay}
							device={d}
							twins={twins(d)}
							duplicateName={devices.some((o) => o.busid !== d.busid && o.title === d.title)}
							session={session}
							watching={watching}
							screens={screens}
							refresh={refresh}
						/>
					))}
					{missing.map((m) => (
						<MissingRow key={missingKey(m)} relay={relay} device={m} refresh={refresh} />
					))}
					{devices.length + missing.length === 0 && (
						<p className="p-5 text-muted-foreground">
							{excluded.length ? "No devices are available to this host." : "Plug in a device to get started."}
						</p>
					)}
				</Card>
				{relay.online && excluded.length > 0 && (
					<details className="excluded">
						<summary>
							<span className="mini-devices">
								{excluded.slice(0, 3).map((d) => (
									<Equipment kind={d.kind} key={d.busid} />
								))}
							</span>
							<strong>On relay only</strong>
							<span className="tag">{excluded.length}</span>
							<small>
								{excluded
									.slice(0, 3)
									.map((d) => d.title)
									.join(" · ")}
								{excluded.length > 3 ? " …" : ""}
							</small>
							<ChevronDown />
						</summary>
						{excluded.map((d) => (
							<div className="row" key={d.busid}>
								<Equipment kind={d.kind} />
								<div className="grow">
									<strong>{d.title}</strong>
									<small>
										{portLabel(d.busid)} · {d.id}
									</small>
								</div>
								{d.blocked === WITHHELD && sharing ? (
									<ShareButton access={access} device={d} />
								) : (
									<span className="tag">
										{d.blocked?.toLowerCase() === d.title.toLowerCase() ? "Always local" : d.blocked}
									</span>
								)}
							</div>
						))}
					</details>
				)}
			</div>
			{graphs && (relay.latency || samples.some((s) => s.latency)) && <Network samples={samples} />}
		</section>
	);
}

/** Force feedback needs a quick and steady link, and a wobbly one is the usual cause of trouble. */
function SlowLink({ relay, latency }: { relay: string; latency: Latency }) {
	return (
		<Card muted className="border border-warn/50">
			<p className="text-sm">
				The network to {relay} is slow or uneven: {ms(latency.average)} on average, varying by {ms(latency.jitter)}.
				Force feedback needs a steady link; connecting both computers by cable usually fixes it.
			</p>
		</Card>
	);
}

/** Unix seconds as a time of day, with the date when it was not today. */
function clock(unix: number) {
	const at = new Date(unix * 1000);
	const time = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
	return at.toDateString() === new Date().toDateString() ? time : `${at.toLocaleDateString()} ${time}`;
}

function ms(n: number) {
	return `${n < 10 ? n.toFixed(1) : Math.round(n)} ms`;
}

function Cmd({ children }: { children: React.ReactNode }) {
	return <code className="whitespace-nowrap rounded bg-muted px-1.5 py-0.5">{children}</code>;
}

/** Same as LOW_BATTERY in src/cli.rs. */
const LOW_BATTERY = 15;

function BatteryLevel({ battery: b }: { battery: Battery }) {
	const low = b.percent <= LOW_BATTERY && !b.charging;
	return (
		<span className={cn("charge", low && "low")} title={b.charging ? "Charging" : "Battery level"}>
			<svg viewBox="0 0 28 14" aria-hidden>
				<rect x="1" y="1" width="23" height="12" rx="3.5" stroke="currentColor" strokeWidth="1.5" fill="none" />
				<rect x="3.2" y="3.2" width={(18.6 * b.percent) / 100} height="7.6" rx="1.5" fill="currentColor" />
				<path d="M26 5v4" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
			</svg>
			{b.charging && <Zap aria-label="Charging" />}
			<span className="sr-only">Battery </span>
			{b.percent}%
		</span>
	);
}

function DeviceRow({
	access,
	onActivity,
	relay,
	device: d,
	twins,
	duplicateName,
	session,
	watching,
	screens,
	refresh,
}: {
	relay: Relay;
	access: ReturnType<typeof useSharing>;
	device: Device;
	onActivity?: (device: Device) => void;
	twins: boolean;
	duplicateName: boolean;
	session: boolean;
	watching: boolean;
	screens: boolean;
	refresh: () => Promise<void>;
}) {
	const [open, setOpen] = useState(false);
	const [takeFrom, setTakeFrom] = useState<string>();
	const takeButton = useRef<HTMLButtonElement>(null);
	/** What the switch is doing right now, which can take a few seconds during a stream. */
	const [busy, setBusy] = useState<string>();
	const [switching, setSwitching] = useState<boolean>();
	const here = d.state === "here";
	const wireless = d.busid.startsWith("bt-");
	const showPort = twins || duplicateName || d.auto_port;
	const deviceName = showPort ? `${d.title} at port ${d.busid}` : d.title;
	/** Its own serial number, which no twin shares: a rule for it follows it to any port. */
	const serial = (d.auto_serial ? d.serial : d.naming?.serial) ?? undefined;
	const narrowed = d.auto_port || d.auto_serial;
	const modelRule = d.auto && !narrowed && twins;
	/** A rule for just this device: by its serial number when it has its own, else by its port. */
	const justThis = () => oneDevice(d, serial);
	const owner =
		d.state === "elsewhere" && !d.reserved && d.lent_to !== "another USB/IP client"
			? (d.lent_to ?? undefined)
			: undefined;
	const confirmingTake = owner !== undefined && takeFrom === owner;
	useEffect(() => setTakeFrom(undefined), [owner]);
	const run = async (op: string, body: object, done: string | undefined, doing: string) => {
		setBusy(doing);
		await act(op, { relay: relay.id, ...body }, done, refresh);
		setBusy(undefined);
	};
	const note = d.auto && !here && !session && !d.always && d.state === "free" ? "Waiting for a stream" : undefined;
	const [confirmAll, setConfirmAll] = useState(false);
	useEffect(() => setConfirmAll(false), [open, narrowed, d.id, d.serial, d.mode, twins]);
	const changeScope = (only: boolean) => {
		setConfirmAll(false);
		return run(
			"auto",
			{ device: d.id, on: true, ...(only ? justThis() : {}), mode: d.mode },
			only
				? serial && !d.auto_port
					? `Auto-connect saved for this ${d.title}, on any port`
					: `Port ${d.busid} saved for ${d.title}`
				: `Auto-connect enabled on all ports for ${d.title}`,
			"Saving…",
		);
	};
	const toggleAuto = async (on: boolean) => {
		const scope = toggleScope(d, serial, twins, on);
		const connect = on && d.state === "free" && (session || !watching);
		setSwitching(on);
		try {
			await run(
				"auto",
				{ device: d.id, on, ...scope },
				undefined,
				connect ? "Connecting…" : !on && here ? "Returning…" : "Saving…",
			);
		} finally {
			setSwitching(undefined);
		}
	};

	return (
		<div className="border-b border-border last:border-0">
			<div className="device-grid device-row">
				<div className="device-name">
					<Equipment kind={d.kind} />
					<div className="min-w-0">
						<strong>{d.title}</strong>
						<small>
							{KIND_LABEL[d.kind]}
							{modelRule && " · all ports"}
							{d.battery && <BatteryLevel battery={d.battery} />}
						</small>
						{d.blocked === WITHHELD && <small>Local only after return</small>}
						{d.error && !busy && (
							<p className="mt-1 break-words text-sm text-destructive">Could not connect: {d.error}</p>
						)}
						{d.routed && (
							<p className="mt-1 text-sm text-muted-foreground">
								Keyboard and mouse go into the stream's own screen ({d.routed})
							</p>
						)}
						{d.route_error && (
							<p className="mt-1 break-words text-sm text-destructive">
								The game's screen does not get its keyboard or mouse: {d.route_error}
							</p>
						)}
						{/* Only for wheels whose driver is known; plugover doctor also names the others. */}
						{d.no_force_feedback?.driver && (
							<p className="mt-1 break-words text-sm text-destructive">
								No force feedback. {d.no_force_feedback.advice}
							</p>
						)}
					</div>
				</div>
				<div className="transport" title={portLabel(d.busid)}>
					{wireless ? (
						<>
							<Bluetooth />
							Bluetooth
						</>
					) : (
						<>
							<Usb />
							{showPort ? portLabel(d.busid) : "USB"}
						</>
					)}
				</div>
				<div className={cn("device-state", !busy && here && "here")} role="status">
					{busy ? <Spinner /> : <i />}
					{busy ??
						(here
							? "Connected"
							: d.state === "elsewhere"
								? (d.reserved ? "Reserved for " : "In use by ") + d.lent_to
								: (note ?? (d.auto && d.error ? "Retrying…" : "Available")))}
				</div>
				<div className="device-auto">
					<Switch
						className={OFF_RING}
						checked={switching ?? d.auto}
						disabled={busy !== undefined || !!d.blocked}
						aria-label={`Auto-connect ${modelRule ? `all ports for ${d.title}` : deviceName}`}
						onCheckedChange={toggleAuto}
					/>
					<span className="mobile-label">Auto-connect</span>
				</div>
				<div className="device-action">
					{here && screens && ["wheel", "gamepad", "pedals", "shifter", "joystick", "other"].includes(d.kind) && (
						<InputTest relay={relay.id} busid={d.busid} title={d.title} family={d.pad ?? undefined} kind={d.kind} />
					)}
					{d.state !== "elsewhere" && (
						<Button
							size="sm"
							disabled={!!busy}
							variant={here ? "secondary" : "connect"}
							aria-label={(here ? "Return " : "Connect ") + deviceName}
							onClick={() =>
								run(
									here ? "detach" : "attach",
									{ busid: d.busid, take: false },
									(here ? "Returned " : "Connected ") + deviceName,
									here ? "Returning…" : "Connecting…",
								)
							}
						>
							{here ? "Return" : "Connect"}
						</Button>
					)}
					{owner && (
						<div className="flex items-center gap-1">
							<Button
								ref={takeButton}
								size="sm"
								variant="secondary"
								className={confirmingTake ? "h-auto whitespace-normal [overflow-wrap:anywhere]" : undefined}
								disabled={busy !== undefined}
								aria-label={confirmingTake ? undefined : `Take over ${deviceName}`}
								onClick={() => {
									if (!confirmingTake) {
										setTakeFrom(owner);
										return;
									}
									setTakeFrom(undefined);
									void run(
										"attach",
										{ busid: d.busid, take: true, expected_owner: owner },
										`${deviceName} connected`,
										"Taking over…",
									);
								}}
							>
								{confirmingTake ? "Confirm" : "Take over"}
							</Button>
							{confirmingTake && (
								<Button
									size="icon"
									variant="ghost"
									aria-label={`Cancel takeover of ${deviceName}`}
									onClick={() => {
										setTakeFrom(undefined);
										takeButton.current?.focus();
									}}
								>
									<X className="size-4" />
								</Button>
							)}
						</div>
					)}
				</div>
				<Button
					size="icon"
					variant="ghost"
					aria-label={`Details for ${deviceName}`}
					aria-expanded={open}
					onClick={() => setOpen((o) => !o)}
				>
					<ChevronDown className={cn("size-4 transition-transform", open && "rotate-180")} />
				</Button>
			</div>
			{open && (
				<div className="device-info">
					<dl className="device-facts">
						{d.battery && (
							<>
								<dt className="text-muted-foreground">Battery</dt>
								<dd>
									<BatteryHistory relay={relay.id} device={d} />
								</dd>
							</>
						)}
						{d.maker && (
							<>
								<dt className="text-muted-foreground">Maker</dt>
								<dd>{d.maker}</dd>
							</>
						)}
						<dt className="text-muted-foreground">{wireless ? "Device ID" : "USB ID"}</dt>
						<dd className="font-mono">{d.id}</dd>
						<dt className="text-muted-foreground">{wireless ? "Bluetooth address" : "USB location"}</dt>
						<dd className="font-mono">
							{wireless ? (
								d.busid.slice(3).match(/../g)?.join(":").toUpperCase()
							) : (
								<>
									{portLabel(d.busid)}{" "}
									<small>
										Port ID {d.busid} on {relay.name}
									</small>
								</>
							)}
						</dd>
						<dt className="text-muted-foreground">Name from</dt>
						<dd>{SOURCE_LABEL[d.source]}</dd>
						{d.history.drops > 0 && (
							<>
								<dt className="text-muted-foreground">Dropped out</dt>
								<dd>
									{d.history.drops === 1 ? "Once" : `${d.history.drops} times`}
									{d.history.last_drop && `, last at ${clock(d.history.last_drop)}`}
								</dd>
							</>
						)}
						{d.history.last_error && (
							<>
								<dt className="text-muted-foreground">Last error</dt>
								<dd className="break-words">
									{d.history.last_error_at && `${clock(d.history.last_error_at)}: `}
									{d.history.last_error}
								</dd>
							</>
						)}
						{onActivity && (
							<>
								<dt className="text-muted-foreground">Activity</dt>
								<dd>
									<button className="history-link" onClick={() => onActivity(d)}>
										<History />
										View events on this port
									</button>
								</dd>
							</>
						)}
					</dl>
					<dl className="device-fields">
						{screens && (d.kind === "keyboard" || d.kind === "mouse" || d.desktop || d.routed || d.route_error) && (
							<>
								<dt className="pt-1.5 text-muted-foreground">During streams</dt>
								<dd>
									<Select
										value={d.desktop ? "desktop" : "game"}
										disabled={busy !== undefined}
										onValueChange={(v) =>
											run(
												"desktop",
												{ device: d.id, on: v === "desktop" },
												v === "desktop" ? `${d.title} stays with this computer` : `${d.title} goes into the game`,
												"Saving…",
											)
										}
										aria-label={`Where ${d.title} types and points during streams`}
										className="detail-select"
									>
										<option value="game">Goes into the game</option>
										<option value="desktop">Stays with this computer</option>
									</Select>
								</dd>
							</>
						)}
						{d.auto && !d.blocked && (
							<>
								<dt className="pt-1.5 text-muted-foreground">Connects</dt>
								<dd>
									<Select
										value={d.mode}
										disabled={busy !== undefined}
										onValueChange={(mode) =>
											run(
												"auto",
												{ device: d.id, on: true, ...(narrowed ? justThis() : {}), mode },
												`Auto-connect timing saved for ${modelRule ? `all ports for ${d.title}` : deviceName}`,
												"Saving…",
											)
										}
										aria-label={`When ${d.title} connects`}
										className="detail-select"
									>
										{(Object.keys(MODE_LABEL) as Mode[]).map((m) => (
											<option key={m} value={m}>
												{MODE_LABEL[m](watching)}
											</option>
										))}
									</Select>
								</dd>
							</>
						)}
						{d.auto && !d.blocked && (twins || narrowed) && (
							<>
								<dt className="text-muted-foreground">{d.auto_port || !serial ? "Only this port" : "Only this one"}</dt>
								<dd>
									<Switch
										className={OFF_RING}
										checked={narrowed}
										disabled={busy !== undefined}
										aria-label={
											d.auto_port || !serial
												? `Auto-connect only the ${d.title} on port ${d.busid}`
												: `Auto-connect only this ${d.title}, on any port`
										}
										onCheckedChange={(only) => {
											if (!only && twins) setConfirmAll(true);
											else void changeScope(only);
										}}
									/>
									{confirmAll && narrowed && (
										<div className="mt-2 space-y-2 text-sm">
											<p>
												Use this timing for every {d.title} on this relay? This replaces individual auto-connect rules
												for this model.
											</p>
											<Button size="sm" disabled={!!busy} onClick={() => changeScope(false)}>
												Apply to all
											</Button>
											<Button size="sm" variant="ghost" onClick={() => setConfirmAll(false)}>
												Cancel
											</Button>
										</div>
									)}
								</dd>
							</>
						)}
						{relay.online && access.policy && (
							<>
								<dt className="text-muted-foreground">All paired hosts</dt>
								<dd className="access-control">
									<ShareButton access={access} device={d} disabled={!!busy} />
								</dd>
							</>
						)}
						<dt className="pt-1.5 text-muted-foreground">Display name</dt>
						<dd className="min-w-0">
							<DeviceLabels key={JSON.stringify([d.id, d.serial])} relay={relay.id} device={d} refresh={refresh} />
						</dd>
					</dl>
				</div>
			)}
		</div>
	);
}

function MissingRow({ relay, device: m, refresh }: { relay: Relay; device: Missing; refresh: () => Promise<void> }) {
	const [busy, setBusy] = useState(false);
	const off = async () => {
		setBusy(true);
		await act(
			"auto",
			{ relay: relay.id, device: m.id, on: false, port: m.port ?? undefined, serial: m.serial ?? undefined },
			`${m.title} removed`,
			refresh,
		);
		setBusy(false);
	};
	const reset = async () => {
		if (!m.named) return;
		setBusy(true);
		await act(
			"device_name",
			{ relay: relay.id, device: m.id, busid: m.named.port, serial: m.named.serial },
			"Device name reset",
			refresh,
		);
		setBusy(false);
	};
	return (
		<div className="flex items-center gap-4 border-b border-border p-4 last:border-0">
			<Equipment kind="other" />
			<div className="min-w-0 flex-1">
				<p className="font-medium text-muted-foreground [overflow-wrap:anywhere]">{m.title}</p>
				<p className="mt-0.5 text-sm text-muted-foreground">
					{relay.online
						? `Not plugged into ${relay.name}${m.port ? ` at port ${m.port}` : ""}`
						: "Waiting for the relay"}
					{m.serial && ` · Serial ${m.serial}`}
				</p>
			</div>
			{m.named && (
				<Button type="button" size="sm" variant="ghost" disabled={busy} onClick={reset}>
					Reset device name
				</Button>
			)}
			<Switch
				checked
				disabled={busy}
				aria-label={`Use ${m.title} here ${m.serial ?? m.port ?? ""}`.trim()}
				onCheckedChange={off}
			/>
			{/* Where the details button sits in the other rows. */}
			<div className="size-9 shrink-0" />
		</div>
	);
}
