import { useEffect, useRef, useState } from "react";
import { Check, RotateCcw } from "lucide-react";
import { toast } from "sonner";
import { call, KIND_LABEL, type Device, type Kind } from "./api";
import { Button, InputText, Select, Spinner } from "./controls";

type Props = { relay: string; device: Device; refresh: () => Promise<void> };
type Label = { name: string; kind: Kind | "automatic" };
type Edit = { label: Label; state: "waiting" | "saving" | "saved" | "error" };

// Switching scope or closing a row can start another editor before a write finishes.
const pending = new Map<string, Promise<void>>();
function queue(key: string, send: () => Promise<void>) {
	const task = (pending.get(key) ?? Promise.resolve()).catch(() => {}).then(send);
	pending.set(key, task);
	const clear = () => {
		if (pending.get(key) === task) pending.delete(key);
	};
	task.then(clear, clear);
	return task;
}

export function DeviceLabels(props: Props) {
	const { device: d } = props;
	const [scope, setScope] = useState("device");
	const model = scope === "model" || !d.naming;
	return (
		<div className="label-editor">
			{d.naming && (
				<Select value={scope} onValueChange={setScope} aria-label="Name scope">
					<option value="device">This device</option>
					<option value="model">All of this model</option>
				</Select>
			)}
			<NameInput key={JSON.stringify([model, d.naming?.serial])} {...props} model={model} />
		</div>
	);
}

function NameInput({ relay, device: d, refresh, model }: Props & { model: boolean }) {
	const naming = d.naming;
	const custom = !naming && d.source === "user";
	const remote: Label = {
		name: (model ? (custom ? d.title : naming?.model_name) : naming?.instance_name) ?? "",
		kind: (model ? (custom ? d.kind : naming?.model_kind) : null) ?? "automatic",
	};
	const [edit, setEdit] = useState<Edit>();
	const value = edit?.label ?? remote;
	const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
	const flush = useRef<(() => void) | undefined>(undefined);
	const revision = useRef(0);
	useEffect(
		() => () => {
			clearTimeout(timer.current);
			flush.current?.();
		},
		[],
	);
	useEffect(() => {
		if (edit?.state === "saved" && edit.label.name.trim() === remote.name && edit.label.kind === remote.kind) {
			const t = setTimeout(() => setEdit(undefined), 1400);
			return () => clearTimeout(t);
		}
	}, [edit, remote.name, remote.kind]);
	function update(label: Label, delay = 500) {
		const id = ++revision.current;
		clearTimeout(timer.current);
		setEdit({ label, state: "waiting" });
		const send = () => {
			if (!flush.current) return;
			flush.current = undefined;
			setEdit({ label, state: "saving" });
			const name = label.name.trim() || undefined;
			const key = model ? d.id : JSON.stringify([relay, d.id, d.busid, naming?.serial]);
			void queue(key, async () => {
				if (model)
					await call("label", { device: d.id, name, kind: label.kind === "automatic" ? undefined : label.kind });
				else await call("device_name", { relay, device: d.id, busid: d.busid, serial: naming?.serial, name });
				await refresh();
			}).then(
				() => {
					if (revision.current === id) setEdit({ label, state: "saved" });
				},
				(e) => {
					if (revision.current !== id) return;
					setEdit({ label, state: "error" });
					toast.error("Could not save device settings", { description: (e as Error).message });
				},
			);
		};
		flush.current = send;
		if (delay) timer.current = setTimeout(send, delay);
		else send();
	}
	return (
		<>
			<InputText
				value={value.name}
				placeholder={naming?.model_title ?? d.title}
				maxLength={60}
				aria-label={model ? "Name for all devices with USB ID " + d.id : "Name for this " + d.title}
				onChange={(e) => update({ ...value, name: e.target.value })}
				onKeyDown={(e) => {
					if (e.key === "Enter" && !e.nativeEvent.isComposing) flush.current?.();
				}}
				onBlur={() => flush.current?.()}
			/>
			{model && (
				<Select
					aria-label={"Kind for all devices with USB ID " + d.id}
					value={value.kind}
					onValueChange={(kind) => update({ ...value, kind: kind as Label["kind"] }, 0)}
				>
					<option value="automatic">Detected kind</option>
					{(Object.keys(KIND_LABEL) as Kind[]).map((k) => (
						<option key={k} value={k}>
							{KIND_LABEL[k]}
						</option>
					))}
				</Select>
			)}
			{(value.name || value.kind !== "automatic") && (
				<Button
					size="icon"
					variant="ghost"
					title="Reset to detected values"
					aria-label="Reset to detected values"
					onClick={() => update({ name: "", kind: "automatic" }, 0)}
				>
					<RotateCcw />
				</Button>
			)}
			<span role="status" className="save-state">
				{edit?.state === "saving" ? (
					<Spinner />
				) : edit?.state === "saved" ? (
					<>
						<Check />
						Saved
					</>
				) : edit?.state === "error" ? (
					<Button size="sm" variant="secondary" onClick={() => update(value, 0)}>
						Retry
					</Button>
				) : null}
			</span>
		</>
	);
}
