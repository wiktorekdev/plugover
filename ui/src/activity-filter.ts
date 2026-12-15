import type { Kind, Latency, Mode } from "./api";
export type LogItem = {
	at: number;
	kind: string;
	message: string;
	slot: [string, string] | null;
	device?: string;
	relay?: string;
	address?: string;
	version?: string;
	total?: number;
	available?: number;
	model?: string;
	category?: Kind;
	sources?: string[];
	latency?: Latency;
	scope?: string;
	mode?: Mode;
};
export type LogRow = LogItem & { relay: string; port: string; device: string };
export const groups = { device: "Devices", relay: "Relays", stream: "Streams", error: "Errors" };
export const periods = { "15m": 900, "1h": 3600, "24h": 86400, "7d": 604800 };
export const fields = {
	type: "Event type",
	relay: "Relay name",
	device: "Device name",
	port: "Port ID",
	source: "Streaming app",
	model: "USB ID",
	since: "Time range",
};
export type Field = keyof typeof fields;
export function tokens(query: string) {
	return Array.from(query.matchAll(/(?:[^\s"]+|"(?:\\.|[^"\\])*"?)+/g), (match) => {
		const text = match[0],
			split = text.indexOf(":");
		const key = text.slice(0, split).toLowerCase();
		const field = split > 0 && Object.hasOwn(fields, key) ? (key as Field) : undefined;
		const raw = field ? text.slice(split + 1) : text;
		const value = raw.replace(/^"|"$/g, "").replace(/\\(["\\])/g, "$1");
		const valid =
			!!field &&
			!!value &&
			(!raw.startsWith('"') || raw.endsWith('"')) &&
			(field !== "type" || Object.hasOwn(groups, value.toLowerCase())) &&
			(field !== "since" || Object.hasOwn(periods, value.toLowerCase()));
		return { text, field, value, valid, start: match.index, end: match.index + text.length };
	});
}
export function quote(value: string) {
	return /[\s"]/.test(value) ? JSON.stringify(value) : value;
}
export function setFilter(query: string, key: Field, value: string) {
	const rest = tokens(query)
		.filter((t) => t.field !== key)
		.map((t) => t.text);
	if (value) rest.push(key + ":" + quote(value));
	return rest.join(" ");
}
export function matchActivity(query: string, now: number) {
	const terms = tokens(query.toLowerCase());
	return (row: LogRow) =>
		terms.every(({ field, value }) => {
			const has = (s?: string) => !!s?.toLowerCase().includes(value);
			switch (field) {
				case "type":
					return row.kind === value;
				case "relay":
					return has(row.relay) || has(row.slot?.[0]);
				case "device":
					return has(row.device);
				case "source":
					return row.sources?.some(has);
				case "model":
					return has(row.model);
				case "port":
					return row.port.toLowerCase() === value;
				case "since":
					return now - row.at <= periods[value as keyof typeof periods];
				default:
					return has(
						[
							row.message,
							row.kind,
							row.address,
							row.version,
							row.relay,
							row.device,
							row.slot?.[0],
							row.port && "Port " + row.port,
							row.model,
							row.category,
							row.sources?.join(" "),
							row.scope,
							row.mode,
						].join(" "),
					);
			}
		});
}
