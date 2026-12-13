import { type FormEvent, useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import {
	Server,
	LockKeyhole,
	BatteryCharging,
	BatteryFull,
	BatteryLow,
	BatteryMedium,
	BatteryWarning,
	Bluetooth,
	ChevronDown,
	Ellipsis,
	RotateCw,
	X,
} from "lucide-react";
import { Button, Card, Badge, InputText, Select, Switch, cn, Spinner } from "./controls";
import {
	type Battery,
	call,
	type Device,
	type Kind,
	KIND_LABEL,
	type Latency,
	type Missing,
	type Mode,
	type Nearby,
	newer,
	type Relay,
	SOURCE_LABEL,
	steady,
} from "./api";
import { KIND_ICON } from "./icons";
import { hasTwin, missingKey, oneDevice, toggleScope } from "./device-rules";
import { CodeEntry } from "./Pairing";
import { InputTest } from "./Inputs";

type PairedRelay = Pick<Relay, "id" | "name">;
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
	manage,
	relay,
	hostVersion,
	session,
	watching,
	bluetooth,
	screens,
	refresh,
	onPaired,
	onForgot,
}: {
	manage: boolean;
	relay: Relay;
	hostVersion?: string;
	session: boolean;
	watching: boolean;
	bluetooth: boolean;
	screens: boolean;
	refresh: () => Promise<void>;
	onPaired: (relay: PairedRelay) => void;
	onForgot: (id: string) => void;
}) {
	// Game devices come first, in a fixed order, so rows do not jump around when turned on or off.
	const devices = relay.devices
		.filter((d) => !d.blocked)
		.sort((a, b) => KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind) || a.title.localeCompare(b.title));
	const excluded = relay.devices.filter((d) => d.blocked);
	const missing = relay.missing ?? [];
	const unpaired = relay.pairing_required ?? relay.error?.includes("pair again") ?? false;
	const mismatch = relay.online && relay.version && hostVersion && relay.version !== hostVersion;
	const relayOlder = !!relay.version && hostVersion !== undefined && newer(hostVersion, relay.version);
	const slow = relay.online && relay.latency && !steady(relay.latency);
	const [repairing, setRepairing] = useState(false);
	const [pairing, setPairing] = useState(false);
	const [menu, setMenu] = useState(false);
	const twins = (d: Device) => hasTwin(d, devices, missing);

	// Pairing again keeps this relay's auto-connect choices; forgetting it would not.
	if (repairing) {
		const done = (paired: PairedRelay) => {
			setRepairing(false);
			onPaired(paired);
		};
		return <CodeEntry name={relay.name} address={relay.address} onCancel={() => setRepairing(false)} onPaired={done} />;
	}

	return (
		<section className={cn("flex flex-col gap-4", manage && "panel padded")}>
			<div className="flex flex-col gap-3">
				<header className="flex items-center gap-3">
					{manage ? (
						<>
							<div className="tile">
								<Server />
							</div>
							<div className="min-w-0 flex-1">
								<h2>{relay.name}</h2>
								<small>{relay.address}</small>
							</div>
							<span className={relay.online ? "badge" : "badge offline"}>
								{relay.online ? (
									<>
										<LockKeyhole size={14} aria-label="Encrypted" />
										Online
									</>
								) : unpaired ? (
									"Unpaired"
								) : (
									"Offline"
								)}
							</span>
						</>
					) : (
						<>
							<span
								className={cn(
									"size-2.5 shrink-0 rounded-full",
									relay.online ? "bg-success" : unpaired ? "bg-destructive" : "bg-warn",
								)}
								aria-hidden
							/>
							<div className="min-w-0 flex-1">
								<h2 className="flex items-center gap-2 text-lg font-medium">
									<span className="truncate">{relay.name}</span>
								</h2>
								<p className="truncate text-sm text-muted-foreground">
									{relay.online ? "Online" : unpaired ? "Unpaired" : "Offline"}
									{relay.online && relay.latency && (
										<span className={cn(slow && "text-warn")} title="Round trip to the relay over the last few seconds">
											{` · ${ms(relay.latency.average)}`}
										</span>
									)}
									{` · ${relay.address}`}
									{relay.version && ` · Plugover ${relay.version}`}
									{relay.online && " · Encrypted"}
								</p>
							</div>
						</>
					)}
					<Button
						size="icon"
						variant="ghost"
						aria-label={`Options for ${relay.name}`}
						aria-expanded={menu}
						onClick={() => setMenu((m) => !m)}
					>
						<Ellipsis className="size-4" />
					</Button>
				</header>
				{menu && (
					<div
						className="flex flex-wrap items-center justify-end gap-2 text-sm text-muted-foreground"
						onKeyDown={(e) => e.key === "Escape" && setMenu(false)}
					>
						{/* Pairing is useless where Bluetooth devices cannot connect (Windows hosts). */}
						{relay.online && bluetooth && (
							<Button size="sm" variant="ghost" onClick={() => (setPairing(true), setMenu(false))}>
								Bluetooth devices
							</Button>
						)}
						<Button size="sm" variant="ghost" onClick={() => setRepairing(true)}>
							Pair again
						</Button>
						<ForgetButton relay={relay} refresh={refresh} onForgot={() => onForgot(relay.id)} />
					</div>
				)}
			</div>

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
							"It was unpaired on the relay. Pair again with a new code to get its devices back."
						) : (
							<>
								Check that it is on, that the relay service runs and that its firewall allows TCP 7275 from this
								computer. <Cmd>plugover doctor</Cmd> on either machine says what is wrong.
							</>
						)}
					</p>
					{unpaired && (
						<Button className="mt-4" size="sm" onClick={() => setRepairing(true)}>
							Pair again
						</Button>
					)}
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

			{pairing && relay.online && (
				<BluetoothPairing relay={relay} onClose={() => setPairing(false)} refresh={refresh} />
			)}

			{slow && relay.latency && <SlowLink relay={relay.name} latency={relay.latency} />}

			{manage ? (
				<>
					{relay.online && (
						<div className="relay-list">
							<div className="spread py-3">
								<h2>USB devices</h2>
								<small>
									{devices.filter((d) => d.state === "here").length} of {devices.length} connected
								</small>
							</div>
							{devices.map((d) => {
								const Icon = KIND_ICON[d.kind] ?? KIND_ICON.other;
								return (
									<div key={d.busid} className="row">
										<Icon className="text-primary shrink-0" />
										<div className="grow">
											{d.title}
											<small>Port {d.busid}</small>
										</div>
										<span className={d.state === "here" ? "badge" : "dim"}>
											{d.state === "here" ? "Connected" : d.state === "elsewhere" ? "In use" : "Available"}
										</span>
									</div>
								);
							})}
							{!devices.length && <small>No shared devices</small>}
						</div>
					)}
					<details className="relay-info">
						<summary className="cursor-pointer">
							Relay details{relay.latency && relay.online && " · " + ms(relay.latency.average)}
						</summary>
						<div className="spread">
							<small>Relay ID</small>
							<code>{relay.id}</code>
						</div>
						{relay.version && (
							<div className="spread">
								<small>Plugover</small>
								{relay.version}
							</div>
						)}
						<div className="spread">
							<small>Excluded devices</small>
							{excluded.length}
						</div>
						<small>
							Manage USB sharing on {relay.name} with <code>plugover ui --relay</code>.
						</small>
					</details>
				</>
			) : (
				<div className="flex flex-col gap-2">
					<Card padding={false}>
						<div className="settings-labels">
							<span>Device</span>
							<span>Auto-connect</span>
						</div>
						{devices.map((d) => (
							<DeviceRow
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
								{relay.online
									? `Nothing plugged into ${relay.name} can be shared.`
									: "Devices show up here once the relay answers."}
							</p>
						)}
					</Card>
					{relay.online && excluded.length > 0 && (
						<details className="px-1 text-sm text-muted-foreground">
							<summary className="w-fit cursor-pointer rounded-sm hover:text-foreground">
								{excluded.length} {excluded.length === 1 ? "device" : "devices"} excluded
							</summary>
							<ul className="ml-4 mt-1 space-y-0.5">
								{excluded.map((d) => (
									<li key={d.busid} className="break-words">
										<span className="text-foreground">{d.title}</span> · {d.blocked}
									</li>
								))}
							</ul>
						</details>
					)}
				</div>
			)}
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

/** Without a device: one that is chosen but not plugged in. */
function KindTile({ device }: { device?: Device }) {
	const Icon = (device && KIND_ICON[device.kind]) ?? KIND_ICON.other;
	return (
		<div className={cn("tile", !device && "opacity-50")}>
			<Icon className="size-6" />
		</div>
	);
}

/** Same as LOW_BATTERY in src/cli.rs. */
const LOW_BATTERY = 15;

function BatteryLevel({ battery: b }: { battery: Battery }) {
	const low = b.percent <= LOW_BATTERY && !b.charging;
	const Icon = b.charging
		? BatteryCharging
		: low
			? BatteryWarning
			: b.percent < 40
				? BatteryLow
				: b.percent < 80
					? BatteryMedium
					: BatteryFull;
	return (
		<span className={cn("inline-flex items-center gap-1", low && "text-warn")}>
			<Icon className="size-4" aria-hidden />
			<span className="sr-only">Battery </span>
			{b.percent}%{b.charging && <span className="sr-only">, charging</span>}
		</span>
	);
}

function DeviceRow({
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
	device: Device;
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
	const here = d.state === "here";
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
	const note =
		busy ??
		(d.state === "elsewhere"
			? `${d.reserved ? "Reserved for" : "In use by"} ${d.lent_to}`
			: d.auto && !here && !session && !d.always
				? "Connects when a stream starts"
				: undefined);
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
	const toggleAuto = (on: boolean) => {
		const scope = toggleScope(d, serial, twins, on);
		return run("auto", { device: d.id, on, ...scope }, undefined, "Saving…");
	};

	return (
		<div className="border-b border-border last:border-0">
			<div className="flex items-center gap-4 p-4">
				<KindTile device={d} />
				<div className="min-w-0 flex-1">
					<p className="font-medium [overflow-wrap:anywhere]">{d.title}</p>
					{/* Wraps rather than cuts off on a phone: the note is what the row is there to say. */}
					<div className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted-foreground">
						<span>
							{KIND_LABEL[d.kind]}
							{showPort && ` · port ${d.busid}`}
							{modelRule && " · auto-connect on all ports"}
							{note && ` · ${note}`}
						</span>
						{d.battery && <BatteryLevel battery={d.battery} />}
						{here && <Badge size="sm">Connected</Badge>}
					</div>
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
						<p className="mt-1 break-words text-sm text-destructive">No force feedback. {d.no_force_feedback.advice}</p>
					)}
				</div>
				{owner && (
					<div className="flex shrink-0 items-center gap-1">
						<Button
							ref={takeButton}
							size="sm"
							variant="secondary"
							className={confirmingTake ? "h-auto max-w-32 whitespace-normal [overflow-wrap:anywhere]" : undefined}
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
							{confirmingTake ? `Take from ${owner}?` : "Take over"}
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
				<Switch
					className={OFF_RING}
					checked={d.auto}
					disabled={busy !== undefined}
					aria-label={`Auto-connect ${modelRule ? `all ports for ${d.title}` : deviceName}`}
					onCheckedChange={toggleAuto}
				/>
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
				<dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 px-4 pb-4 text-sm sm:pl-19">
					<dt className="text-muted-foreground">Maker</dt>
					<dd>{d.maker}</dd>
					<dt className="text-muted-foreground">USB ID</dt>
					<dd className="font-mono">{d.id}</dd>
					<dt className="text-muted-foreground">Port</dt>
					<dd className="font-mono">{d.busid}</dd>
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
									className="w-64"
								>
									<option value="game">Goes into the game</option>
									<option value="desktop">Stays with this computer</option>
								</Select>
							</dd>
						</>
					)}
					{d.auto && (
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
									className="w-64"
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
					{d.auto && (twins || narrowed) && (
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
											Use this timing for every {d.title} on this relay? This replaces individual auto-connect rules for
											this model.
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
					<dt className="pt-1.5 text-muted-foreground">Name and kind</dt>
					<dd className="min-w-0">
						<DeviceLabels key={JSON.stringify([d.id, d.serial])} relay={relay.id} device={d} refresh={refresh} />
					</dd>
				</dl>
			)}
			{open && here && screens && d.kind !== "keyboard" && d.kind !== "mouse" && (
				<InputTest relay={relay.id} busid={d.busid} title={d.title} family={d.pad ?? undefined} />
			)}
		</div>
	);
}

function DeviceLabels({ relay, device: d, refresh }: { relay: string; device: Device; refresh: () => Promise<void> }) {
	const [scope, setScope] = useState("device");
	const naming = d.naming;
	if (!naming) {
		const modelName = d.source === "user" ? d.title : null;
		const modelKind = d.source === "user" ? d.kind : null;
		const legacyNaming = {
			model_title: d.title,
			model_name: modelName,
			model_kind: modelKind,
			instance_name: null,
			serial: null,
		};
		return (
			<LabelForm
				key={JSON.stringify([d.id, modelName, modelKind])}
				device={d}
				naming={legacyNaming}
				refresh={refresh}
			/>
		);
	}
	const portHint = !naming.serial ? `This name stays with USB ID ${d.id} at port ${d.busid}.` : undefined;
	return (
		<div className="flex flex-col items-start gap-2">
			<Select
				value={scope}
				onValueChange={setScope}
				aria-label="Name scope"
				title={scope === "device" ? portHint : undefined}
				className="w-44"
			>
				<option value="device">This device</option>
				<option value="model">All of this model</option>
			</Select>
			{scope === "device" ? (
				<DeviceNameForm
					key={JSON.stringify([d.id, naming.serial, naming.instance_name])}
					relay={relay}
					device={d}
					naming={naming}
					refresh={refresh}
				/>
			) : (
				<LabelForm
					key={JSON.stringify([d.id, naming.model_name, naming.model_kind])}
					device={d}
					naming={naming}
					refresh={refresh}
				/>
			)}
		</div>
	);
}

function DeviceNameForm({
	relay,
	device: d,
	naming,
	refresh,
}: {
	relay: string;
	device: Device;
	naming: NonNullable<Device["naming"]>;
	refresh: () => Promise<void>;
}) {
	const [name, setName] = useState(naming.instance_name ?? "");
	const [busy, setBusy] = useState(false);
	const save = async (name?: string) => {
		setBusy(true);
		await act(
			"device_name",
			{ relay, device: d.id, busid: d.busid, serial: naming.serial, name },
			name ? `${name} saved` : "Device name reset",
			refresh,
		);
		setBusy(false);
	};
	return (
		<form
			onSubmit={(e) => {
				e.preventDefault();
				void save(name.trim() || undefined);
			}}
			className="flex flex-wrap items-center gap-2"
		>
			<InputText
				value={name}
				onChange={(e) => setName(e.target.value)}
				placeholder={naming.model_title}
				maxLength={60}
				aria-label={`Name for this ${d.title}`}
				className="w-56 max-w-full"
			/>
			<Button
				type="submit"
				size="sm"
				variant="secondary"
				disabled={busy || name.trim() === (naming.instance_name ?? "")}
			>
				Save
			</Button>
			{naming.instance_name && (
				<Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => save()}>
					Reset device name
				</Button>
			)}
		</form>
	);
}

function LabelForm({
	device: d,
	naming,
	refresh,
}: {
	device: Device;
	naming: NonNullable<Device["naming"]>;
	refresh: () => Promise<void>;
}) {
	const [name, setName] = useState(naming.model_name ?? "");
	const [kind, setKind] = useState<Kind | "automatic">(naming.model_kind ?? "automatic");
	const [busy, setBusy] = useState(false);
	const save = async (body: object, done: string) => {
		setBusy(true);
		await act("label", { device: d.id, ...body }, done, refresh);
		setBusy(false);
	};
	const submit = (e: FormEvent) => {
		e.preventDefault();
		save({ name: name.trim() || undefined, kind: kind === "automatic" ? undefined : kind }, "Model label saved");
	};

	return (
		<form onSubmit={submit} className="flex flex-wrap items-center gap-2">
			<InputText
				value={name}
				onChange={(e) => setName(e.target.value)}
				placeholder={naming.model_title}
				maxLength={60}
				aria-label={`Name for all devices with USB ID ${d.id}`}
				className="w-56 max-w-full"
			/>
			<Select
				value={kind}
				onValueChange={(k) => setKind(k as Kind | "automatic")}
				aria-label={`Kind for all devices with USB ID ${d.id}`}
				className="w-44"
			>
				<option value="automatic">Detected kind</option>
				{(Object.keys(KIND_LABEL) as Kind[]).map((k) => (
					<option key={k} value={k}>
						{KIND_LABEL[k]}
					</option>
				))}
			</Select>
			<Button
				type="submit"
				size="sm"
				variant="secondary"
				disabled={busy || (name.trim() === (naming.model_name ?? "") && kind === (naming.model_kind ?? "automatic"))}
			>
				Save model label
			</Button>
			{(naming.model_name || naming.model_kind) && (
				<Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => save({}, "Model label reset")}>
					Reset model label
				</Button>
			)}
		</form>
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
			<KindTile />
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

function ForgetButton({
	relay,
	refresh,
	onForgot,
}: {
	relay: Relay;
	refresh: () => Promise<void>;
	onForgot: () => void;
}) {
	const [confirming, setConfirming] = useState(false);
	if (!confirming) {
		return (
			<Button size="sm" variant="ghost" onClick={() => setConfirming(true)}>
				Forget {relay.name}
			</Button>
		);
	}
	return (
		<span role="alert" className="flex flex-wrap items-center justify-end gap-2">
			Forget {relay.name}? Its devices and your choices for them go until you pair again.
			<Button
				size="sm"
				variant="destructive"
				onClick={async () => (await act("forget", { relay: relay.id }, `Removed ${relay.name}`, refresh)) && onForgot()}
			>
				Forget
			</Button>
			<Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
				Cancel
			</Button>
		</span>
	);
}

/** BlueZ's icon names for the input devices it lists. */
const BT_ICON: Record<string, Kind> = {
	"input-gaming": "gamepad",
	"input-keyboard": "keyboard",
	"input-mouse": "mouse",
};

/** Pairs Bluetooth controllers and keyboards with the relay; once connected they show up as its devices. */
function BluetoothPairing({
	relay,
	onClose,
	refresh,
}: {
	relay: Relay;
	onClose: () => void;
	refresh: () => Promise<void>;
}) {
	const [nearby, setNearby] = useState<Nearby[]>();
	/** "scan", or the address being paired or forgotten. */
	const [busy, setBusy] = useState<string>();
	const run = async (op: string, body: object, what: string, done?: string) => {
		setBusy(what);
		try {
			const r = await call<{ nearby: Nearby[] }>(op, { relay: relay.id, ...body });
			setNearby(r.nearby);
			if (done) toast.success(done);
			await refresh();
		} catch (e) {
			toast.error((e as Error).message);
		}
		setBusy(undefined);
	};
	const scan = () => run("bt_scan", { seconds: 8 }, "scan");
	// biome-ignore lint/correctness/useExhaustiveDependencies: once, when it opens
	useEffect(() => void scan(), []);
	const scanning = busy === "scan";
	return (
		<Card padding={false}>
			<div className="flex items-center gap-4 border-b border-border p-4">
				<div className="tile">
					<Bluetooth className="size-6" />
				</div>
				<div className="min-w-0 flex-1">
					<p className="font-medium">Bluetooth</p>
					<p className="mt-0.5 text-sm text-muted-foreground">
						{scanning ? "Looking for devices in pairing mode…" : `Controllers and keyboards paired with ${relay.name}`}
					</p>
				</div>
				<Button size="icon" variant="ghost" aria-label="Look again" disabled={!!busy} onClick={scan}>
					<RotateCw className={cn("size-4", scanning && "animate-spin")} />
				</Button>
				<Button size="icon" variant="ghost" aria-label="Close Bluetooth" onClick={onClose}>
					<X className="size-4" />
				</Button>
			</div>
			{nearby?.map((d) => (
				<BluetoothRow key={d.address} device={d} busy={busy} run={run} />
			))}
			{nearby?.length === 0 && !scanning && (
				<p className="p-4 text-sm text-muted-foreground">
					Nothing found. Put the controller in pairing mode and look again.
				</p>
			)}
		</Card>
	);
}

function BluetoothRow({
	device: d,
	busy,
	run,
}: {
	device: Nearby;
	busy?: string;
	run: (op: string, body: object, what: string, done?: string) => Promise<void>;
}) {
	const [confirming, setConfirming] = useState(false);
	const Icon = KIND_ICON[BT_ICON[d.icon] ?? "gamepad"];
	const mine = busy === d.address;
	const name = d.name || d.address;
	return (
		<div className="flex flex-wrap items-center gap-4 border-b border-border p-4 last:border-0">
			<div className={cn("tile", !d.connected && "opacity-60")}>
				<Icon className="size-6" />
			</div>
			<div className="min-w-0 flex-1">
				<p className="font-medium [overflow-wrap:anywhere]">{name}</p>
				<div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted-foreground">
					<span className="[overflow-wrap:anywhere]">
						{d.address}
						{mine
							? d.paired
								? " · Forgetting…"
								: " · Pairing…"
							: !d.connected && (d.paired ? " · Turn it on to connect" : " · Ready to pair")}
					</span>
					{d.connected && <Badge size="sm">Connected</Badge>}
				</div>
			</div>
			{!d.paired ? (
				<Button
					size="sm"
					disabled={!!busy}
					onClick={() => run("bt_pair", { address: d.address }, d.address, `${name} is paired`)}
				>
					{mine ? <Spinner /> : "Pair"}
				</Button>
			) : confirming ? (
				<span role="alert" className="flex items-center gap-2 text-sm">
					<Button
						size="sm"
						variant="destructive"
						disabled={!!busy}
						onClick={() =>
							run("bt_forget", { address: d.address }, d.address, `${name} is forgotten`).then(() =>
								setConfirming(false),
							)
						}
					>
						{mine ? <Spinner /> : "Forget"}
					</Button>
					<Button size="sm" variant="ghost" disabled={mine} onClick={() => setConfirming(false)}>
						Cancel
					</Button>
				</span>
			) : (
				<Button size="sm" variant="ghost" disabled={!!busy} onClick={() => setConfirming(true)}>
					Forget
				</Button>
			)}
		</div>
	);
}
