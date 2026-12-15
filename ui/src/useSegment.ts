import { useLayoutEffect, useRef } from "react";

// Measure the actual buttons so the indicator follows font and breakpoint changes.
export function useSegment<T extends HTMLElement>(value: string) {
	const ref = useRef<T>(null);
	useLayoutEffect(() => {
		const group = ref.current;
		if (!group) return;
		const active = group.querySelector<HTMLElement>("[aria-current],[aria-pressed=true]");
		if (!active) return;
		const place = () => {
			group.style.setProperty("--segment-x", active.offsetLeft + "px");
			group.style.setProperty("--segment-width", active.offsetWidth + "px");
		};
		place();
		const observer = new ResizeObserver(place);
		observer.observe(group);
		for (const child of Array.from(group.children)) observer.observe(child);
		return () => observer.disconnect();
	}, [value]);
	return ref;
}
