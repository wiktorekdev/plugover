import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { Button, cn } from "./controls";
import { call, type Axis, type InputNode, type PadFamily } from "./api";

/** Live readings of a device plugged in here, to see that it works before a game does. */
export function InputTest({
	relay,
	busid,
	title,
	family,
}: {
	relay: string;
	busid: string;
	title: string;
	family?: PadFamily;
}) {
	const [on, setOn] = useState(false);
	const [nodes, setNodes] = useState<InputNode[]>();
	const [error, setError] = useState<string>();
	useEffect(() => {
		if (!on) return;
		let stop = false;
		void (async () => {
			while (!stop) {
				try {
					const r = await call<{ nodes: InputNode[] }>("inputs", { relay, busid });
					if (!stop) {
						setNodes(r.nodes);
						setError(undefined);
					}
				} catch (e) {
					if (!stop) setError((e as Error).message);
				}
				await new Promise((done) => setTimeout(done, 80));
			}
		})();
		return () => {
			stop = true;
		};
	}, [on, relay, busid]);
	if (!on) {
		return (
			<div className="px-4 pb-4 sm:pl-19">
				<Button size="sm" variant="secondary" aria-label={`Test the controls of ${title}`} onClick={() => setOn(true)}>
					Test controls
				</Button>
			</div>
		);
	}
	return (
		<section aria-label={`Controls of ${title}`} className="flex flex-col gap-4 px-4 pb-4 sm:pl-19">
			<div className="flex flex-wrap items-center gap-3">
				<p className="text-sm text-muted-foreground">
					Move the sticks and press the buttons: this is what this computer reads.
				</p>
				<Button size="sm" variant="ghost" onClick={() => setOn(false)}>
					Stop
				</Button>
			</div>
			{error && <p className="text-sm text-destructive">{error}</p>}
			{nodes?.length === 0 && <p className="text-sm text-muted-foreground">It has no sticks, pedals or buttons to show.</p>}
			{nodes?.map((n, i) => (
				<InputNodeView key={`${i}-${n.name}`} node={n} family={family} />
			))}
		</section>
	);
}

const AXIS_NAME: Record<number, string> = {
	0: "X",
	1: "Y",
	2: "Z",
	3: "RX",
	4: "RY",
	5: "RZ",
	6: "Throttle",
	7: "Rudder",
	8: "Wheel",
	9: "Gas",
	10: "Brake",
};
const [SOUTH, EAST, NORTH, WEST] = [0x130, 0x131, 0x133, 0x134];
/** A pad's buttons by where they sit (Linux names them so), with what is printed on them for the
 * pads SDL knows; the face buttons are up, right, down, left. */
const PAD_BUTTON: Record<PadFamily | "other", { face?: [string, string, string, string]; rest: Record<number, string> }> = {
	other: {
		rest: {
			0x136: "LB",
			0x137: "RB",
			0x138: "LT",
			0x139: "RT",
			0x13a: "Select",
			0x13b: "Start",
			0x13c: "Home",
			0x13d: "L3",
			0x13e: "R3",
		},
	},
	xbox: {
		face: ["Y", "B", "A", "X"],
		rest: {
			0x136: "LB",
			0x137: "RB",
			0x138: "LT",
			0x139: "RT",
			0x13a: "View",
			0x13b: "Menu",
			0x13c: "Xbox",
			0x13d: "LS",
			0x13e: "RS",
		},
	},
	playstation: {
		face: ["△", "○", "✕", "□"],
		rest: {
			0x136: "L1",
			0x137: "R1",
			0x138: "L2",
			0x139: "R2",
			0x13a: "Share",
			0x13b: "Options",
			0x13c: "PS",
			0x13d: "L3",
			0x13e: "R3",
		},
	},
	nintendo: {
		face: ["X", "A", "B", "Y"],
		rest: {
			0x136: "L",
			0x137: "R",
			0x138: "ZL",
			0x139: "ZR",
			0x13a: "−",
			0x13b: "+",
			0x13c: "Home",
			0x13d: "LS",
			0x13e: "RS",
		},
	},
};
const [DPAD_UP, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT] = [0x220, 0x221, 0x222, 0x223];

/** Where an axis is between its ends, 0 to 1. */
const share = (a: Axis) => (a.max === a.min ? 0.5 : (a.value - a.min) / (a.max - a.min));

/** A pad (it has the bottom face button and a stick) is drawn as one; anything else, a wheel or
 * pedals or a flight stick, as bars and numbered buttons, the way games number them. */
function InputNodeView({ node: n, family }: { node: InputNode; family?: PadFamily }) {
	const labels = PAD_BUTTON[family ?? "other"];
	const axis = (code: number) => n.axes.find((a) => a.code === code);
	const down = (code: number) => n.pressed.includes(code);
	const pad = n.buttons.includes(SOUTH) && axis(0) !== undefined && axis(1) !== undefined;
	const drawn = new Set<number>(pad ? [0, 1, 3, 4, 2, 5, 16, 17] : []);
	const padButtons = new Set<number>(
		pad ? [SOUTH, EAST, NORTH, WEST, DPAD_UP, DPAD_DOWN, DPAD_LEFT, DPAD_RIGHT, 0x13d, 0x13e] : [],
	);
	const bars = n.axes.filter((a) => !drawn.has(a.code) && (a.code < 16 || a.code > 23));
	const hat = (code: number) => Math.sign(axis(code)?.value ?? 0);
	const dpad = {
		up: down(DPAD_UP) || hat(17) < 0,
		down: down(DPAD_DOWN) || hat(17) > 0,
		left: down(DPAD_LEFT) || hat(16) < 0,
		right: down(DPAD_RIGHT) || hat(16) > 0,
	};
	const rest = n.buttons.filter((b) => !padButtons.has(b));
	return (
		<div className="flex flex-col gap-3 rounded-lg border border-border p-3">
			{n.name && <p className="text-sm font-medium">{n.name}</p>}
			{pad && (
				<div className="flex flex-wrap items-center gap-6">
					<Stick x={axis(0)} y={axis(1)} pressed={down(0x13d)} label="Left stick" />
					<Cross label="D-pad" lit={dpad} />
					<Cross
						label="Face buttons"
						lit={{ up: down(NORTH), right: down(EAST), down: down(SOUTH), left: down(WEST) }}
						names={labels.face}
						round
					/>
					{axis(3) && axis(4) && <Stick x={axis(3)} y={axis(4)} pressed={down(0x13e)} label="Right stick" />}
					{[2, 5].map((c) => {
						const a = axis(c);
						return a && <Bar key={c} label={c === 2 ? "Left trigger" : "Right trigger"} value={share(a)} vertical />;
					})}
				</div>
			)}
			{bars.length > 0 && (
				<div className="flex flex-col gap-1.5">
					{bars.map((a) => (
						<Bar key={a.code} label={AXIS_NAME[a.code] ?? `Axis ${a.code}`} value={share(a)} />
					))}
				</div>
			)}
			{rest.length > 0 && (
				<div className="flex flex-wrap gap-1.5">
					{rest.map((b) => (
						<span
							key={b}
							className={cn(
								"min-w-9 rounded-md border px-2 py-0.5 text-center text-xs tabular-nums",
								down(b) ? "border-primary bg-primary text-primary-foreground" : "border-border text-muted-foreground",
							)}
						>
							{(pad && labels.rest[b]) || n.buttons.indexOf(b) + 1}
							<span className="sr-only">{down(b) ? " pressed" : ""}</span>
						</span>
					))}
				</div>
			)}
		</div>
	);
}

function Stick({ x, y, pressed, label }: { x?: Axis; y?: Axis; pressed: boolean; label: string }) {
	const [cx, cy] = [x ? share(x) : 0.5, y ? share(y) : 0.5];
	return (
		<svg
			viewBox="0 0 64 64"
			className="size-16"
			role="img"
			aria-label={`${label}: ${Math.round(cx * 200 - 100)}, ${Math.round(cy * 200 - 100)}`}
		>
			<circle
				cx="32"
				cy="32"
				r="30"
				className={cn("stroke-border", pressed ? "fill-primary/20" : "fill-muted")}
				strokeWidth="2"
			/>
			<circle cx={8 + cx * 48} cy={8 + cy * 48} r="7" className="fill-primary" />
		</svg>
	);
}

function Cross({
	label,
	lit,
	round,
	names,
}: {
	label: string;
	lit: Record<"up" | "down" | "left" | "right", boolean>;
	round?: boolean;
	names?: [string, string, string, string];
}) {
	const spots = { up: [24, 4], right: [44, 24], down: [24, 44], left: [4, 24] } as const;
	const order = ["up", "right", "down", "left"] as const;
	return (
		<svg
			viewBox="0 0 64 64"
			className="size-16"
			role="img"
			aria-label={`${label}: ${
				Object.keys(lit)
					.filter((k) => lit[k as keyof typeof lit])
					.join(", ") || "none"
			}`}
		>
			{(Object.keys(spots) as (keyof typeof spots)[]).map((k) => (
				<rect
					key={k}
					x={spots[k][0]}
					y={spots[k][1]}
					width="16"
					height="16"
					rx={round ? 8 : 3}
					className={lit[k] ? "fill-primary" : "fill-muted stroke-border"}
				/>
			))}
			{names &&
				order.map((k, i) => (
					<text
						key={k}
						x={spots[k][0] + 8}
						y={spots[k][1] + 8}
						textAnchor="middle"
						dominantBaseline="central"
						fontSize="9"
						className={lit[k] ? "fill-primary-foreground" : "fill-muted-foreground"}
						aria-hidden
					>
						{names[i]}
					</text>
				))}
		</svg>
	);
}

function Bar({ label, value, vertical }: { label: string; value: number; vertical?: boolean }) {
	const pct = `${Math.round(Math.min(1, Math.max(0, value)) * 100)}%`;
	if (vertical) {
		return (
			<div
				className="flex flex-col items-center gap-1"
				role="meter"
				aria-label={label}
				aria-valuenow={Math.round(value * 100)}
				aria-valuemin={0}
				aria-valuemax={100}
			>
				<div className="relative h-16 w-3 overflow-hidden rounded-full bg-muted">
					<div className="absolute inset-x-0 bottom-0 bg-primary" style={{ height: pct }} />
				</div>
				<span className="text-xs text-muted-foreground">{label}</span>
			</div>
		);
	}
	return (
		<div
			className="grid grid-cols-[5rem_1fr] items-center gap-3"
			role="meter"
			aria-label={label}
			aria-valuenow={Math.round(value * 100)}
			aria-valuemin={0}
			aria-valuemax={100}
		>
			<span className="truncate text-xs text-muted-foreground">{label}</span>
			<div className="relative h-2 overflow-hidden rounded-full bg-muted">
				<div className="absolute inset-y-0 left-0 bg-primary" style={{ width: pct }} />
			</div>
		</div>
	);
}
