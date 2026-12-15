import type { Kind } from "./api";
import { KIND_ICON } from "./icons";

// Category silhouettes. The accent marks the part you hold or move.
const drawings = {
	wheel: (
		<>
			<circle cx="24" cy="24" r="18" strokeWidth="5" />
			<path d="M22 6h4" stroke="var(--violet)" strokeWidth="5" strokeLinecap="butt" />
			<path fill="currentColor" d="M6 19l17 3 19-3v5l-13 5-3 13h-4l-3-13-13-5z" />
			<circle cx="24" cy="25" r="7" stroke="var(--surface)" fill="currentColor" />
			<circle cx="24" cy="25" r="2" fill="var(--surface)" />
		</>
	),
	pedals: (
		<>
			<path d="M6 36h36l2 5H4zM11 35l1-12m12 12 1-12m11 12 2-12" fill="currentColor" strokeWidth="3" />
			{[6, 19, 32].map((x, i) => (
				<g key={x} transform={`translate(${x} ${i === 2 ? 5 : 12}) skewX(-5)`}>
					<rect
						x="1"
						width="10"
						height={i === 2 ? 24 : 17}
						rx="2.5"
						fill={i === 2 ? "var(--violet)" : "currentColor"}
						stroke="none"
					/>
					<path d="M4 5h4M4 9h4M4 13h4" stroke="var(--surface)" strokeWidth="1.5" />
				</g>
			))}
		</>
	),
	gamepad: (
		<>
			<path d="M5 19q2-9 10-8l9 1 9-1q8-1 10 8l3 14c1 6-4 9-8 5l-7-7H17l-7 7c-4 4-9 1-8-5z" fill="currentColor" />
			<path d="M10 20h8m-4-4v8" stroke="var(--surface)" strokeWidth="2.5" />
			<g stroke="none" fill="var(--surface)">
				<circle cx="34" cy="16" r="1.7" />
				<circle cx="38" cy="20" r="1.7" />
				<circle cx="30" cy="20" r="1.7" />
				<circle cx="34" cy="24" r="1.7" />
			</g>
			{[19, 29].map((x) => (
				<circle key={x} cx={x} cy="29" r="4" fill="var(--violet)" stroke="var(--surface)" strokeWidth="1.5" />
			))}
		</>
	),
	audio: (
		<>
			<path d="M7 29v-7a17 17 0 0 1 34 0v7" strokeWidth="4" />
			<path d="M11 11q13-12 26 0" stroke="var(--violet)" strokeWidth="5" />
			<rect x="5" y="23" width="10" height="17" rx="4" fill="currentColor" />
			<rect x="33" y="23" width="10" height="17" rx="4" fill="currentColor" />
			<path d="M36 37q-1 6-10 6h-3" strokeWidth="2.5" />
		</>
	),
	keyboard: (
		<>
			<rect x="2" y="11" width="44" height="26" rx="4" fill="currentColor" />
			<path
				d="M7 17h34M7 23h34M7 29h6m22 0h6"
				stroke="var(--surface)"
				strokeWidth="3"
				strokeDasharray="2 4"
				strokeLinecap="butt"
			/>
			<path d="M17 29h14" stroke="var(--violet)" strokeWidth="4" />
		</>
	),
	mouse: (
		<>
			<rect x="10" y="3" width="28" height="42" rx="14" fill="currentColor" />
			<path d="M24 4v17m-13 0h26" stroke="var(--surface)" />
			<path d="M24 9v6" strokeWidth="5" stroke="var(--violet)" />
		</>
	),
};

export function Equipment({ kind }: { kind: Kind }) {
	const drawing = drawings[kind as keyof typeof drawings];
	const Icon = KIND_ICON[kind] ?? KIND_ICON.other;
	return (
		<div className="equipment" aria-hidden>
			{drawing ? (
				<svg
					viewBox="0 0 48 48"
					stroke="currentColor"
					strokeWidth="2"
					strokeLinejoin="round"
					strokeLinecap="round"
					fill="none"
				>
					{drawing}
				</svg>
			) : (
				<Icon />
			)}
		</div>
	);
}
