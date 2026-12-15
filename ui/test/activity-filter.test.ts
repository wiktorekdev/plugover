import { expect, test } from "bun:test";
import { matchActivity, type LogRow } from "../src/activity-filter";

const event: LogRow = {
	kind: "device",
	at: 5000,
	slot: ["sim-1", "1-10"],
	relay: "Sim Rig",
	port: "1-10",
	device: "Logitech G29",
	message: "Connected device",
};
test("combines free text with typed activity filters", () => {
	expect(matchActivity('CONNECTED type:device relay:"sim rig" port:1-10 since:1h device:G29', 5500)(event)).toBe(true);
	expect(matchActivity('relay:sim-1 "connected device"', 5500)(event)).toBe(true);
	for (const q of ["type:error", "port:1-1", "device:keyboard", "relay:kitchen", "disconnected", "since:1h"]) {
		expect(matchActivity(q, 8601)(event)).toBe(false);
	}
});
test("time boundaries are inclusive and relay filters work without a device", () => {
	const offline = { ...event, kind: "error", slot: null, device: "", port: "", message: "Relay offline" };
	expect(matchActivity('type:error relay:"Sim Rig" since:15m', 5900)(offline)).toBe(true);
	expect(matchActivity("since:15m", 5901)(offline)).toBe(false);
	expect(matchActivity("port:1-10", 5901)(offline)).toBe(false);
});

import { tokens, setFilter } from "../src/activity-filter";
import { portLabel } from "../src/port";

test("source, model and free text match the details captured with the event", () => {
	const connection = { ...event, model: "046d:c24f", sources: ["punktfunk"], address: "192.168.1.42:7275" };
	expect(matchActivity("source:punktfunk model:046d:c24f 192.168.1.42", 5100)(connection)).toBe(true);
	expect(matchActivity("source:sunshine", 5100)(connection)).toBe(false);
	expect(matchActivity("source:punktfunk", 5100)(event)).toBe(false);
});
test("editing one filter preserves other filters and quoted names", () => {
	const q = setFilter('type:error relay:"Sim Rig" "port:1-1"', "relay", 'Bob "USB" rig');
	expect(tokens(q).map((t) => t.value)).toEqual(["error", "port:1-1", 'Bob "USB" rig']);
	expect(setFilter(q, "relay", "")).toBe('type:error "port:1-1"');
	expect(tokens('type:err type:error since:1h since:9d relay: device:"Unfinished').map((t) => t.valid)).toEqual([
		false,
		true,
		true,
		false,
		false,
		false,
	]);
});
test("device locations distinguish root ports, hubs and Bluetooth", () => {
	expect(portLabel("1-4")).toBe("Bus 1 · Port 4");
	expect(portLabel("2-1.3.2")).toBe("Bus 2 · Port 1 → Hub port 3 → Hub port 2");
	expect(portLabel("bt-112233445566")).toBe("Bluetooth");
	expect(portLabel("external")).toBe("Port external");
});
