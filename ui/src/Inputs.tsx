import { InputLab } from "./InputLab";
import { useId, useEffect, useState } from "react";
import { Activity, RotateCcw } from "lucide-react";
import { Button, LoadingRows, Sheet } from "./controls";
import { call, type Axis, type InputNode, type Kind, type PadFamily } from "./api";

type Props = { relay: string; busid: string; title: string; kind: Kind; family?: PadFamily };
export function InputTest(props: Props) {
	const [on, setOn] = useState(false);
	return (
		<>
			<Button
				size="sm"
				variant="ghost"
				className="test-button"
				aria-label={"Test the controls of " + props.title}
				onClick={() => setOn(true)}
			>
				<Activity />
				Test
			</Button>
			{on && (
				<Sheet title={props.title} subtitle="Input test" close={() => setOn(false)} className="tester">
					<Readings {...props} />
				</Sheet>
			)}
		</>
	);
}

function Readings({ relay, busid, kind, family }: Props) {
	const [nodes, setNodes] = useState<InputNode[]>();
	const [error, setError] = useState("");
	const [attempt, retry] = useState(0);
	useEffect(() => {
		let stop = false,
			timer: ReturnType<typeof setTimeout>;
		async function read() {
			try {
				const result = await call<{ nodes: InputNode[] }>("inputs", { relay, busid });
				if (stop) return;
				setNodes(result.nodes);
				timer = setTimeout(read, result.nodes.length ? 40 : 750);
			} catch (e) {
				if (!stop) setError((e as Error).message);
			}
		}
		timer = setTimeout(read, 0);
		return () => {
			stop = true;
			clearTimeout(timer);
		};
	}, [relay, busid, attempt]);
	if (error)
		return (
			<div role="alert" className="notice">
				{error}
				<Button
					size="sm"
					variant="secondary"
					onClick={() => {
						setNodes(undefined);
						setError("");
						retry((i) => i + 1);
					}}
				>
					Retry
				</Button>
			</div>
		);
	if (!nodes) return <LoadingRows label="Reading controls" />;
	if (!nodes.length) return <p className="empty-note">No game controls detected. Check the connection on this PC.</p>;
	return nodes.map((node, i) => (
		<div className="input-node" key={i}>
			{nodes.length > 1 && <strong>{node.name}</strong>}
			<Controls node={node} kind={kind} family={family} relay={relay} busid={busid} index={i} />
		</div>
	));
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
const PAD_BUTTON: Record<
	PadFamily | "other",
	{ face?: [string, string, string, string]; rest: Record<number, string> }
> = {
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

function Controls({
	node: n,
	kind,
	family,
	relay,
	busid,
	index,
}: {
	relay: string;
	busid: string;
	index: number;
	node: InputNode;
	kind: Kind;
	family?: PadFamily;
}) {
	const axis = (code: number) => n.axes.find((a) => a.code === code);
	const down = (b: number) => n.pressed.includes(b);
	const unit = (c: number) => {
		const a = axis(c);
		return a ? Math.min(1, Math.max(0, share(a))) : 0.5;
	};
	const pad = kind !== "wheel" && n.buttons.includes(SOUTH) && axis(0) && axis(1);
	const wheel = kind === "wheel" && (axis(8) ?? axis(0));
	const labels = PAD_BUTTON[family ?? "other"];
	const face = labels.face ?? ["N", "E", "S", "W"];
	const arrows = [DPAD_UP, DPAD_RIGHT, DPAD_DOWN, DPAD_LEFT].map(
		(c, i) => down(c) || Math.sign(axis(i % 2 ? 16 : 17)?.value ?? 0) === [-1, 1, 1, -1][i],
	);
	const symmetric = family === "playstation";
	const [seen, setSeen] = useState<number[]>([]);
	useEffect(() => {
		if (n.pressed.some((code) => !seen.includes(code))) setSeen((prev) => [...new Set([...prev, ...n.pressed])]);
	}, [n.pressed, seen]);
	const prefix = useId();
	const paint = (name: string) => "url(#" + prefix + name + ")";
	const gradient = (id: string, top: string, bottom: string) => (
		<linearGradient id={prefix + id} x2="0" y2="1">
			<stop stopColor={top} />
			<stop offset="1" stopColor={bottom} />
		</linearGradient>
	);
	const outline =
		"M166 42 Q115 24 83 54 C40 93 20 227 24 265 C28 305 59 309 84 279 L142 206 Q153 193 169 206 Q194 222 221 202 H299 Q326 222 351 206 Q367 193 378 206 L436 279 C461 309 492 305 496 265 C500 227 480 93 437 54 Q405 24 354 42 Q260 37 166 42Z";
	const stick = (x: number, y: number, axis: number, button: number) => (
		<g transform={"translate(" + x + " " + y + ")"}>
			<circle r="39" fill="#12131b" stroke="#525361" strokeWidth="1.5" />
			<circle r="34" fill={paint("inset")} stroke="#0a0a13" strokeWidth="3" />
			<g
				className="stick-cap"
				style={{ transform: "translate(" + (unit(axis) - 0.5) * 22 + "px," + (unit(axis + 1) - 0.5) * 22 + "px)" }}
			>
				<circle cy="3" r="26" fill="#080913" />
				<circle
					r="25"
					fill={paint("rubber")}
					stroke={down(button) ? "#c5adff" : "#595866"}
					strokeWidth={down(button) ? 4 : 1.5}
				/>
				<circle
					r="20"
					stroke="#838393"
					strokeDasharray="1 3"
					strokeWidth="2"
					fill={down(button) ? "#8658ee" : paint("inset")}
				/>
			</g>
		</g>
	);

	return (
		<>
			<div className="spread input-state">
				<span className="paired">
					<i />
					Live input
				</span>
				{n.buttons.length > 0 && (
					<div className="actions">
						<small>
							{seen.length} / {n.buttons.length} buttons tested
						</small>
						<Button
							variant="ghost"
							size="icon"
							aria-label="Reset tested buttons"
							title="Reset tested buttons"
							onClick={() => setSeen([])}
						>
							<RotateCcw />
						</Button>
					</div>
				)}
			</div>
			{pad && (
				<>
					<div className="trigger-pair">
						{[2, 5].map((c, i) => {
							const b = 0x138 + i;
							if (!axis(c) && !n.buttons.includes(b)) return <div key={c} />;
							const value = axis(c) ? unit(c) : Number(down(b));
							return (
								<div key={c}>
									<b data-down={down(b)} data-tested={seen.includes(b)}>
										{labels.rest[b]}
									</b>
									<span>
										<span style={{ width: value * 100 + "%" }} />
									</span>
									<output>{Math.round(value * 100)}%</output>
								</div>
							);
						})}
					</div>
					<svg
						className="pad-map"
						viewBox="0 0 520 317"
						role="img"
						aria-label="Stick positions, D-pad and face buttons"
					>
						<defs>
							{gradient(`shell`, symmetric ? `#f7f8ff` : `#565b6e`, symmetric ? `#acafc3` : `#252535`)}
							{gradient(`rubber`, `#484854`, `#181820`)}
							{gradient(`inset`, `#080915`, `#363644`)}
							{gradient(`panel`, `#333542`, `#12121c`)}
							{gradient(`key`, `#fafaff`, `#a3a7bf`)}
							<radialGradient id={prefix + `glass`} cx=".43" cy=".35">
								<stop stopColor="#565767" />
								<stop offset="1" stopColor="#272733" />
							</radialGradient>
							<pattern width="6" height="6" patternUnits="userSpaceOnUse" id={prefix + `dots`}>
								<circle cx="2" cy="2" r="1" fill="#000" opacity=".22" />
							</pattern>
						</defs>
						{[0, 1].map((e) => (
							<g key={e} transform={`translate(` + (e ? 344 : 86) + ` 8)`}>
								<path
									d="M1 43 L6 18 Q10 5 38 5 Q63 5 78 22 L88 55Z"
									fill={down(310 + e) ? `#a77cff` : paint(`rubber`)}
									stroke="#68687a"
									strokeWidth="2"
								/>
								<text x="44" y="18" fill={down(310 + e) ? `#150e2c` : `white`} fontSize="13">
									{labels.rest[310 + e]}
								</text>
							</g>
						))}
						<path d={outline} fill="#12121c" stroke="#0a0a10" strokeWidth="5" transform="translate(0 5)" />
						<path d={outline} fill={paint(`shell`)} stroke={symmetric ? `#9699b4` : `#767a93`} strokeWidth="1.6" />
						{[0, 1].map((e) => (
							<g key={e} transform={e ? `translate(520 0) scale(-1 1)` : ``}>
								<path d="M31 250 Q34 177 66 101 L89 153 Q78 217 49 289 Q28 286 31 250" fill={paint(`dots`)} />
								<path
									d="M58 296 C85 265 83 190 135 169 C151 161 166 141 167 91 L184 48 L261 46 V201 H223 Q197 225 160 204 Q151 196 142 208 L82 281Q69 296 58 296"
									fill={paint(`panel`)}
								/>
								<path d="M164 51 Q182 121 195 125" fill="none" stroke="#aa8cff" strokeWidth="5" strokeLinecap="round" />
							</g>
						))}
						<path d="M260 47V201" stroke={paint(`panel`)} strokeWidth="3" />
						{symmetric && (
							<g>
								<path
									d="M169 44 Q260 37 351 44 L333 107 Q330 118 317 118 H203 Q190 118 187 107Z"
									fill={paint(`shell`)}
									stroke="#797e95"
								/>
								<path
									d="M172 47 Q260 40 348 47 L331 105 Q328 115 316 115 H204 Q192 115 189 105Z"
									fill={paint(`dots`)}
									opacity=".34"
								/>
							</g>
						)}
						{Array.from({ length: 15 }, (e, t) => (
							<circle
								key={t}
								cx={238 + (t % 5) * 11 + (Math.floor(t / 5) % 2) * 4}
								cy={126 + Math.floor(t / 5) * 6}
								r="1.75"
								fill="#07070e"
							/>
						))}
						{[0, 1].map((e) => (
							<g key={e} transform={`translate(` + (e ? 367 : 153) + ` 66)`}>
								<rect
									x="-7"
									y="-13"
									width="14"
									height="26"
									rx="7"
									stroke="#565563"
									fill={down(314 + e) ? `#a780ff` : paint(`rubber`)}
								/>
								<path d="M-4 -3H4 M-4 0H4 M-4 3H4" stroke="#d3d4e5" strokeWidth="1.4" />
							</g>
						))}
						<g transform={`translate(260 ` + (symmetric ? 162 : 88) + `)`}>
							<circle r="15" fill={down(316) ? `#a77cff` : `#11111b`} stroke="#57586e" />
							<path
								d="M0 -8v9M-5-5a7 7 0 1 0 10 0"
								fill="none"
								stroke="#f4f4ff"
								strokeWidth="2.3"
								strokeLinecap="round"
							/>
						</g>
						{stick(symmetric ? 189 : 113, symmetric ? 171 : 114, 0, 317)}
						{axis(3) && axis(4) && stick(331, 171, 3, 318)}
						<g transform={symmetric ? `translate(111 115)` : `translate(189 171)`}>
							<circle r="39" fill="#191a26" stroke="#68697a" strokeWidth="1.5" />
							{arrows.map((e, t) => (
								<g key={t} transform={`rotate(` + t * 90 + `)`}>
									<path
										d="M0 -2L-11 -12V-30Q-11-34 -6-34H6Q11-34 11-30V-12Z"
										stroke={e ? `#decfff` : `#74768c`}
										fill={e ? `#9969f7` : paint(symmetric ? `key` : `rubber`)}
									/>
									<path d="M-5-22L0-28L5-22Z" fill={symmetric ? `#55576d` : `#adaec9`} />
								</g>
							))}
						</g>
						{[NORTH, EAST, SOUTH, WEST].map((e, t) => {
							const n = (
								symmetric ? [`#60dec8`, `#ff9099`, `#96bbff`, `#eda3ed`] : [`#ffd06b`, `#ff8579`, `#7de698`, `#85bfff`]
							)[t];
							return (
								<g
									key={e}
									transform={`translate(` + (409 + [0, 32, 0, -32][t]) + ` ` + (115 + [-32, 0, 32, 0][t]) + `)`}
								>
									<circle r="19.5" cy="1" fill="#0c0c16" />
									<circle
										r="17"
										stroke={down(e) ? `white` : `#68697c`}
										strokeWidth="1.5"
										fill={down(e) ? n : paint(`glass`)}
									/>
									<text y="1" fill={down(e) ? `#13121e` : n} fontSize={symmetric ? 21 : 17}>
										{face[t]}
									</text>
								</g>
							);
						})}
					</svg>
					<div className="stick-pair">
						{[0, 3].map(
							(c) =>
								axis(c) &&
								axis(c + 1) && (
									<div key={c}>
										<svg viewBox="-30 -30 60 60" aria-hidden>
											<circle r="27" fill="none" stroke="var(--line)" strokeWidth="2" />
											<path d="M-27 0H27M0-27V27" stroke="var(--line)" />
											<circle r="4" fill="var(--violet)" cx={(unit(c) - 0.5) * 48} cy={(unit(c + 1) - 0.5) * 48} />
										</svg>
										<div>
											<strong>{c ? "Right stick" : "Left stick"}</strong>
											<small>
												X <output>{(2 * unit(c) - 1).toFixed(2)}</output> Y{" "}
												<output>{(2 * unit(c + 1) - 1).toFixed(2)}</output>
											</small>
										</div>
									</div>
								),
						)}
					</div>
				</>
			)}
			{(wheel || kind === "pedals") && (
				<div className="drive-bank">
					{wheel && (
						<div className="steering">
							<svg viewBox="0 0 240 240" role="img" aria-label="Steering position">
								<defs>
									{gradient(`rim`, `#535569`, `#15161d`)}
									{gradient(`metal`, `#d6d7dc`, `#696c7f`)}
								</defs>
								<g transform={`rotate(` + (unit(wheel.code) - 0.5) * 300 + ` 120 120)`}>
									<path fill={paint(`metal`)} d="M15 98L120 113L225 98V124L148 140L130 227H110L92 140L15 124Z" />
									<circle cx="120" cy="120" r="102" fill="none" stroke="#0b0c13" strokeWidth="33" />
									<circle cx="120" cy="120" r="102" fill="none" stroke={paint(`rim`)} strokeWidth="27" />
									<circle cx="120" cy="120" r="93" fill="none" stroke="#8e8da4" strokeDasharray="3 4" />
									<path stroke="#b09bff" strokeWidth="28" d="M111 18h18" />
									<circle cx="120" cy="120" r="44" stroke="#34354a" strokeWidth="8" fill="#11111a" />
									{Array.from({ length: 6 }, (e, t) => (
										<circle
											key={t}
											cx="120"
											cy="88"
											r="2.6"
											transform={`rotate(` + t * 60 + ` 120 120)`}
											fill="#888a9b"
										/>
									))}
								</g>
							</svg>
							<strong>{Math.round((unit(wheel.code) - 0.5) * 200)}%</strong>
						</div>
					)}
					{(kind === "pedals" || wheel) && (
						<div className="pedal-bank">
							{n.axes
								.filter((a) => a !== wheel && a.code < 16)
								.map((a) => (
									<div key={a.code}>
										<div className="pedal-travel">
											<div style={{ height: unit(a.code) * 100 + "%" }} />
										</div>
										<strong>{AXIS_NAME[a.code] ?? "Axis " + a.code}</strong>
										<output>{Math.round(unit(a.code) * 100)}%</output>
									</div>
								))}
						</div>
					)}
				</div>
			)}
			<InputLab relay={relay} busid={busid} node={n} index={index} pad={!!pad} />
			<details className="raw-inputs" open={(!pad && !wheel && kind !== "pedals") || undefined}>
				<summary>Input details</summary>
				{pad && (
					<div className="keys">
						{n.buttons.map((b) => (
							<span key={b} data-down={down(b)} data-tested={seen.includes(b)}>
								{labels.rest[b] ??
									face[[NORTH, EAST, SOUTH, WEST].indexOf(b)] ??
									["↑", "→", "↓", "←"][[DPAD_UP, DPAD_RIGHT, DPAD_DOWN, DPAD_LEFT].indexOf(b)] ??
									"B" + (n.buttons.indexOf(b) + 1)}
							</span>
						))}
					</div>
				)}
				<div className="axes">
					{n.axes.map((a) => {
						const name = pad
							? (
									{
										0: "Left X",
										1: "Left Y",
										3: "Right X",
										4: "Right Y",
										2: labels.rest[0x138],
										5: labels.rest[0x139],
									} as Record<number, string>
								)[a.code]
							: wheel && a === wheel
								? "Steering"
								: null;
						const value = unit(a.code) * 100;
						return (
							<div key={a.code} title={a.min + " … " + a.max}>
								<span>
									{name ??
										AXIS_NAME[a.code] ??
										(a.code >= 16 && a.code <= 23
											? "Hat " + (1 + Math.floor((a.code - 16) / 2)) + (a.code % 2 ? " Y" : " X")
											: "Axis " + a.code)}
								</span>
								<div>
									<div style={{ width: value + "%" }} />
								</div>
								<output>{a.value}</output>
							</div>
						);
					})}
				</div>
			</details>
			{!pad && n.buttons.length > 0 && (
				<div className="keys">
					{n.buttons.map((b) => (
						<span key={b} data-down={down(b)} data-tested={seen.includes(b)}>
							{n.buttons.indexOf(b) + 1}
						</span>
					))}
				</div>
			)}
		</>
	);
}
