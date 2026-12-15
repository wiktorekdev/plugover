import { useRef, useState } from "react";
import { Search, X, CornerDownLeft } from "lucide-react";
import { fields, groups, periods, quote, tokens, type Field, type LogRow } from "./activity-filter";
import { Button } from "./controls";

export function LogSearch({ query, search, rows }: { query: string; search: (q: string) => void; rows: LogRow[] }) {
	const input = useRef<HTMLInputElement>(null);
	const mirror = useRef<HTMLDivElement>(null);
	const [caret, move] = useState(0);
	const [open, show] = useState(false);
	const [index, select] = useState(0);
	const parts = tokens(query);
	const part = parts.find((t) => t.start <= caret && t.end >= caret);
	const field = part?.field;
	const choices = field
		? Array.from(
				new Set(
					field === "type"
						? Object.keys(groups)
						: field === "since"
							? Object.keys(periods)
							: rows.flatMap((r) => (field === "source" ? (r.sources ?? []) : (r[field] ?? []))),
				),
			).filter(Boolean)
		: Object.keys(fields);
	const needle = (part?.value ?? "").toLowerCase();
	const results = choices
		.filter((v) => v.toLowerCase().includes(needle) && (!field || v.toLowerCase() !== needle))
		.slice(0, 8);
	const visible = open && results.length > 0;
	const selected = index < results.length ? index : 0;
	function choose(option: string) {
		const text = field ? field + ":" + quote(option) + " " : option + ":";
		const start = part?.start ?? caret;
		const before = query.slice(0, start);
		const after = query.slice(part?.end ?? caret);
		search(before + text + after);
		select(0);
		move(start + text.length);
		show(!field);
		requestAnimationFrame(() => {
			input.current?.focus();
			input.current?.setSelectionRange(start + text.length, start + text.length);
		});
	}
	return (
		<div className="searchbox">
			<Search />
			<div className="query-field">
				<div aria-hidden className="query-mirror" ref={mirror}>
					{parts.map((p, i) => (
						<span key={p.start}>
							{query.slice(parts[i - 1]?.end ?? 0, p.start)}
							<span className={p.field ? (p.valid ? "valid" : "incomplete") : undefined}>{p.text}</span>
						</span>
					))}
					{query.slice(parts.at(-1)?.end ?? 0)}
				</div>
				<input
					ref={input}
					role="combobox"
					aria-label="Search activity"
					aria-autocomplete="list"
					aria-controls="log-options"
					aria-expanded={visible}
					aria-activedescendant={visible ? "log-option-" + selected : undefined}
					placeholder="Search events or add a filter…"
					value={query}
					autoComplete="off"
					spellCheck={false}
					onFocus={() => show(true)}
					onBlur={() => show(false)}
					onClick={() => show(true)}
					onSelect={(e) => move(e.currentTarget.selectionStart ?? 0)}
					onScroll={(e) => {
						if (mirror.current) mirror.current.scrollLeft = e.currentTarget.scrollLeft;
					}}
					onChange={(e) => {
						search(e.target.value);
						move(e.target.selectionStart ?? 0);
						show(true);
						select(0);
					}}
					onKeyDown={(e) => {
						if (e.nativeEvent.isComposing) return;
						if (e.key === "Escape") {
							show(false);
							return;
						}
						if (e.key === "ArrowDown" || e.key === "ArrowUp") {
							e.preventDefault();
							show(true);
							if (results.length)
								select(visible ? (selected + (e.key === "ArrowDown" ? 1 : -1) + results.length) % results.length : 0);
						}
						if (visible && e.key === "Enter") {
							e.preventDefault();
							choose(results[selected]);
						}
					}}
				/>
			</div>
			{query && (
				<Button
					variant="ghost"
					size="icon"
					aria-label="Clear filters"
					onClick={() => {
						search("");
						move(0);
						input.current?.focus();
					}}
				>
					<X />
				</Button>
			)}
			{visible && (
				<div className="log-options pop-list" role="listbox" id="log-options" aria-label="Search suggestions">
					<small>{field ? fields[field] : "Filter by"}</small>
					{results.map((v, i) => (
						<button
							type="button"
							className="pop-item"
							role="option"
							key={v}
							id={"log-option-" + i}
							tabIndex={-1}
							aria-selected={i === selected}
							onPointerMove={() => select(i)}
							onMouseDown={(e) => e.preventDefault()}
							onClick={() => choose(v)}
						>
							<span>{field ? field + ":" : v + ":"}</span>
							{field ? v : fields[v as Field]}
							{i === selected && <CornerDownLeft />}
						</button>
					))}
				</div>
			)}
		</div>
	);
}
