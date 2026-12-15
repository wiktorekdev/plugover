import { useEffect, useState } from "react";
import { toast } from "sonner";
import { call, type Device, type Relay } from "./api";
import { changeModel, type Policy } from "./sharing";
import { Spinner, Button, Sheet } from "./controls";

export function useSharing(relay: Relay, refresh: () => Promise<void>) {
	const [saving, setSaving] = useState<{ id: string; next: Policy }>();
	const policy = relay.sharing;
	// Never submit a second change against a snapshot predating the first one.
	useEffect(() => {
		if (!saving) return;
		if (!relay.online || JSON.stringify(policy) === JSON.stringify(saving.next)) {
			setSaving(undefined);
			return;
		}
		const timer = setTimeout(() => {
			setSaving(undefined);
			toast.warning("Relay has not confirmed the new selection. Check its current settings.");
			void refresh();
		}, 8000);
		return () => clearTimeout(timer);
	}, [saving, relay.online, JSON.stringify(policy)]);
	const [writing, setWriting] = useState("");
	const busy = writing || saving?.id;
	async function apply(next: Policy, id: string, title: string) {
		if (busy || !policy || !relay.online) return;
		setWriting(id);
		try {
			await call("set_sharing", { relay: relay.id, previous: policy, share: next });
			setSaving({ id, next });
			toast.success(title);
		} catch (e) {
			toast.error("Could not change device access", { description: (e as Error).message });
		} finally {
			setWriting("");
			void refresh();
		}
	}
	return {
		busy,
		policy,
		all: () => apply("all", "*", "All eligible models shared"),
		toggle: (d: Device, on: boolean) => {
			if (!policy) return;
			return apply(
				changeModel(policy, relay.devices, d.id, on),
				d.id,
				on ? "Shared " + d.title : "Stopped sharing " + d.title + " for new connections",
			);
		},
	};
}

export function ShareButton({
	access,
	device: d,
	disabled = false,
}: {
	access: ReturnType<typeof useSharing>;
	device: Device;
	disabled?: boolean;
}) {
	const on = access.policy === "all" || !!access.policy?.only.includes(d.id);
	const pending = access.busy === d.id;
	const [confirm, ask] = useState(false);
	const title = on ? "Unshare" : "Share";
	const change = () => {
		ask(false);
		void access.toggle(d, !on);
	};
	return (
		<>
			<Button
				size="sm"
				variant={on ? "secondary" : "connect"}
				aria-label={title + " " + d.title}
				disabled={disabled || !!access.busy}
				title="All devices of this model · All paired hosts"
				onClick={() => (access.policy === "all" ? ask(true) : change())}
			>
				{pending && <Spinner />}
				{title}
			</Button>
			{confirm && (
				<Sheet
					title={"Unshare " + d.title + "?"}
					subtitle="The other connected models will stay shared. New models will stay on the relay until you share them."
					close={() => ask(false)}
				>
					<div className="actions">
						<Button onClick={change}>Unshare</Button>
						<Button variant="secondary" onClick={() => ask(false)}>
							Cancel
						</Button>
					</div>
				</Sheet>
			)}
		</>
	);
}
