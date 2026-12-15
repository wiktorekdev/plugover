import { ShareButton, type useSharing } from "./ShareButton";
import { WITHHELD } from "./sharing";
import { useEffect, useRef, useState } from "react";
import * as Menu from "@radix-ui/react-dropdown-menu";
import { Ellipsis, BluetoothSearching, RefreshCw, Trash2, Unplug } from "lucide-react";
import { toast } from "sonner";
import { Equipment } from "./Equipment";
import { Button, LoadingRows, Sheet, Spinner } from "./controls";
import { call, type Kind, type Relay, type Nearby } from "./api";

const icons: Record<string, Kind> = { "input-gaming": "gamepad", "input-keyboard": "keyboard", "input-mouse": "mouse" };

export function BluetoothPairing({
	access,
	relay,
	refresh,
	onClose,
}: {
	access: ReturnType<typeof useSharing>;
	relay: Relay;
	refresh: () => Promise<void>;
	onClose: () => void;
}) {
	const [known, setKnown] = useState<Nearby[]>();
	const [found, setFound] = useState<Nearby[]>([]);
	const [busy, setBusy] = useState("list");
	const [scanned, setScanned] = useState(false);
	const [problem, setProblem] = useState("");
	const [forget, setForget] = useState<Nearby>();
	const [scanning, scan] = useState(false);
	const epoch = useRef(0);
	function stop() {
		epoch.current++;
		scan(false);
	}
	useEffect(() => {
		if (!scanning) return;
		let active = true;
		const id = ++epoch.current;
		const start = Date.now();
		async function search() {
			try {
				while (active && id === epoch.current && Date.now() - start < 18000) {
					const { nearby } = await call<{ nearby: Nearby[] }>("bt_scan", { relay: relay.id, seconds: 2 });
					if (!active || id !== epoch.current) return;
					setKnown(nearby.filter((d) => d.paired || d.connected));
					setFound(nearby.filter((d) => !d.paired && !d.connected).sort((a, b) => (b.rssi ?? -128) - (a.rssi ?? -128)));
					setScanned(true);
				}
			} catch (e) {
				if (active && id === epoch.current) setProblem((e as Error).message);
			} finally {
				if (active && id === epoch.current) scan(false);
			}
		}
		const timer = setTimeout(search, 0);
		return () => {
			active = false;
			clearTimeout(timer);
		};
	}, [scanning, relay.id]);
	async function run(op: string, body: object, task: string, done?: string) {
		stop();
		setBusy(task);
		setProblem("");
		try {
			const { nearby } = await call<{ nearby?: Nearby[] }>(op, { relay: relay.id, ...body });
			if (nearby) {
				const saved = nearby.filter((d) => d.paired || d.connected);
				setKnown(saved);
				const remaining = found.filter((d) => !saved.some((s) => s.address === d.address));
				setFound(remaining);
				if (!remaining.length) setScanned(false);
			}
			if (done) {
				toast.success(done);
				await refresh();
			}
		} catch (e) {
			setProblem((e as Error).message);
		} finally {
			setBusy("");
		}
	}
	// Re-read BlueZ when a controller reconnects or powers off while this dialog is open.
	const connected = relay.devices
		.filter((d) => d.busid.startsWith("bt-"))
		.map((d) => d.busid)
		.sort()
		.join(",");
	const listed = useRef(connected);
	const list = () => run("bt_scan", { seconds: 0 }, "list");
	useEffect(() => {
		const timer = setTimeout(list, 0);
		return () => clearTimeout(timer);
	}, [relay.id]);
	useEffect(() => {
		if (scanning || !known || busy || relay.bluetooth !== true || listed.current === connected) return;
		const timer = setTimeout(() => {
			listed.current = connected;
			void list();
		}, 350);
		return () => clearTimeout(timer);
	}, [scanning, connected, known, busy, relay.bluetooth]);
	function row(d: Nearby) {
		const name = d.name || d.address;
		const linked = relay.devices.find((l) => l.busid === "bt-" + d.address.replaceAll(":", "").toLowerCase());
		const here = linked?.state === "here",
			inUse = linked?.state === "elsewhere";
		const deviceAction = (op: string, message: string) => run(op, { address: d.address }, d.address, name + message);
		return (
			<div key={d.address} className="row radio-device">
				<Equipment kind={linked?.kind ?? icons[d.icon] ?? "bluetooth"} />
				<div className="grow">
					<strong title={d.address}>{name}</strong>
					<small>
						{d.connected && <i />}
						{here
							? "On this PC"
							: inUse
								? "In use by " + linked.lent_to
								: d.connected
									? linked?.blocked === WITHHELD && access.policy
										? "On relay only"
										: linked?.blocked || "Connected to " + relay.name
									: d.paired
										? "Disconnected"
										: d.address}
						{d.reconnect && " · Auto-reconnect"}
						{linked?.battery && " · " + linked.battery.percent + "%"}
					</small>
				</div>
				{d.rssi != null && (
					<span className="signal" title="Bluetooth signal">
						<span>
							{[1, 2, 3, 4].map((i) => (
								<b key={i} style={{ height: 3 + i * 3 }} data-lit={d.rssi! > [-128, -85, -70, -55][i - 1]} />
							))}
						</span>
						{d.rssi} dBm
					</span>
				)}
				<div className="actions">
					{busy === d.address ? (
						<Spinner />
					) : !d.connected ? (
						<Button
							size="sm"
							disabled={!!busy}
							variant={d.paired ? "secondary" : "connect"}
							onClick={() => deviceAction("bt_pair", d.paired ? " reconnected" : " paired")}
						>
							{d.paired ? "Reconnect" : "Pair"}
						</Button>
					) : linked?.blocked === WITHHELD && access.policy && !here ? (
						<ShareButton access={access} device={linked} disabled={!!busy} />
					) : (
						linked &&
						(!linked.blocked || here) &&
						!inUse && (
							<Button
								size="sm"
								disabled={!!busy}
								variant={here ? "secondary" : "connect"}
								onClick={() =>
									run(
										here ? "detach" : "attach",
										{ busid: linked.busid, take: false },
										d.address,
										here ? "Returned " + name : "Connected " + name,
									)
								}
							>
								{here ? "Return" : "Use on PC"}
							</Button>
						)
					)}
					{(d.paired || d.connected) && ((!here && !inUse) || d.reconnect != null) && (
						<Menu.Root>
							<Menu.Trigger asChild>
								<Button disabled={!!busy} variant="ghost" size="icon" aria-label={"Manage " + name}>
									<Ellipsis />
								</Button>
							</Menu.Trigger>
							<Menu.Portal>
								<Menu.Content className="pop-list" sideOffset={4} align="end" collisionPadding={10}>
									{d.paired && d.reconnect != null && (
										<Menu.CheckboxItem
											className="pop-item"
											checked={d.reconnect}
											onCheckedChange={(on) =>
												run(
													"bt_reconnect",
													{ address: d.address, on },
													d.address,
													on ? "Auto-reconnect enabled" : "Auto-reconnect disabled",
												)
											}
										>
											Auto-reconnect <Menu.ItemIndicator>✓</Menu.ItemIndicator>
										</Menu.CheckboxItem>
									)}
									{!here && !inUse && relay.bluetooth === true && d.connected && (
										<Menu.Item className="pop-item" onSelect={() => deviceAction("bt_disconnect", " disconnected")}>
											<Unplug />
											Disconnect
										</Menu.Item>
									)}
									<Menu.Item disabled={here || inUse} className="pop-item danger" onSelect={() => setForget(d)}>
										<Trash2 />
										Forget device
									</Menu.Item>
								</Menu.Content>
							</Menu.Portal>
						</Menu.Root>
					)}
				</div>
			</div>
		);
	}
	return (
		<Sheet
			title="Bluetooth"
			subtitle={"Manage wireless devices on " + relay.name}
			close={onClose}
			className="bt-dialog"
			busy={!!busy && !scanning && busy !== "list"}
		>
			<div className="scan" data-scanning={scanning}>
				<BluetoothSearching className={scanning ? "searching" : ""} />
				<div className="grow">
					<strong>{scanning ? "Looking for devices…" : "Add a device"}</strong>
					<small>Put it in pairing mode near {relay.name}.</small>
				</div>
				<Button
					disabled={!!busy}
					onClick={() => {
						if (scanning) stop();
						else {
							setProblem("");
							setScanned(false);
							setFound([]);
							scan(true);
						}
					}}
				>
					{scanning ? "Stop scan" : "Find devices"}
				</Button>
			</div>
			{problem && (
				<div role="alert" className="notice">
					{problem}
				</div>
			)}
			{(scanning || scanned || found.length > 0) && (
				<div>
					<h3>Nearby</h3>
					{found.length ? (
						found.map(row)
					) : scanning ? (
						<div className="radio-wait">
							<Spinner />
							Waiting for a signal…
						</div>
					) : (
						<small>No new devices found. Check pairing mode and try again.</small>
					)}
				</div>
			)}
			<div>
				<div className="spread">
					<h3>Saved devices</h3>
					<Button size="icon" variant="ghost" aria-label="Refresh Bluetooth" disabled={!!busy} onClick={list}>
						<RefreshCw className={busy === "list" ? "animate-spin" : ""} />
					</Button>
				</div>
				{!known && busy ? (
					<LoadingRows label="Loading paired devices" />
				) : known?.length ? (
					known.map(row)
				) : (
					!problem && <small>Pair your first controller, keyboard or mouse above.</small>
				)}
			</div>
			{forget && (
				<Sheet
					title={"Forget " + (forget.name || forget.address) + "?"}
					subtitle={"You will need to pair this device with " + relay.name + " again."}
					close={() => setForget(undefined)}
				>
					<div className="actions">
						<Button
							variant="destructive"
							onClick={() => {
								setForget(undefined);
								void run("bt_forget", { address: forget.address }, forget.address, "Device forgotten");
							}}
						>
							Forget device
						</Button>
						<Button variant="secondary" onClick={() => setForget(undefined)}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</Sheet>
	);
}
