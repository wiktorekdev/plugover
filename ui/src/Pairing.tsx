import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, Check, Copy, KeyRound, Monitor, RefreshCw, Server } from "lucide-react";
import { toast } from "sonner";
import { Button, InputText, LoadingRows, Sheet, Spinner } from "./controls";
import { call, type Found, type Relay } from "./api";

type Paired = (relay: Pick<Relay, "id" | "name">) => void;
type Target = { name: string; address: string };

export function Setup({ onPaired, onCancel }: { onPaired: Paired; onCancel?: () => void }) {
	const [found, setFound] = useState<Found[]>();
	const [target, setTarget] = useState<Target>();
	const [address, setAddress] = useState("");
	const [error, setError] = useState("");
	const [busy, setBusy] = useState(true);
	async function discover() {
		setBusy(true);
		setError("");
		try {
			setFound((await call<{ relays: Found[] }>("discover", {})).relays);
		} catch (e) {
			setError((e as Error).message);
		} finally {
			setBusy(false);
		}
	}
	useEffect(() => {
		const t = setTimeout(discover, 0);
		return () => clearTimeout(t);
	}, []);
	const list = (
		<div className="pair-body">
			<div className="spread">
				<h3>On your network</h3>
				<Button size="sm" variant="ghost" disabled={busy} onClick={discover}>
					<RefreshCw className={busy ? "animate-spin" : ""} />
					{busy ? "Searching…" : "Search again"}
				</Button>
			</div>
			{error && (
				<p role="alert" className="notice">
					{error}
				</p>
			)}
			{!found && busy ? (
				<LoadingRows label="Looking for relays" />
			) : found?.length ? (
				<div className="discovery">
					{found.map((f) => {
						const at = f.address === undefined ? f.addresses[0] : f.address;
						return (
							<div key={f.id} className="row">
								<Server />
								<div className="grow">
									<strong>{f.name}</strong>
									<small>{at ?? f.addresses.join(", ")}</small>
								</div>
								{f.paired ? (
									<span className="paired">
										<Check />
										Paired
									</span>
								) : at ? (
									<Button variant="connect" size="sm" onClick={() => setTarget({ address: at, name: f.name })}>
										Select <ArrowRight />
									</Button>
								) : (
									<small>Unreachable</small>
								)}
							</div>
						);
					})}
				</div>
			) : (
				!error && (
					<div className="empty-note">
						<Server />
						No relays found. Start Plugover on the other computer or enter its address below.
					</div>
				)
			)}
			<form
				onSubmit={(e) => {
					e.preventDefault();
					if (address.trim()) setTarget({ address: address.trim(), name: address.trim() });
				}}
			>
				<label htmlFor="relay-address">Connect by address</label>
				<div className="entry">
					<InputText
						id="relay-address"
						autoComplete="off"
						autoCapitalize="none"
						spellCheck={false}
						value={address}
						onChange={(e) => setAddress(e.target.value)}
						placeholder="Hostname or IP, optionally with port"
					/>
					<Button type="submit" disabled={!address.trim()}>
						Continue <ArrowRight />
					</Button>
				</div>
			</form>
		</div>
	);
	if (target)
		return (
			<CodeEntry
				{...target}
				onCancel={() => setTarget(undefined)}
				onClose={onCancel}
				inline={!onCancel}
				onPaired={onPaired}
			/>
		);
	const title = "Pair a relay",
		subtitle = "Choose the computer with your USB or Bluetooth devices.";
	return onCancel ? (
		<Sheet title={title} subtitle={subtitle} close={onCancel}>
			{list}
		</Sheet>
	) : (
		<section className="first-relay panel">
			<div className="pair-graphic" aria-hidden>
				<Server />
				<span />
				<KeyRound />
				<span />
				<Monitor />
			</div>
			<h1>{title}</h1>
			<p>{subtitle}</p>
			{list}
		</section>
	);
}

export function CodeEntry({
	name,
	address,
	onCancel,
	onClose = onCancel,
	onPaired,
	inline,
}: Target & {
	onCancel: () => void;
	onClose?: () => void;
	onPaired: Paired;
	inline?: boolean;
}) {
	const [code, setCode] = useState("");
	const [busy, setBusy] = useState(false);
	const [failure, setFailure] = useState("");
	const ref = useRef<HTMLInputElement>(null);
	const title = "Pair with " + name;
	const subtitle = "Enter the six-digit code from the relay. It expires in 15 minutes.";
	const form = (
		<form
			className="pair-body"
			onSubmit={async (e) => {
				e.preventDefault();
				if (busy || code.length !== 6) return;
				setBusy(true);
				setFailure("");
				try {
					const result = await call<{ relay: Pick<Relay, "id" | "name"> }>("pair", { address, code });
					onPaired(result.relay);
				} catch (e) {
					setFailure((e as Error).message);
					setCode("");
					requestAnimationFrame(() => ref.current?.focus());
				} finally {
					setBusy(false);
				}
			}}
		>
			<div className="pair-route">
				<Server />
				<span>{address}</span>
				<div />
				<KeyRound />
				<div />
				<Monitor />
				This PC
			</div>
			<label className="digits">
				<input
					ref={ref}
					autoFocus
					enterKeyHint="go"
					inputMode="numeric"
					autoComplete="one-time-code"
					aria-label="Pairing code"
					value={code}
					disabled={busy}
					onChange={(e) => {
						setCode(e.target.value.replace(/\D/g, "").slice(0, 6));
						setFailure("");
					}}
				/>
				{Array.from({ length: 6 }, (_, i) => (
					<span key={i} aria-hidden data-current={i === code.length}>
						{code[i]}
					</span>
				))}
			</label>
			{failure && (
				<p role="alert" className="notice">
					{failure}
				</p>
			)}
			<small>
				On the relay, choose <strong>Generate pairing code</strong> or run this command as an administrator.
			</small>
			<button
				className="copy-command"
				type="button"
				onClick={async () => {
					try {
						await navigator.clipboard.writeText("plugover code");
						toast.success("Command copied");
					} catch {
						toast.error("Copy the command manually");
					}
				}}
			>
				<code>plugover code</code>
				<Copy />
			</button>
			<div className="spread">
				<Button variant="ghost" disabled={busy} onClick={onCancel}>
					<ArrowLeft />
					Back
				</Button>
				<Button type="submit" disabled={busy || code.length !== 6}>
					{busy ? <Spinner /> : <KeyRound />}
					{busy ? "Pairing…" : "Pair relay"}
				</Button>
			</div>
		</form>
	);
	return inline ? (
		<section className="first-relay panel">
			<h1>{title}</h1>
			<p>{subtitle}</p>
			{form}
		</section>
	) : (
		<Sheet title={title} subtitle={subtitle} close={onClose} busy={busy}>
			{form}
		</Sheet>
	);
}
