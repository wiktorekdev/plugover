import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { Relay, Status } from "../src/api";
import { RelayView } from "../src/Devices";

function renderRelay(options: Partial<Relay>, bluetooth = true) {
	const relay: Relay = {
		id: "r",
		name: "Rig",
		address: "localhost",
		online: true,
		latency: null,
		version: null,
		error: null,
		devices: [],
		missing: [],
		...options,
	};
	const status: Status = {
		host: "PC",
		version: "",
		session: false,
		sessions: [],
		watching: false,
		bluetooth,
		screens: false,
		relays: [relay],
		ports: [],
	};
	return renderToStaticMarkup(
		<RelayView
			relay={relay}
			status={status}
			samples={[]}
			refresh={async () => {}}

			onForgot={() => {}}
		/>,
	);
}

test("devices the relay keeps are listed with the reason, and one in use here can still be returned", () => {
	const pad = { id: "054c:0ce6", kind: "gamepad", title: "Pad", busid: "1-3", blocked: "not shared by the relay" };
	const kept = renderRelay({ devices: [{ ...pad, state: "free" }] as Relay["devices"] });
	expect(kept).toContain("On relay only");
	expect(kept).toContain("not shared by the relay");
	expect(kept).not.toContain('aria-label="Connect Pad"');
	const here = renderRelay({ devices: [{ ...pad, state: "here" }] as Relay["devices"] });
	expect(here).toContain('aria-label="Return Pad"');
	expect(here).not.toContain("On relay only");
});

test("older Linux relays keep Bluetooth controls and unsupported systems omit them", () => {
	expect(renderRelay({})).toContain(">Bluetooth<");
	expect(renderRelay({ bluetooth: false })).not.toContain(">Bluetooth<");
	expect(renderRelay({ bluetooth: true }, false)).not.toContain(">Bluetooth<");
	expect(renderRelay({ online: false })).not.toContain(">Bluetooth<");
});
