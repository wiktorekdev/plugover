import { useState, useEffect } from "react";
import {
	Bluetooth,
	Check,
	Copy,
	KeyRound,
	LockKeyhole,
	Monitor,
	Network,
	Plus,
	RefreshCw,
	ShieldCheck,
	Unplug,
	Usb,
	X,
} from "lucide-react";
import { toast } from "sonner";
import { Equipment } from "./Equipment";
import { type Kind, call, KIND_LABEL } from "./api";
import { Button, LoadingRows, Select, Sheet, Spinner } from "./controls";
import { useRequest, useAction } from "./Management";
import { useSegment } from "./useSegment";
import { portLabel } from "./port";

type Host = { id: string; name: string };
type LocalDevice = { id: string; title: string; busid: string; blocked?: string | null; kind?: Kind };
type Sharing = string[] | null;
type LocalInfo = {
	name: string;
	port: number;
	share: Sharing;
	devices: LocalDevice[];
	hosts: Host[];
	live?: { online: string[]; loans: Record<string, string> } | null;
	pairing_expires?: number | null;
};
type Code = { code: string; expires: number };

function PairHost({ info, close, load }: { info: LocalInfo; close: () => void; load: () => Promise<void> }) {
	const [code, setCode] = useState<Code>();
	const [remaining, tick] = useState(0);
	const { perform, pending, problem } = useAction();
	const [previous, setPrevious] = useState(info.hosts);
	const paired = info.hosts.find((h) => !previous.some((old) => old.id === h.id));
	const valid = code && remaining > 0 && info.pairing_expires === code.expires;
	useEffect(() => {
		if (!code) return;
		const timer = setInterval(() => tick(Math.max(0, code.expires - Math.floor(Date.now() / 1000))), 1000);
		return () => clearInterval(timer);
	}, [code]);
	const generate = () =>
		perform(async () => {
			setPrevious(info.hosts);
			const next = await call<Code>("code", {});
			await load();
			tick(Math.max(0, next.expires - Math.floor(Date.now() / 1000)));
			setCode(next);
		});
	return (
		<Sheet
			title={paired ? "Host paired" : "Pair a host"}
			subtitle={
				paired
					? paired.name + " can now use shared devices."
					: "On the gaming PC, open Plugover and choose Pair relay, then " + info.name + "."
			}
			close={close}
			busy={pending}
			className="local-pair"
		>
			{paired ? (
				<Button onClick={close}>
					<Check />
					Done
				</Button>
			) : (
				<>
					{valid ? (
						<div className="local-code">
							<div>
								<strong>
									{code.code.slice(0, 3)} {code.code.slice(3)}
								</strong>
								<Button
									variant="ghost"
									size="icon"
									aria-label="Copy pairing code"
									onClick={() =>
										toast.promise(
											Promise.resolve().then(() => navigator.clipboard.writeText(code.code)),
											{ success: "Code copied", error: "Clipboard unavailable" },
										)
									}
								>
									<Copy />
								</Button>
							</div>
							<small>
								Expires in {Math.floor(remaining / 60)}:{String(remaining % 60).padStart(2, "0")}
							</small>
						</div>
					) : code ? (
						<p role="status">This pairing code is no longer active.</p>
					) : null}
					<div className="local-warning">
						<ShieldCheck />
						<small>Only pair a trusted PC. It can manage devices and install signed updates.</small>
					</div>
					{problem}
					<Button disabled={pending} variant={valid ? "secondary" : "primary"} onClick={generate}>
						{pending ? <Spinner /> : <KeyRound />}
						{valid ? "Generate new code" : "Generate pairing code"}
					</Button>
				</>
			)}
		</Sheet>
	);
}

export function LocalRelay() {
	const [pairing, pair] = useState(false);
	const { data, load, busy, error } = useRequest<LocalInfo>("local_relay", true, pairing ? 1500 : 4000);
	const { pending, perform, problem } = useAction();
	const [remove, ask] = useState<Host>();
	const [filter, select] = useState("");
	const [refreshing, refresh] = useState(false);
	if (!data)
		return error ? (
			<div className="stack">
				<p className="notice" role="alert">
					{error}
				</p>
				<Button onClick={load}>Try again</Button>
			</div>
		) : (
			<LoadingRows label="Loading relay" count={3} />
		);
	const live = error ? null : data.live;
	const selected = data.hosts.find((h) => h.id === filter && live && Object.values(live.loans).includes(h.id));
	return (
		<section className="local-page" aria-label={data.name}>
			<header className="relay-head">
				<div className="relay-id">
					<h2>
						<span>{data.name}</span>
						<i className={live ? "" : "off"} aria-label={live ? "Online" : "Status unavailable"} />
					</h2>
					<small>
						<Network />
						TCP {data.port}
					</small>
				</div>
				<div className="actions">
					<Button
						size="icon"
						variant="ghost"
						aria-label="Refresh"
						title="Refresh"
						disabled={busy}
						onClick={async () => {
							refresh(true);
							await load();
							refresh(false);
						}}
					>
						<RefreshCw className={refreshing ? "animate-spin" : ""} />
					</Button>
					<Button onClick={() => pair(true)}>
						<Plus />
						Pair host
					</Button>
				</div>
			</header>
			{error && (
				<p className="notice" role="alert">
					{error}
				</p>
			)}
			<section className="local-section">
				<h2>Paired hosts</h2>
				<div className="panel">
					{!data.hosts.length && (
						<div className="empty-note">
							<Monitor />
							Pair a gaming PC to use these devices.
						</div>
					)}
					{data.hosts.map((h) => {
						const online = live?.online.includes(h.id);
						const used = data.devices.filter((d) => live?.loans[d.busid] === h.id);
						const active = selected?.id === h.id;
						return (
							<div key={h.id} className="local-host">
								<div className="host-computer">
									<span>
										<Monitor />
										<i className={online ? "" : "off"} />
									</span>
									<div>
										<strong title={h.id}>{h.name}</strong>
										<small>{!live ? "Status unavailable" : online ? "Online" : "Offline"}</small>
									</div>
								</div>
								{used.length ? (
									<button
										className="host-route"
										aria-label={"Show devices on " + h.name}
										aria-pressed={active}
										onClick={() => select(active ? "" : h.id)}
									>
										<span className="route-line" aria-hidden />
										{used.slice(0, 5).map((d) => (
											<span title={d.title} key={d.busid}>
												<Equipment kind={d.kind ?? "other"} />
											</span>
										))}
										<span>
											{used.length} {used.length === 1 ? "device" : "devices"} in use
										</span>
									</button>
								) : (
									<small className="host-idle">{live ? "No devices in use" : ""}</small>
								)}
								<Button variant="ghost" size="sm" onClick={() => ask(h)} aria-label={"Unpair " + h.name}>
									<Unplug />
									Unpair
								</Button>
							</div>
						);
					})}
				</div>
			</section>
			<SharingEditor
				devices={data.devices}
				share={data.share}
				hosts={data.hosts}
				live={live}
				selected={selected}
				clear={() => select("")}
				save={async (share, previous) => {
					try {
						await call("sharing", { share, previous });
					} finally {
						await load();
					}
				}}
			/>
			{pairing && <PairHost info={data} load={load} close={() => pair(false)} />}
			{remove && (
				<Sheet
					title={"Unpair " + remove.name + "?"}
					subtitle="Its devices will return to this relay. To reconnect, pair the host with a new code."
					busy={pending}
					close={() => ask(undefined)}
				>
					{problem}
					<div className="actions">
						<Button
							disabled={pending}
							variant="destructive"
							onClick={() =>
								perform(async () => {
									await call("unpair_host", { id: remove.id });
									ask(undefined);
									select("");
									await load();
									toast.success("Unpaired " + remove.name);
								})
							}
						>
							Unpair
						</Button>
						<Button disabled={pending} variant="secondary" onClick={() => ask(undefined)}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</section>
	);
}

type EditorProps = Pick<LocalInfo, "devices" | "share" | "live"> & {
	hosts?: Host[];
	selected?: Host;
	clear?: () => void;
	save: (share: Sharing, previous: Sharing) => Promise<void>;
};
export function SharingEditor({ devices, share, save, hosts = [], live, selected, clear }: EditorProps) {
	const [filter, select] = useState("All");
	const indicator = useSegment<HTMLDivElement>(filter);
	const [saving, setSaving] = useState("");
	const [confirm, ask] = useState<{
		title: string;
		description: string;
		next: Sharing;
		previous: Sharing;
		id: string;
	}>();
	const groups = new Map<string, LocalDevice[]>();
	for (const d of devices) {
		const key = d.blocked ? "blocked-" + d.busid : d.id;
		const group = groups.get(key) ?? [];
		group.push(d);
		groups.set(key, group);
	}
	const eligible = [...groups].filter(([, ds]) => !ds[0].blocked).map(([id]) => id);
	for (const id of share ?? []) if (!groups.has(id)) groups.set(id, []);
	const rows = [...groups].map(([key, ports]) => {
		const d = ports[0];
		const shared = !d?.blocked && (share === null || share.includes(key));
		const owners = hosts.filter((h) => ports.some((p) => live?.loans[p.busid] === h.id));
		return { key, ports, d, shared, owners };
	});
	const count = rows.filter((r) => r.shared).length;
	const visible = rows.filter((r) =>
		selected ? r.owners.includes(selected) : filter === "All" || r.shared === (filter === "Shared"),
	);
	async function edit(id: string, next: Sharing, previous: Sharing) {
		if (saving) return;
		setSaving(id);
		try {
			await save(next, previous);
			toast.success(
				id === "*"
					? next === null
						? "All eligible devices shared"
						: "New models will stay local"
					: next?.includes(id)
						? "Device shared"
						: "Device unshared",
			);
		} catch (e) {
			toast.error((e as Error).message);
		} finally {
			setSaving("");
			ask(undefined);
		}
	}
	return (
		<section className="local-section">
			<div className="local-toolbar">
				<h2>Devices</h2>
				<div ref={indicator} className="segmented" role="group" aria-label="Filter devices">
					{["All", "Shared", "Local"].map((item, i) => (
						<button
							key={item}
							aria-pressed={filter === item}
							onClick={() => {
								select(item);
								clear?.();
							}}
						>
							{item}
							<span>{[rows.length, count, rows.length - count][i]}</span>
						</button>
					))}
				</div>
				{selected && (
					<Button size="sm" variant="connect" onClick={clear}>
						{selected.name}
						<X />
					</Button>
				)}
				<label>
					New models
					<Select
						aria-label="New models"
						disabled={!!saving}
						value={share === null ? "all" : "only"}
						onValueChange={(v) =>
							v === "all"
								? ask({
										title: "Share all eligible devices?",
										description: "All paired hosts will have access to current and future models.",
										previous: share,
										next: null,
										id: "*",
									})
								: edit("*", eligible, share)
						}
					>
						<option value="only">Keep local</option>
						<option value="all">Share all</option>
					</Select>
				</label>
			</div>
			<div className="panel local-inventory">
				<div className="inventory-line inventory-heading">
					<span>Device</span>
					<span>Connection</span>
					<span>Access</span>
					<span>In use by</span>
					<span />
				</div>
				{!visible.length && (
					<div className="empty-note">
						<Usb />
						{!rows.length ? "Connect a USB or Bluetooth device to this relay." : "No matching devices."}
					</div>
				)}
				{visible.map(({ key, ports, d, shared, owners }) => {
					const locked = !!d?.blocked;
					const action = shared ? "Unshare" : "Share";
					const title = d?.title ?? "Unplugged model";
					return (
						<div className="inventory-line inventory-device" key={key}>
							<div className="device-name">
								<Equipment kind={d?.kind ?? "other"} />
								<div>
									<strong>{title}</strong>
									<small>
										{locked ? d.blocked : d?.kind ? KIND_LABEL[d.kind] : key}
										{ports.length > 1 && " · " + ports.length + " devices"}
									</small>
								</div>
							</div>
							<div className="port-list">
								{!ports.length ? (
									<small>Unplugged</small>
								) : (
									ports.map((p) => (
										<div key={p.busid} className="transport">
											{p.busid.startsWith("bt-") ? <Bluetooth /> : <Usb />}
											{portLabel(p.busid)}
										</div>
									))
								)}
							</div>
							<div className={"access-state " + (shared ? "open" : "")}>
								{locked ? <LockKeyhole /> : <i />}
								{locked ? "Always local" : shared ? "Shared" : owners.length ? "Local after return" : "Local only"}
							</div>
							<div className={"local-owner " + (owners.length ? "using" : "")}>
								{owners.length ? (
									<>
										<Monitor />
										{owners.map((h) => h.name).join(", ")}
									</>
								) : (
									<span>{live ? "Not in use" : "Unknown"}</span>
								)}
							</div>
							<div className="inventory-action">
								{!locked && (
									<Button
										size="sm"
										disabled={!!saving}
										variant={shared ? "secondary" : "connect"}
										aria-label={action + " " + key}
										title={action + " " + title + " · " + key}
										onClick={() => {
											const next = shared ? (share ?? eligible).filter((k) => k !== key) : [...(share ?? []), key];
											if (share === null)
												ask({
													id: key,
													title: "Unshare " + title + "?",
													description:
														"Other connected models stay shared. New models will stay local until you share them.",
													next,
													previous: share,
												});
											else void edit(key, next, share);
										}}
									>
										{saving === key && <Spinner />}
										{action}
									</Button>
								)}
							</div>
						</div>
					);
				})}
			</div>
			{confirm && (
				<Sheet title={confirm.title} subtitle={confirm.description} close={() => ask(undefined)} busy={!!saving}>
					<div className="actions">
						<Button disabled={!!saving} onClick={() => edit(confirm.id, confirm.next, confirm.previous)}>
							{confirm.next === null ? "Share all" : "Unshare"}
						</Button>
						<Button disabled={!!saving} variant="secondary" onClick={() => ask(undefined)}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</section>
	);
}
