export function portLabel(id: string) {
	if (id.startsWith("bt-")) return "Bluetooth";
	const match = /^(\d+)-(\d+(?:\.\d+)*)$/.exec(id);
	if (!match) return "Port " + id;
	const [root, ...hubs] = match[2].split(".");
	return "Bus " + match[1] + " · Port " + root + hubs.map((port) => " → Hub port " + port).join("");
}
