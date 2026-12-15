import { expect, test } from "bun:test";
import { hasTwin, missingKey, toggleScope } from "../src/device-rules";

const pad = { id: "054c:0ce6", busid: "1-2", auto_port: false, auto_serial: false, serial: "BBB" };
const missing = { id: pad.id, port: null, serial: "AAA" };

test("enabling the remaining pad preserves its unplugged twin's serial rule", () => {
	const twins = hasTwin(pad, [pad], [missing]);
	expect(toggleScope(pad, pad.serial, twins, true)).toEqual({ serial: "BBB" });
	expect(missingKey(missing)).not.toBe(missingKey({ ...missing, serial: "BBB" }));
});

test("port rules stay separate when a serial is unavailable", () => {
	const twins = hasTwin(pad, [pad], [{ ...missing, port: "1-1", serial: null }]);
	expect(toggleScope(pad, undefined, twins, true)).toEqual({ port: "1-2" });
	expect(toggleScope({ ...pad, auto_port: true }, pad.serial, false, false)).toEqual({ port: "1-2" });
});

test("only explicit model rules affect all ports when twins are present", () => {
	const twins = hasTwin(pad, [pad, { ...pad, busid: "1-3" }], []);
	expect(toggleScope(pad, pad.serial, twins, false)).toEqual({});
	expect(toggleScope({ ...pad, auto_serial: true }, undefined, twins, false)).toEqual({ serial: "BBB" });
	expect(toggleScope(pad, pad.serial, false, true)).toEqual({});
});
