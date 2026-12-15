import type { Device, Missing } from "./api";

type Connected = Pick<Device, "id" | "busid">;
type Saved = Pick<Missing, "id" | "port" | "serial">;

export function hasTwin(d: Connected, devices: Connected[], missing: Saved[]) {
	return (
		devices.some((other) => other.busid !== d.busid && other.id === d.id) ||
		missing.some((m) => m.id === d.id && (m.port != null || m.serial != null))
	);
}

export function missingKey(m: Saved) {
	return JSON.stringify([m.id, m.port, m.serial]);
}

type RuleTarget = Pick<Device, "busid" | "auto_port" | "auto_serial" | "serial">;

export function oneDevice(d: RuleTarget, uniqueSerial?: string) {
	// Keep an existing serial rule addressable even if a duplicate appeared later.
	const serial = d.auto_serial ? d.serial : uniqueSerial;
	return d.auto_port || !serial ? { port: d.busid } : { serial };
}

export function toggleScope(d: RuleTarget, uniqueSerial: string | undefined, twins: boolean, on: boolean) {
	return d.auto_port || d.auto_serial || (on && twins) ? oneDevice(d, uniqueSerial) : {};
}
