import { Badge } from "@unom/ui/badge";
import { Button } from "@unom/ui/button";
import Card from "@unom/ui/card";
import { EmptyState } from "@unom/ui/empty-state";
import { InputText } from "@unom/ui/form/input-text";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@unom/ui/form/select";
import { Switch } from "@unom/ui/form/switch";
import { cn } from "@unom/ui/lib/utils";
import { Spinner } from "@unom/ui/spinner";
import { Toaster, toast } from "@unom/ui/toast";
import { BatteryCharging, BatteryFull, BatteryLow, BatteryMedium, BatteryWarning, Bluetooth, ChevronDown, ChevronLeft, Ellipsis, Monitor, Pause, Play, Plus, RotateCw, Unplug, X } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useId, useRef, useState } from "react";
import {
	ApiError,
	type Battery,
	call,
	type Device,
	type Axis,
	type Found,
	type InputNode,
	type Kind,
	KIND_LABEL,
	type Latency,
	type Missing,
	type Mode,
	type Nearby,
	type PadFamily,
	newer,
	type Relay,
	SOURCE_LABEL,
	type Status,
	steady,
} from "./api";
import { KIND_ICON } from "./icons";
import { latestRefresh } from "./latest-refresh";

const POLL_MS = 2000;
type PairedRelay = Pick<Relay, "id" | "name">;

const SESSION_LABEL = new Map([
	["cli", "CLI"],
	["sunshine", "Sunshine"],
	["apollo", "Apollo"],
	["vibeshine", "Vibeshine"],
	["polaris", "Polaris"],
	["hermes", "Hermes"],
	["parsec", "Parsec"],
	["steam", "Steam Remote Play"],
]);

/** `watching`: something on this host reports streams, which decides what auto does. */
const MODE_LABEL: Record<Mode, (watching: boolean) => string> = {
	auto: (watching) => `Automatically (${watching ? "during streams" : "always, nothing reports streams"})`,
	session: () => "Only during streams",
	always: () => "Always",
};
const EMBEDDED = window.self !== window.top;
const TOAST_COLORS = {
	"--normal-bg": "var(--color-neutral)",
	"--normal-border": "var(--color-border)",
	"--normal-text": "var(--color-foreground)",
} as React.CSSProperties;
/** Kinds in the order they are declared, game devices first. */
const KIND_ORDER = Object.keys(KIND_LABEL) as Kind[];
/** An off switch is the card's own color; the outline keeps it visible. */
const OFF_RING = "data-[state=unchecked]:ring-1 data-[state=unchecked]:ring-muted-foreground/40";

export function App() {
	const [lastStatus, setLastStatus] = useState<{ status: Status; at: Date }>();
	const [error, setError] = useState<ApiError>();
	const [adding, setAdding] = useState(false);
	const [waitingFor, setWaitingFor] = useState<PairedRelay[]>([]);
	const pendingPairings = useRef(new Map<string, PairedRelay>());

	const [{ refresh, invalidate }] = useState(() =>
		latestRefresh(
			async () => {
				try {
					return { status: await call<Status>("status") } as const;
				} catch (e) {
					return { error: e instanceof ApiError ? e : new ApiError(String(e), false) } as const;
				}
			},
			(result) => {
				if (!result.status) {
					setError(result.error);
					return;
				}
				setLastStatus({ status: result.status, at: new Date() });
				setError(undefined);

				const pending = pendingPairings.current;
				const before = pending.size;
				for (const [id, paired] of pending) {
					const relay = result.status.relays.find((relay) => relay.id === id);
					if (relay && !relay.online) continue;
					pending.delete(id);
					if (relay) {
						const count = relay.devices.filter((device) => !device.blocked).length;
						toast.success(`Paired with ${paired.name} · ${count} ${count === 1 ? "device" : "devices"} available`);
					}
				}
				if (pending.size !== before) setWaitingFor([...pending.values()]);
			},
		),
	);

	const paired = (relay: PairedRelay) => {
		pendingPairings.current.set(relay.id, relay);
		setWaitingFor([...pendingPairings.current.values()]);
		setAdding(false);
		void refresh();
	};
	const forgot = (id: string) => {
		if (pendingPairings.current.delete(id)) setWaitingFor([...pendingPairings.current.values()]);
	};

	// The next poll waits for the last answer, so a slow daemon is not sent a pile of requests.
	useEffect(() => {
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		const poll = async () => {
			await refresh();
			if (!stopped) timer = setTimeout(poll, POLL_MS);
		};
		void poll();
		return () => {
			stopped = true;
			clearTimeout(timer);
			invalidate();
		};
	}, [invalidate, refresh]);

	const status = lastStatus?.status;
	let content: React.ReactNode;
	if (!status && error?.offline) {
		content = (
			<EmptyState
				icon={Unplug}
				variant="error"
				title="Plugover host daemon is not running"
				description="Run the Plugover installer on this computer and pick Host. If it is installed already, plugover doctor says why it is not running."
			/>
		);
	} else if (error && !status) {
		content = <EmptyState icon={Unplug} variant="error" title="Could not load devices" description={error.message} />;
	} else if (!status) {
		content = (
			<div className="flex justify-center py-24">
				<Spinner />
			</div>
		);
	} else if (status.relays.length === 0 || adding) {
		content = <Setup onPaired={paired} onCancel={status.relays.length > 0 ? () => setAdding(false) : undefined} />;
	} else {
		content = (
			<>
				<StreamBanner status={status} />
				{status.update && (
					<Card muted className="flex-row items-center gap-4">
						<p className="text-sm">
							Plugover {status.update} is out. Update with <Cmd>plugover update</Cmd> on this computer and on each relay.
						</p>
					</Card>
				)}
				{status.relays.map((r) => (
					<RelayView
						key={r.id}
						relay={r}
						hostVersion={status.version}
						session={status.session}
						watching={status.watching}
						bluetooth={status.bluetooth}
						screens={status.screens}
						refresh={refresh}
						onPaired={paired}
						onForgot={forgot}
					/>
				))}
				{/* Close under the last relay rather than a whole section gap away. */}
				<div className="-mt-7">
					<Button size="sm" variant="ghost" onClick={() => setAdding(true)}>
						<Plus className="size-4" /> Pair another relay
					</Button>
				</div>
			</>
		);
	}

	return (
		<main className="mx-auto flex max-w-3xl flex-col gap-10 px-4 py-8 sm:px-6">
			{/* Inside the console its page header already says Plugover. */}
			{!EMBEDDED && <h1 className="-mb-4 text-2xl font-semibold tracking-tight">Plugover</h1>}
			{lastStatus && error && (
				<p role="status" title={error.message} className="text-sm text-warn">
					Showing the last known status · Updated at{" "}
					{lastStatus.at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}
				</p>
			)}
			{waitingFor.map((relay) => (
				<p key={relay.id} role="status" className="text-sm text-muted-foreground">
					Paired with {relay.name}. Waiting for its device list…
				</p>
			))}
			{content}
			{/* Sonner defaults to light; the console and this page are always dark, in the theme's colors. */}
			<Toaster theme="dark" style={TOAST_COLORS} />
		</main>
	);
}

/** What a stream does right now, the first thing to know on this page. */
function StreamBanner({ status }: { status: Status }) {
	const here = status.relays.flatMap((r) => r.devices.filter((d) => d.state === "here").map(() => r.name));
	const failing = status.relays.flatMap((r) => r.devices.filter((d) => d.error)).length;
	const from = [...new Set(here)];
	const count = (n: number) => `${n} ${n === 1 ? "device" : "devices"}`;
	const devices = count(here.length);
	const [source, ...moreSources] = (status.sessions ?? []).map((source) => SESSION_LABEL.get(source) ?? source);
	const Icon = status.session ? Play : Pause;
	return (
		<Card muted colorVariant={status.session ? "accent" : "default"} className="flex-row items-center gap-4">
			<Icon className={cn("size-5 shrink-0", status.session ? "text-primary" : "text-muted-foreground")} />
			<div className="min-w-0 flex-1">
				<p className="break-words font-medium">
					{status.session ? "Stream running" : "No stream"}
					{status.session && source && (
						<span className="text-sm font-normal text-muted-foreground">
							{" · "}{source}
							{moreSources.length > 0 && <MoreSessionSources sources={moreSources} />}
						</span>
					)}
				</p>
				<p className="text-sm text-muted-foreground">
					{status.session
						? here.length > 0
							? `${devices} connected from ${from.join(", ")}`
							: "No devices connected"
						: here.length > 0
							? `${devices} connected outside a stream`
							: status.watching
								? "Devices you turn on connect when a stream starts."
								: "Nothing here reports streams, so devices you turn on stay connected."}
				</p>
				{failing > 0 && <p className="text-sm text-destructive">{count(failing)} could not connect; see below.</p>}
			</div>
			<p className="hidden text-sm text-muted-foreground sm:block">
				{status.host}
				{status.version && ` · ${status.version}`}
			</p>
		</Card>
	);
}

function MoreSessionSources({ sources }: { sources: string[] }) {
	const [expanded, setExpanded] = useState(false);
	const details = useId();
	return (
		<>
			<button
				type="button"
				aria-expanded={expanded}
				aria-controls={details}
				className="ml-2 rounded border border-border px-1.5 text-xs text-foreground hover:bg-neutral-accent"
				onClick={() => setExpanded((open) => !open)}
			>
				+{sources.length}
				<span className="sr-only"> more stream {sources.length === 1 ? "source" : "sources"}</span>
			</button>
			<span id={details} hidden={!expanded} className={expanded ? "mt-1 block" : undefined}>
				{sources.join(", ")}
			</span>
		</>
	);
}

function Setup({ onPaired, onCancel }: { onPaired: (relay: PairedRelay) => void; onCancel?: () => void }) {
	const [found, setFound] = useState<Found[]>();
	const [target, setTarget] = useState<{ name: string; address: string }>();
	const [address, setAddress] = useState("");

	const discover = useCallback(async () => {
		setFound(undefined);
		try {
			setFound((await call<{ relays: Found[] }>("discover", {})).relays);
		} catch (e) {
			setFound([]);
			toast.error((e as Error).message);
		}
	}, []);

	useEffect(() => {
		void discover();
	}, [discover]);

	const pair = (name: string, address: string) => setTarget({ name, address });

	if (target) {
		return (
			<CodeEntry
				{...target}
				onCancel={() => setTarget(undefined)}
				onPaired={(relay) => {
					setTarget(undefined);
					onPaired(relay);
				}}
			/>
		);
	}

	const submit = (e: FormEvent) => {
		e.preventDefault();
		if (address.trim()) void pair(address.trim(), address.trim());
	};

	return (
		<section className="flex flex-col gap-6">
			{onCancel && <BackLink onClick={onCancel} />}
			<header>
				<h1 className="text-2xl font-semibold tracking-tight">Pair a relay</h1>
				<p className="mt-1 max-w-prose text-muted-foreground">
					The relay is the machine your devices are plugged into.
				</p>
			</header>

			<Card padding={false}>
				{found === undefined ? (
					<div className="flex items-center gap-3 p-5 text-muted-foreground">
						<Spinner /> Searching the local network
					</div>
				) : found.length === 0 ? (
					<p className="p-5 text-muted-foreground">
						No relays found. Check that the relay is running and its firewall allows TCP 7275 and UDP 5353.
					</p>
				) : (
					<ul>
						{found.map((f) => {
							// Older daemons only list addresses; the first is the best guess there.
							const address = f.address === undefined ? f.addresses[0] : f.address;
							return (
								<li key={f.id} className="flex items-center gap-4 border-b border-border p-4 last:border-0">
									<Monitor className="size-5 text-primary" />
									<div className="min-w-0 flex-1">
										<p className="font-medium">{f.name}</p>
										<p className="truncate text-sm text-muted-foreground">
											{address ?? `Not reachable from this computer (${f.addresses.join(", ") || "no address"})`}
										</p>
									</div>
									{f.paired ? (
										<Badge variant="success">Paired</Badge>
									) : (
										<Button disabled={!address} onClick={() => address && pair(f.name, address)}>
											Pair
										</Button>
									)}
								</li>
							);
						})}
					</ul>
				)}
			</Card>

			<div className="flex flex-wrap items-end justify-between gap-4">
				<form onSubmit={submit} className="flex flex-wrap items-end gap-2">
					<label className="flex flex-col gap-1 text-sm">
						<span className="text-muted-foreground">Relay address</span>
						<InputText value={address} onChange={(e) => setAddress(e.target.value)} placeholder="192.168.1.50" />
					</label>
					<Button type="submit" variant="secondary" className="h-input-height px-6">
						Pair
					</Button>
				</form>
				<Button variant="ghost" className="h-input-height" onClick={discover} disabled={found === undefined}>
					Search again
				</Button>
			</div>
		</section>
	);
}

function CodeEntry({
	name,
	address,
	onCancel,
	onPaired,
}: { name: string; address: string; onCancel: () => void; onPaired: (relay: PairedRelay) => void }) {
	const [code, setCode] = useState("");
	const [busy, setBusy] = useState(false);
	const [failure, setFailure] = useState<string>();
	const digits = code.replace(/\D/g, "");

	const submit = async (e: FormEvent) => {
		e.preventDefault();
		if (busy || digits.length !== 6) return;
		setBusy(true);
		setFailure(undefined);
		try {
			const { relay } = await call<{ relay: PairedRelay }>("pair", { address, code: digits });
			onPaired(relay);
		} catch (err) {
			setFailure((err as Error).message);
		} finally {
			setBusy(false);
		}
	};

	return (
		<section className="flex flex-col gap-6">
			<BackLink onClick={onCancel} disabled={busy} />
			<header>
				<h1 className="text-2xl font-semibold tracking-tight">Pair with {name}</h1>
				<p className="mt-1 max-w-prose text-muted-foreground">
					Enter the six-digit code from the relay. Its install prints one at the end.
				</p>
			</header>
			<Card className="gap-4">
				<form onSubmit={submit} className="flex flex-wrap items-center gap-3">
					<InputText
						value={code}
						onChange={(e) => setCode(e.target.value)}
						placeholder="000 000"
						inputMode="numeric"
						autoComplete="one-time-code"
						aria-label="Pairing code"
						disabled={busy}
						autoFocus
						className="w-44 text-center font-mono text-xl tracking-[0.3em] md:text-xl"
					/>
					<Button type="submit" className="h-input-height px-6" disabled={busy || digits.length !== 6}>
						{busy ? <Spinner /> : "Pair"}
					</Button>
				</form>
				{failure && <p role="alert" className="text-sm text-destructive">Pairing failed. {failure}</p>}
				<p className="text-sm text-muted-foreground">
					Lost it? Run <Cmd>plugover code</Cmd> on {name} as root or administrator for a new one. A code works once,
					for 15 minutes.
				</p>
			</Card>
		</section>
	);
}

function BackLink({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
	return (
		<div className="-mb-3">
			<Button size="sm" variant="ghost" className="-ml-3" onClick={onClick} disabled={disabled}>
				<ChevronLeft className="size-4" /> Back
			</Button>
		</div>
	);
}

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

function RelayView({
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
	const devices = relay.devices.filter((d) => !d.blocked).sort((a, b) => KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind) || a.title.localeCompare(b.title));
	const excluded = relay.devices.filter((d) => d.blocked);
	const missing = relay.missing ?? [];
	const unpaired = relay.error?.includes("pair again") ?? false;
	const mismatch = relay.online && relay.version && hostVersion && relay.version !== hostVersion;
	const relayOlder = !!relay.version && hostVersion !== undefined && newer(hostVersion, relay.version);
	const slow = relay.online && relay.latency && !steady(relay.latency);
	const [repairing, setRepairing] = useState(false);
	const [pairing, setPairing] = useState(false);
	const [menu, setMenu] = useState(false);
	// Keep port rules independent even while another device of this model is unplugged.
	const twins = (d: Device) => devices.some((o) => o.busid !== d.busid && o.id === d.id) || missing.some((m) => m.id === d.id && m.port != null);

	// Pairing again keeps this relay's auto-connect choices; forgetting it would not.
	if (repairing) {
		const done = (paired: PairedRelay) => {
			setRepairing(false);
			onPaired(paired);
		};
		return <CodeEntry name={relay.name} address={relay.address} onCancel={() => setRepairing(false)} onPaired={done} />;
	}

	return (
		<section className="flex flex-col gap-4">
			<div className="flex flex-col gap-3">
				<header className="flex items-center gap-3">
					<span
						className={cn("size-2.5 shrink-0 rounded-full", relay.online ? "bg-success" : unpaired ? "bg-destructive" : "bg-warn")}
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
					<Button size="icon" variant="ghost" aria-label={`Options for ${relay.name}`} aria-expanded={menu} onClick={() => setMenu((m) => !m)}>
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
						{unpaired ? `${relay.name} no longer knows this computer.` : `${relay.name} is not responding at ${relay.address}.`}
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

			{/* The version card above already says to update it. */}
			{relay.online && !relay.bound && !mismatch && (
				<Card muted className="border border-warn/50">
					<p className="text-sm">
						{relay.name} still uses the older handshake, which someone on your network could tamper with. Run <Cmd>plugover update</Cmd> on{" "}
						{relay.name}.
					</p>
				</Card>
			)}


			{pairing && relay.online && <BluetoothPairing relay={relay} onClose={() => setPairing(false)} refresh={refresh} />}

			{slow && relay.latency && <SlowLink relay={relay.name} latency={relay.latency} />}

			<div className="flex flex-col gap-2">
				<Card padding={false}>
					{devices.map((d) => (
						<DeviceRow
							key={d.busid}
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
						<MissingRow key={`${m.id}-${m.port ?? ""}`} relay={relay} device={m} refresh={refresh} />
					))}
					{devices.length + missing.length === 0 && (
						<p className="p-5 text-muted-foreground">
							{relay.online ? `Nothing plugged into ${relay.name} can be shared.` : "Devices show up here once the relay answers."}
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
		</section>
	);
}

/** Force feedback needs a quick and steady link, and a wobbly one is the usual cause of trouble. */
function SlowLink({ relay, latency }: { relay: string; latency: Latency }) {
	return (
		<Card muted className="border border-warn/50">
			<p className="text-sm">
				The network to {relay} is slow or uneven: {ms(latency.average)} on average, varying by {ms(latency.jitter)}. Force
				feedback needs a steady link; connecting both computers by cable usually fixes it.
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
		<div className={cn("grid size-11 shrink-0 place-items-center rounded-xl bg-neutral-accent text-primary", !device && "opacity-50")}>
			<Icon className="size-6" />
		</div>
	);
}

/** Same as LOW_BATTERY in src/cli.rs. */
const LOW_BATTERY = 15;

function BatteryLevel({ battery: b }: { battery: Battery }) {
	const low = b.percent <= LOW_BATTERY && !b.charging;
	const Icon = b.charging ? BatteryCharging : low ? BatteryWarning : b.percent < 40 ? BatteryLow : b.percent < 80 ? BatteryMedium : BatteryFull;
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
}: { relay: Relay; device: Device; twins: boolean; duplicateName: boolean; session: boolean; watching: boolean; screens: boolean; refresh: () => Promise<void> }) {
	const [open, setOpen] = useState(false);
	const [takeFrom, setTakeFrom] = useState<string>();
	const takeButton = useRef<HTMLButtonElement>(null);
	/** What the switch is doing right now, which can take a few seconds during a stream. */
	const [busy, setBusy] = useState<string>();
	const here = d.state === "here";
	const showPort = twins || duplicateName || d.auto_port;
	const deviceName = showPort ? `${d.title} at port ${d.busid}` : d.title;
	/** Its own serial number, which no twin shares: a rule for it follows it to any port. */
	const serial = d.naming?.serial ?? undefined;
	const narrowed = d.auto_port || d.auto_serial;
	const modelRule = d.auto && !narrowed && twins;
	/** A rule for just this device: by its serial number when it has its own, else by its port. */
	const justThis = () => (d.auto_port || !serial ? { port: d.busid } : { serial });
	const owner = d.state === "elsewhere" && !d.reserved && d.lent_to !== "another USB/IP client" ? d.lent_to ?? undefined : undefined;
	const confirmingTake = owner !== undefined && takeFrom === owner;
	useEffect(() => setTakeFrom(undefined), [owner]);
	const run = async (op: string, body: object, done: string | undefined, doing: string) => {
		setBusy(doing);
		await act(op, { relay: relay.id, ...body }, done, refresh);
		setBusy(undefined);
	};
	const note = busy ?? (d.state === "elsewhere"
		? `${d.reserved ? "Reserved for" : "In use by"} ${d.lent_to}`
		: d.auto && !here && !session && !d.always ? "Connects when a stream starts" : undefined);
	const toggleAuto = (on: boolean) => {
		const scope = narrowed || (on && twins) ? justThis() : {};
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
					{d.error && !busy && <p className="mt-1 break-words text-sm text-destructive">Could not connect: {d.error}</p>}
					{d.routed && <p className="mt-1 text-sm text-muted-foreground">Keyboard and mouse go into the stream's own screen ({d.routed})</p>}
					{d.route_error && <p className="mt-1 break-words text-sm text-destructive">The game's screen does not get its keyboard or mouse: {d.route_error}</p>}
					{/* Only for wheels whose driver is known; plugover doctor also names the others. */}
					{d.no_force_feedback?.driver && <p className="mt-1 break-words text-sm text-destructive">No force feedback. {d.no_force_feedback.advice}</p>}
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
								void run("attach", { busid: d.busid, take: true, expected_owner: owner }, `${deviceName} connected`, "Taking over…");
							}}
						>
							{confirmingTake ? `Take from ${owner}?` : "Take over"}
						</Button>
						{confirmingTake && (
							<Button size="icon" variant="ghost" aria-label={`Cancel takeover of ${deviceName}`} onClick={() => {
								setTakeFrom(undefined);
								takeButton.current?.focus();
							}}>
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
				<Button size="icon" variant="ghost" aria-label={`Details for ${deviceName}`} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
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
								>
									<SelectTrigger size="sm" aria-label={`Where ${d.title} types and points during streams`} className="w-64">
										<SelectValue />
									</SelectTrigger>
									<SelectContent>
										<SelectItem value="game">Goes into the game</SelectItem>
										<SelectItem value="desktop">Stays with this computer</SelectItem>
									</SelectContent>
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
								>
									<SelectTrigger size="sm" aria-label={`When ${d.title} connects`} className="w-64">
										<SelectValue />
									</SelectTrigger>
									<SelectContent>
										{(Object.keys(MODE_LABEL) as Mode[]).map((m) => (
											<SelectItem key={m} value={m}>
												{MODE_LABEL[m](watching)}
											</SelectItem>
										))}
									</SelectContent>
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
									aria-label={d.auto_port || !serial ? `Auto-connect only the ${d.title} on port ${d.busid}` : `Auto-connect only this ${d.title}, on any port`}
									onCheckedChange={(only) =>
										run(
											"auto",
											{ device: d.id, on: true, ...(only ? justThis() : {}), mode: d.mode },
											only
												? serial && !d.auto_port
													? `Auto-connect saved for this ${d.title}, on any port`
													: `Port ${d.busid} saved for ${d.title}`
												: `Auto-connect enabled on all ports for ${d.title}`,
											"Saving…",
										)
									}
								/>
							</dd>
						</>
					)}
					<dt className="pt-1.5 text-muted-foreground">Name and kind</dt>
					<dd className="min-w-0">
						<DeviceLabels key={JSON.stringify([d.id, d.serial])} relay={relay.id} device={d} refresh={refresh} />
					</dd>
				</dl>
			)}
			{open && here && d.kind !== "keyboard" && d.kind !== "mouse" && <InputTest relay={relay.id} busid={d.busid} title={d.title} family={d.pad ?? undefined} />}
		</div>
	);
}

/** Live readings of a device plugged in here, to see that it works before a game does. */
function InputTest({ relay, busid, title, family }: { relay: string; busid: string; title: string; family?: PadFamily }) {
	const [on, setOn] = useState(false);
	const [nodes, setNodes] = useState<InputNode[]>();
	const [error, setError] = useState<string>();
	useEffect(() => {
		if (!on) return;
		let stop = false;
		void (async () => {
			while (!stop) {
				try {
					const r = await call<{ nodes: InputNode[] }>("inputs", { relay, busid });
					if (!stop) {
						setNodes(r.nodes);
						setError(undefined);
					}
				} catch (e) {
					if (!stop) setError((e as Error).message);
				}
				await new Promise((done) => setTimeout(done, 80));
			}
		})();
		return () => {
			stop = true;
		};
	}, [on, relay, busid]);
	if (!on) {
		return (
			<div className="px-4 pb-4 sm:pl-19">
				<Button size="sm" variant="secondary" aria-label={`Test the controls of ${title}`} onClick={() => setOn(true)}>
					Test controls
				</Button>
			</div>
		);
	}
	return (
		<section aria-label={`Controls of ${title}`} className="flex flex-col gap-4 px-4 pb-4 sm:pl-19">
			<div className="flex flex-wrap items-center gap-3">
				<p className="text-sm text-muted-foreground">Move the sticks and press the buttons: this is what this computer reads.</p>
				<Button size="sm" variant="ghost" onClick={() => setOn(false)}>
					Stop
				</Button>
			</div>
			{error && <p className="text-sm text-destructive">{error}</p>}
			{nodes?.length === 0 && <p className="text-sm text-muted-foreground">It has no sticks, pedals or buttons to show.</p>}
			{nodes?.map((n, i) => (
				<InputNodeView key={`${i}-${n.name}`} node={n} family={family} />
			))}
		</section>
	);
}

const AXIS_NAME: Record<number, string> = { 0: "X", 1: "Y", 2: "Z", 3: "RX", 4: "RY", 5: "RZ", 6: "Throttle", 7: "Rudder", 8: "Wheel", 9: "Gas", 10: "Brake" };
const [SOUTH, EAST, NORTH, WEST] = [0x130, 0x131, 0x133, 0x134];
/** A pad's buttons by where they sit (Linux names them so), with what is printed on them for the
 * pads SDL knows; the face buttons are up, right, down, left. */
const PAD_BUTTON: Record<PadFamily | "other", { face?: [string, string, string, string]; rest: Record<number, string> }> = {
	other: { rest: { 0x136: "LB", 0x137: "RB", 0x138: "LT", 0x139: "RT", 0x13a: "Select", 0x13b: "Start", 0x13c: "Home", 0x13d: "L3", 0x13e: "R3" } },
	xbox: { face: ["Y", "B", "A", "X"], rest: { 0x136: "LB", 0x137: "RB", 0x138: "LT", 0x139: "RT", 0x13a: "View", 0x13b: "Menu", 0x13c: "Xbox", 0x13d: "LS", 0x13e: "RS" } },
	playstation: { face: ["△", "○", "✕", "□"], rest: { 0x136: "L1", 0x137: "R1", 0x138: "L2", 0x139: "R2", 0x13a: "Share", 0x13b: "Options", 0x13c: "PS", 0x13d: "L3", 0x13e: "R3" } },
	nintendo: { face: ["X", "A", "B", "Y"], rest: { 0x136: "L", 0x137: "R", 0x138: "ZL", 0x139: "ZR", 0x13a: "−", 0x13b: "+", 0x13c: "Home", 0x13d: "LS", 0x13e: "RS" } },
};
const [DPAD_UP, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT] = [0x220, 0x221, 0x222, 0x223];

/** Where an axis is between its ends, 0 to 1. */
const share = (a: Axis) => (a.max === a.min ? 0.5 : (a.value - a.min) / (a.max - a.min));

/** A pad (it has the bottom face button and a stick) is drawn as one; anything else, a wheel or
 * pedals or a flight stick, as bars and numbered buttons, the way games number them. */
function InputNodeView({ node: n, family }: { node: InputNode; family?: PadFamily }) {
	const labels = PAD_BUTTON[family ?? "other"];
	const axis = (code: number) => n.axes.find((a) => a.code === code);
	const down = (code: number) => n.pressed.includes(code);
	const pad = n.buttons.includes(SOUTH) && axis(0) !== undefined && axis(1) !== undefined;
	const drawn = new Set<number>(pad ? [0, 1, 3, 4, 2, 5, 16, 17] : []);
	const padButtons = new Set<number>(pad ? [SOUTH, EAST, NORTH, WEST, DPAD_UP, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT, 0x13d, 0x13e] : []);
	const bars = n.axes.filter((a) => !drawn.has(a.code) && (a.code < 16 || a.code > 23));
	const hat = (code: number) => Math.sign(axis(code)?.value ?? 0);
	const dpad = { up: down(DPAD_UP) || hat(17) < 0, down: down(DPAD_DOWN) || hat(17) > 0, left: down(DPAD_LEFT) || hat(16) < 0, right: down(DPAD_RIGHT) || hat(16) > 0 };
	const rest = n.buttons.filter((b) => !padButtons.has(b));
	return (
		<div className="flex flex-col gap-3 rounded-lg border border-border p-3">
			{n.name && <p className="text-sm font-medium">{n.name}</p>}
			{pad && (
				<div className="flex flex-wrap items-center gap-6">
					<Stick x={axis(0)} y={axis(1)} pressed={down(0x13d)} label="Left stick" />
					<Cross label="D-pad" lit={dpad} />
					<Cross label="Face buttons" lit={{ up: down(NORTH), right: down(EAST), down: down(SOUTH), left: down(WEST) }} names={labels.face} round />
					{axis(3) && axis(4) && <Stick x={axis(3)} y={axis(4)} pressed={down(0x13e)} label="Right stick" />}
					{[2, 5].map((c) => {
						const a = axis(c);
						return a && <Bar key={c} label={c === 2 ? "Left trigger" : "Right trigger"} value={share(a)} vertical />;
					})}
				</div>
			)}
			{bars.length > 0 && (
				<div className="flex flex-col gap-1.5">
					{bars.map((a) => (
						<Bar key={a.code} label={AXIS_NAME[a.code] ?? `Axis ${a.code}`} value={share(a)} />
					))}
				</div>
			)}
			{rest.length > 0 && (
				<div className="flex flex-wrap gap-1.5">
					{rest.map((b) => (
						<span
							key={b}
							className={cn(
								"min-w-9 rounded-md border px-2 py-0.5 text-center text-xs tabular-nums",
								down(b) ? "border-primary bg-primary text-primary-foreground" : "border-border text-muted-foreground",
							)}
						>
							{(pad && labels.rest[b]) || n.buttons.indexOf(b) + 1}
							<span className="sr-only">{down(b) ? " pressed" : ""}</span>
						</span>
					))}
				</div>
			)}
		</div>
	);
}

function Stick({ x, y, pressed, label }: { x?: Axis; y?: Axis; pressed: boolean; label: string }) {
	const [cx, cy] = [x ? share(x) : 0.5, y ? share(y) : 0.5];
	return (
		<svg viewBox="0 0 64 64" className="size-16" role="img" aria-label={`${label}: ${Math.round(cx * 200 - 100)}, ${Math.round(cy * 200 - 100)}`}>
			<circle cx="32" cy="32" r="30" className={cn("stroke-border", pressed ? "fill-primary/20" : "fill-muted")} strokeWidth="2" />
			<circle cx={8 + cx * 48} cy={8 + cy * 48} r="7" className="fill-primary" />
		</svg>
	);
}

function Cross({ label, lit, round, names }: { label: string; lit: Record<"up" | "down" | "left" | "right", boolean>; round?: boolean; names?: [string, string, string, string] }) {
	const spots = { up: [24, 4], right: [44, 24], down: [24, 44], left: [4, 24] } as const;
	const order = ["up", "right", "down", "left"] as const;
	return (
		<svg viewBox="0 0 64 64" className="size-16" role="img" aria-label={`${label}: ${Object.keys(lit).filter((k) => lit[k as keyof typeof lit]).join(", ") || "none"}`}>
			{(Object.keys(spots) as (keyof typeof spots)[]).map((k) => (
				<rect key={k} x={spots[k][0]} y={spots[k][1]} width="16" height="16" rx={round ? 8 : 3} className={lit[k] ? "fill-primary" : "fill-muted stroke-border"} />
			))}
			{names &&
				order.map((k, i) => (
					<text key={k} x={spots[k][0] + 8} y={spots[k][1] + 8} textAnchor="middle" dominantBaseline="central" fontSize="9" className={lit[k] ? "fill-primary-foreground" : "fill-muted-foreground"} aria-hidden>
						{names[i]}
					</text>
				))}
		</svg>
	);
}

function Bar({ label, value, vertical }: { label: string; value: number; vertical?: boolean }) {
	const pct = `${Math.round(Math.min(1, Math.max(0, value)) * 100)}%`;
	if (vertical) {
		return (
			<div className="flex flex-col items-center gap-1" role="meter" aria-label={label} aria-valuenow={Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100}>
				<div className="relative h-16 w-3 overflow-hidden rounded-full bg-muted">
					<div className="absolute inset-x-0 bottom-0 bg-primary" style={{ height: pct }} />
				</div>
				<span className="text-xs text-muted-foreground">{label}</span>
			</div>
		);
	}
	return (
		<div className="grid grid-cols-[5rem_1fr] items-center gap-3" role="meter" aria-label={label} aria-valuenow={Math.round(value * 100)} aria-valuemin={0} aria-valuemax={100}>
			<span className="truncate text-xs text-muted-foreground">{label}</span>
			<div className="relative h-2 overflow-hidden rounded-full bg-muted">
				<div className="absolute inset-y-0 left-0 bg-primary" style={{ width: pct }} />
			</div>
		</div>
	);
}

function DeviceLabels({ relay, device: d, refresh }: { relay: string; device: Device; refresh: () => Promise<void> }) {
	const [scope, setScope] = useState("device");
	const naming = d.naming;
	if (!naming) {
		const modelName = d.source === "user" ? d.title : null;
		const modelKind = d.source === "user" ? d.kind : null;
		const legacyNaming = { model_title: d.title, model_name: modelName, model_kind: modelKind, instance_name: null, serial: null };
		return <LabelForm key={JSON.stringify([d.id, modelName, modelKind])} device={d} naming={legacyNaming} refresh={refresh} />;
	}
	const portHint = !naming.serial ? `This name stays with USB ID ${d.id} at port ${d.busid}.` : undefined;
	return (
		<div className="flex flex-col items-start gap-2">
			<Select value={scope} onValueChange={setScope}>
				<SelectTrigger size="sm" aria-label="Name scope" title={scope === "device" ? portHint : undefined} className="w-44">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value="device">This device</SelectItem>
					<SelectItem value="model">All of this model</SelectItem>
				</SelectContent>
			</Select>
			{scope === "device" ? (
				<DeviceNameForm key={JSON.stringify([d.id, naming.serial, naming.instance_name])} relay={relay} device={d} naming={naming} refresh={refresh} />
			) : (
				<LabelForm key={JSON.stringify([d.id, naming.model_name, naming.model_kind])} device={d} naming={naming} refresh={refresh} />
			)}
		</div>
	);
}

function DeviceNameForm({
	relay,
	device: d,
	naming,
	refresh,
}: { relay: string; device: Device; naming: NonNullable<Device["naming"]>; refresh: () => Promise<void> }) {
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
			<Button type="submit" size="sm" variant="secondary" disabled={busy || name.trim() === (naming.instance_name ?? "")}>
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
}: { device: Device; naming: NonNullable<Device["naming"]>; refresh: () => Promise<void> }) {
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
			<Select value={kind} onValueChange={(k) => setKind(k as Kind | "automatic")}>
				<SelectTrigger size="sm" aria-label={`Kind for all devices with USB ID ${d.id}`} className="w-44">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value="automatic">Detected kind</SelectItem>
					{(Object.keys(KIND_LABEL) as Kind[]).map((k) => (
						<SelectItem key={k} value={k}>
							{KIND_LABEL[k]}
						</SelectItem>
					))}
				</SelectContent>
			</Select>
			<Button type="submit" size="sm" variant="secondary" disabled={busy || (name.trim() === (naming.model_name ?? "") && kind === (naming.model_kind ?? "automatic"))}>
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
		await act("auto", { relay: relay.id, device: m.id, on: false, port: m.port ?? undefined, serial: m.serial ?? undefined }, `${m.title} removed`, refresh);
		setBusy(false);
	};
	const reset = async () => {
		if (!m.named) return;
		setBusy(true);
		await act("device_name", { relay: relay.id, device: m.id, busid: m.named.port, serial: m.named.serial }, "Device name reset", refresh);
		setBusy(false);
	};
	return (
		<div className="flex items-center gap-4 border-b border-border p-4 last:border-0">
			<KindTile />
			<div className="min-w-0 flex-1">
				<p className="font-medium text-muted-foreground [overflow-wrap:anywhere]">{m.title}</p>
				<p className="mt-0.5 text-sm text-muted-foreground">
					{relay.online ? `Not plugged into ${relay.name}${m.port ? ` at port ${m.port}` : ""}` : "Waiting for the relay"}
				</p>
			</div>
			{m.named && (
				<Button type="button" size="sm" variant="ghost" disabled={busy} onClick={reset}>
					Reset device name
				</Button>
			)}
			<Switch checked disabled={busy} aria-label={`Use ${m.title} here`} onCheckedChange={off} />
			{/* Where the details button sits in the other rows. */}
			<div className="size-9 shrink-0" />
		</div>
	);
}

function ForgetButton({ relay, refresh, onForgot }: { relay: Relay; refresh: () => Promise<void>; onForgot: () => void }) {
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
			<Button size="sm" variant="destructive" onClick={async () => (await act("forget", { relay: relay.id }, `Removed ${relay.name}`, refresh)) && onForgot()}>
				Forget
			</Button>
			<Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
				Cancel
			</Button>
		</span>
	);
}

/** BlueZ's icon names for the input devices it lists. */
const BT_ICON: Record<string, Kind> = { "input-gaming": "gamepad", "input-keyboard": "keyboard", "input-mouse": "mouse" };

/** Pairs Bluetooth controllers and keyboards with the relay; once connected they show up as its devices. */
function BluetoothPairing({ relay, onClose, refresh }: { relay: Relay; onClose: () => void; refresh: () => Promise<void> }) {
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
				<div className="grid size-11 shrink-0 place-items-center rounded-xl bg-neutral-accent text-primary">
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
				<p className="p-4 text-sm text-muted-foreground">Nothing found. Put the controller in pairing mode and look again.</p>
			)}
		</Card>
	);
}

function BluetoothRow({
	device: d,
	busy,
	run,
}: { device: Nearby; busy?: string; run: (op: string, body: object, what: string, done?: string) => Promise<void> }) {
	const [confirming, setConfirming] = useState(false);
	const Icon = KIND_ICON[BT_ICON[d.icon] ?? "gamepad"];
	const mine = busy === d.address;
	const name = d.name || d.address;
	return (
		<div className="flex flex-wrap items-center gap-4 border-b border-border p-4 last:border-0">
			<div className={cn("grid size-11 shrink-0 place-items-center rounded-xl bg-neutral-accent text-primary", !d.connected && "opacity-60")}>
				<Icon className="size-6" />
			</div>
			<div className="min-w-0 flex-1">
				<p className="font-medium [overflow-wrap:anywhere]">{name}</p>
				<div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted-foreground">
					<span className="[overflow-wrap:anywhere]">
						{d.address}
						{mine ? (d.paired ? " · Forgetting…" : " · Pairing…") : !d.connected && (d.paired ? " · Turn it on to connect" : " · Ready to pair")}
					</span>
					{d.connected && <Badge size="sm">Connected</Badge>}
				</div>
			</div>
			{!d.paired ? (
				<Button size="sm" disabled={!!busy} onClick={() => run("bt_pair", { address: d.address }, d.address, `${name} is paired`)}>
					{mine ? <Spinner /> : "Pair"}
				</Button>
			) : confirming ? (
				<span role="alert" className="flex items-center gap-2 text-sm">
					<Button
						size="sm"
						variant="destructive"
						disabled={!!busy}
						onClick={() => run("bt_forget", { address: d.address }, d.address, `${name} is forgotten`).then(() => setConfirming(false))}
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
