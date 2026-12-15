import type { Device, Relay } from "./api";
export const WITHHELD = "not shared by the relay";
export type Policy = NonNullable<Relay["sharing"]>;
type Model = Pick<Device, "id" | "blocked">;

export function eligible(d: Model) {
	return !d.blocked || d.blocked === WITHHELD;
}
export function changeModel(policy: Policy, devices: Model[], id: string, on: boolean): Policy {
	if (!devices.some((d) => d.id === id && eligible(d))) throw new Error("This device must stay on the relay.");
	if (policy === "all" && on) return policy;
	// A selected list can contain disconnected models. Preserve all of them.
	const ids = new Set(policy === "all" ? devices.filter(eligible).map((d) => d.id) : policy.only);
	if (on) ids.add(id);
	else ids.delete(id);
	return { only: [...ids] };
}
