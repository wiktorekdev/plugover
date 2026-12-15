import { useState, useEffect, useCallback, useRef } from "react";
import { call } from "./api";
import { Spinner } from "./controls";

export function useRequest<T>(op: string, auto = true, poll = 0) {
	const [data, setData] = useState<T>();
	const [error, setError] = useState("");
	const [busy, setBusy] = useState(auto);
	const request = useRef(0);
	const [checked, setChecked] = useState<Date>();
	const load = useCallback(async () => {
		const id = ++request.current;
		setBusy(true);
		setError("");
		try {
			const response = await call<T>(op, {});
			if (request.current !== id) return;
			setData(response);
			setChecked(new Date());
			setError("");
		} catch (e) {
			if (request.current === id) setError((e as Error).message);
		} finally {
			if (request.current === id) setBusy(false);
		}
	}, [op]);
	useEffect(() => {
		if (!auto) return;
		let stopped = false;
		let timer: ReturnType<typeof setTimeout>;
		async function run() {
			await load();
			if (!stopped && poll) timer = setTimeout(run, poll);
		}
		timer = setTimeout(run, 0);
		return () => {
			stopped = true;
			clearTimeout(timer);
		};
	}, [auto, load, poll]);
	return {
		data,
		load,
		busy,
		error,
		checked,
		notice: error ? (
			<p className="notice" role="alert">
				{error}
			</p>
		) : busy && !data ? (
			<Spinner />
		) : null,
	};
}
export function useAction() {
	const [pending, setPending] = useState(false);
	const [problem, setProblem] = useState("");
	async function perform(action: () => Promise<void>) {
		setPending(true);
		setProblem("");
		try {
			await action();
		} catch (e) {
			setProblem((e as Error).message);
		} finally {
			setPending(false);
		}
	}
	return {
		pending,
		perform,
		problem: problem && (
			<div className="notice" role="alert">
				{problem}
			</div>
		),
	};
}
