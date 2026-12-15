import { changeModel, WITHHELD } from "../src/sharing";
import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { Relay, Status } from "../src/api";
import { RelayView } from "../src/Devices";
import { SharingEditor } from "../src/LocalRelay";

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

test("only eligible models on online, supporting relays have a Share button", () => {
	const devices = [
		{ id: "054c:0ce6", kind: "gamepad", title: "Pad", busid: "1-3", blocked: WITHHELD },
		{ id: "2109:2817", title: "Hub", kind: "other", busid: "1-4", blocked: "USB hub" },
	] as Relay["devices"];
	const sharing = { only: [] };
	const html = renderRelay({ devices, sharing });
	expect(html).toContain('aria-label="Share Pad"');
	expect(html).not.toContain('aria-label="Share Hub"');
	expect(html).not.toContain(">Sharing<");
	expect(renderRelay({ devices })).not.toContain("Share Pad");
	expect(renderRelay({ devices, sharing, online: false })).not.toContain("Share Pad");
});

test("sharing a model keeps unplugged choices and unsharing never adds hubs or duplicate models", () => {
	const devices = [
		{ id: "054c:0ce6", blocked: WITHHELD },
		{ id: "046d:c24f", blocked: null },
		{ id: "046d:c24f", blocked: null },
		{ id: "2109:2817", blocked: "USB hub" },
	];
	expect(changeModel("all", devices, "054c:0ce6", false)).toEqual({ only: ["046d:c24f"] });
	expect(changeModel({ only: ["1111:2222"] }, devices, "054c:0ce6", true)).toEqual({
		only: ["1111:2222", "054c:0ce6"],
	});
	expect(changeModel({ only: ["1111:2222", "046d:c24f"] }, devices, "046d:c24f", false)).toEqual({
		only: ["1111:2222"],
	});
	expect(() => changeModel({ only: [] }, devices, "2109:2817", true)).toThrow();
});

test("older Linux relays keep Bluetooth controls and unsupported systems omit them", () => {
	expect(renderRelay({})).toContain(">Bluetooth<");
	expect(renderRelay({ bluetooth: false })).not.toContain(">Bluetooth<");
	expect(renderRelay({ bluetooth: true }, false)).not.toContain(">Bluetooth<");
	expect(renderRelay({ online: false })).not.toContain(">Bluetooth<");
});

test("sharing groups duplicate models, retains unplugged choices and excludes hubs", () => {
	const html = renderToStaticMarkup(
		<SharingEditor
			share={["054c:0ce6"]}
			save={async () => {}}
			devices={[
				{ id: "046d:c24f", title: "Wheel", busid: "1-1" },
				{ id: "046d:c24f", title: "Wheel", busid: "1-2" },
				{ id: "2109:2817", title: "Hub", busid: "1-3", blocked: "USB hub" },
			]}
		/>,
	);
	expect(html.match(/Share 046d:c24f/g)).toHaveLength(1);
	expect(html).toContain("Unshare 054c:0ce6");
	expect(html).not.toContain("Share 2109:2817");
});
