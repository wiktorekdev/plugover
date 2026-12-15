import * as Menu from "@radix-ui/react-dropdown-menu";
import { useState } from "react";
import { Ellipsis, Server, Trash2, Pencil, Share2 } from "lucide-react";
import { toast } from "sonner";
import { Button, InputText, Select, Sheet } from "./controls";
import { call, type Relay } from "./api";
import { useAction } from "./Management";
import { useUpdates, UpdatePanel } from "./Updates";
import type { useSharing } from "./ShareButton";

export function RelayMenu({
	relay: r,
	access,
	refresh,
	onForgot,
}: {
	relay: Relay;
	access: ReturnType<typeof useSharing>;
	refresh: () => Promise<void>;
	onForgot: () => void;
}) {
	const [mode, show] = useState("");
	const [name, rename] = useState(r.name);
	const { problem, perform, pending } = useAction();
	const updates = useUpdates(r.id, r.version);
	const info = updates.data;
	const embedded =
		typeof window !== "undefined" && (window.self !== window.top || location.pathname.includes("/plugin-ui/"));
	const manage = !!r.management && !embedded;
	const close = () => show("");
	const restore = r.online && r.sharing && r.sharing !== "all";
	const up = info?.uptime ?? 0;
	return (
		<>
			<Menu.Root>
				<Menu.Trigger asChild>
					<Button size="icon" variant="ghost" aria-label={"Options for " + r.name}>
						<Ellipsis />
					</Button>
				</Menu.Trigger>
				<Menu.Portal>
					<Menu.Content align="end" className="pop-list relay-menu" sideOffset={7} collisionPadding={10}>
						<Menu.Item
							className="pop-item"
							onSelect={() => {
								show("manage");
								if (manage && r.online && info) void updates.send("info");
							}}
						>
							<Server />
							Manage relay
						</Menu.Item>
						<Menu.Item
							className="pop-item"
							onSelect={() => {
								rename(r.name);
								show("rename");
							}}
						>
							<Pencil />
							Rename
						</Menu.Item>
						<Menu.Separator />
						<Menu.Item className="pop-item danger" onSelect={() => show("forget")}>
							<Trash2 />
							Forget {r.name}
						</Menu.Item>
					</Menu.Content>
				</Menu.Portal>
			</Menu.Root>
			{mode === "manage" && (
				<Sheet title={r.name} subtitle={r.address} close={close} className="manage-relay">
					<dl className="relay-facts">
						<dt>Relay ID</dt>
						<dd>{r.id}</dd>
						<dt>Connection</dt>
						<dd>{r.online ? "Online · Encrypted" : "Offline"}</dd>
						{info && (
							<>
								<dt>System</dt>
								<dd>
									{info.hostname} · {info.platform} {info.arch}
								</dd>
								<dt>Service uptime</dt>
								<dd>
									{Math.floor(up / 3600)}h {Math.floor(up / 60) % 60}m {up % 60}s
								</dd>
								<dt>Paired hosts</dt>
								<dd>{info.hosts}</dd>
								<dt>Listening port</dt>
								<dd>{info.port}</dd>
							</>
						)}
						{info?.reconnect_seconds != null && r.online && (
							<>
								<dt>Bluetooth retry</dt>
								<dd>
									<Select
										aria-label="Bluetooth retry interval"
										value={String(info.reconnect_seconds)}
										disabled={updates.running || !!updates.pending}
										onValueChange={(v) => updates.send("reconnect_interval", undefined, +v)}
									>
										{[15, 30, 60, 120].map((t) => (
											<option key={t} value={String(t)}>
												Every {t} s
											</option>
										))}
									</Select>
								</dd>
							</>
						)}
						<dt>Device access</dt>
						<dd>
							{r.sharing === "all"
								? "All eligible models"
								: r.sharing
									? r.sharing.only.length + " shared models"
									: "Unavailable"}
						</dd>
					</dl>
					{restore && (
						<Button size="sm" variant="secondary" disabled={!!access.busy} onClick={() => show("all")}>
							<Share2 />
							Share all eligible devices
						</Button>
					)}
					{manage || updates.running ? (
						<div className="panel">
							<UpdatePanel remote updates={updates} current={r.version ?? undefined} name={r.name} />
						</div>
					) : (
						<small>
							{r.version && "Plugover " + r.version + " · "}
							{embedded
								? "Open the standalone page for updates."
								: r.online
									? "Update on the relay to enable remote updates."
									: "Reconnect to manage updates."}
						</small>
					)}
				</Sheet>
			)}
			{mode === "all" && (
				<Sheet
					title="Share all eligible devices?"
					subtitle="All paired hosts will have access to current and future models."
					close={close}
				>
					<div className="actions">
						<Button
							onClick={() => {
								void access.all();
								close();
							}}
						>
							Share all
						</Button>
						<Button variant="secondary" onClick={close}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
			{mode === "rename" && (
				<Sheet title="Rename relay" subtitle="Display name on this host" close={close} busy={pending}>
					<form
						className="rename-form"
						onSubmit={(e) => {
							e.preventDefault();
							void perform(async () => {
								await call("rename_relay", { relay: r.id, name: name.trim() });
								await refresh();
								close();
								toast.success("Renamed to " + name.trim());
							});
						}}
					>
						<InputText
							aria-label="Relay name"
							value={name}
							onChange={(e) => rename(e.target.value)}
							maxLength={64}
							autoFocus
						/>
						<Button type="submit" disabled={pending || !name.trim() || name.trim() === r.name}>
							Rename
						</Button>
					</form>
					{problem}
				</Sheet>
			)}
			{mode === "forget" && (
				<Sheet
					title={"Forget " + r.name + "?"}
					subtitle="Connected devices will return to the relay. Their names and connection rules on this host will be removed."
					close={close}
					busy={pending}
				>
					{problem}
					<div className="actions">
						<Button
							variant="destructive"
							disabled={pending}
							onClick={() =>
								perform(async () => {
									await call("forget", { relay: r.id });
									close();
									onForgot();
									await refresh();
									toast.success("Removed " + r.name);
								})
							}
						>
							Forget
						</Button>
						<Button variant="secondary" disabled={pending} onClick={close}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</>
	);
}
