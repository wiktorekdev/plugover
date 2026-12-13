import { type FormEvent, useCallback, useEffect, useState } from "react";
import { toast } from "sonner";
import { ChevronLeft, Monitor } from "lucide-react";
import { Button, Card, Badge, InputText, Spinner } from "./controls";
import { call, type Found, type Relay } from "./api";

type PairedRelay = Pick<Relay, "id" | "name">;
export function Setup({ onPaired, onCancel }: { onPaired: (relay: PairedRelay) => void; onCancel?: () => void }) {
	const [found, setFound] = useState<Found[]>();
	const [target, setTarget] = useState<{ name: string; address: string }>();

	const [address, setAddress] = useState("");

	const discover = useCallback(async () => {
		setFound(undefined);
		try {
			setFound((await call<{ relays: Found[] }>("discover", {})).relays);
		} catch (e) {
			setFound([]);
			toast.error((e as Error).message);
		}
	}, []);

	useEffect(() => {
		void discover();
	}, [discover]);

	const pair = (name: string, address: string) => setTarget({ name, address });

	if (target) {
		return (
			<CodeEntry
				{...target}
				onCancel={() => setTarget(undefined)}
				onPaired={(relay) => {
					setTarget(undefined);
					onPaired(relay);
				}}
			/>
		);
	}

	const submit = (e: FormEvent) => {
		e.preventDefault();
		if (address.trim()) void pair(address.trim(), address.trim());
	};

	return (
		<section className="flex flex-col gap-6">
			{onCancel && <BackLink onClick={onCancel} />}
			<header>
				<h1 className="text-2xl font-semibold tracking-tight">Pair a relay</h1>
			</header>

			<div className="pair-options">
				<div className="flow-list">
					<div className="spread">
						<h2>Local network</h2>
						<Button variant="ghost" className="h-input-height" onClick={discover} disabled={found === undefined}>
							Search again
						</Button>
					</div>
					<Card padding={false}>
						{found === undefined ? (
							<div className="flex items-center gap-3 p-5 text-muted-foreground">
								<Spinner /> Searching the local network
							</div>
						) : found.length === 0 ? (
							<p className="p-5 text-muted-foreground">
								No relays found. Check that the relay is running and its firewall allows TCP 7275 and UDP 5353.
							</p>
						) : (
							<ul>
								{found.map((f) => {
									// Older daemons only list addresses; the first is the best guess there.
									const address = f.address === undefined ? f.addresses[0] : f.address;
									return (
										<li key={f.id} className="flex items-center gap-4 border-b border-border p-4 last:border-0">
											<Monitor className="size-5 text-primary" />
											<div className="min-w-0 flex-1">
												<p className="font-medium">{f.name}</p>
												<p className="truncate text-sm text-muted-foreground">
													{address ?? `Not reachable from this computer (${f.addresses.join(", ") || "no address"})`}
												</p>
											</div>
											{f.paired ? (
												<Badge variant="success">Paired</Badge>
											) : (
												<Button disabled={!address} onClick={() => address && pair(f.name, address)}>
													Pair
												</Button>
											)}
										</li>
									);
								})}
							</ul>
						)}
					</Card>
				</div>
				<div className="panel padded">
					<form onSubmit={submit} className="flex flex-wrap items-end gap-2">
						<label className="flex min-w-0 flex-1 flex-col gap-1 text-sm">
							<span className="text-muted-foreground">Relay address</span>
							<InputText value={address} onChange={(e) => setAddress(e.target.value)} placeholder="192.168.1.50" />
						</label>
						<Button type="submit" disabled={!address.trim()} variant="secondary" className="h-input-height px-6">
							Continue
						</Button>
					</form>
				</div>
			</div>
		</section>
	);
}

export function CodeEntry({
	name,
	address,
	onCancel,
	onPaired,
}: {
	name: string;
	address: string;
	onCancel: () => void;
	onPaired: (relay: PairedRelay) => void;
}) {
	const [code, setCode] = useState("");
	const [busy, setBusy] = useState(false);
	const [failure, setFailure] = useState<string>();
	const digits = code.replace(/\D/g, "");

	const submit = async (e: FormEvent) => {
		e.preventDefault();
		if (busy || digits.length !== 6) return;
		setBusy(true);
		setFailure(undefined);
		try {
			const { relay } = await call<{ relay: PairedRelay }>("pair", { address, code: digits });
			onPaired(relay);
		} catch (err) {
			setFailure((err as Error).message);
		} finally {
			setBusy(false);
		}
	};

	return (
		<section className="flex flex-col gap-6">
			<BackLink onClick={onCancel} disabled={busy} />
			<header>
				<h1 className="text-2xl font-semibold tracking-tight">Pair with {name}</h1>
				<p className="mt-1 max-w-prose text-muted-foreground">Enter the six-digit code shown on the relay.</p>
			</header>
			<Card className="gap-4">
				<form onSubmit={submit} className="flex flex-wrap items-center gap-3">
					<InputText
						value={code}
						onChange={(e) => setCode(e.target.value)}
						placeholder="000 000"
						inputMode="numeric"
						autoComplete="one-time-code"
						aria-label="Pairing code"
						disabled={busy}
						autoFocus
						className="w-44 text-center font-mono text-xl tracking-[0.3em] md:text-xl"
					/>
					<Button type="submit" className="h-input-height px-6" disabled={busy || digits.length !== 6}>
						{busy ? <Spinner /> : "Pair"}
					</Button>
				</form>
				{failure && (
					<p role="alert" className="text-sm text-destructive">
						Pairing failed. {failure}
					</p>
				)}
				<p className="text-sm text-muted-foreground">
					For a new code, run <Cmd>plugover code</Cmd> on {name} as root or administrator. Codes expire after 15
					minutes.
				</p>
			</Card>
		</section>
	);
}

function BackLink({ onClick, disabled }: { onClick: () => void; disabled?: boolean }) {
	return (
		<div className="-mb-3">
			<Button size="sm" variant="ghost" className="-ml-3" onClick={onClick} disabled={disabled}>
				<ChevronLeft className="size-4" /> Back
			</Button>
		</div>
	);
}
function Cmd({ children }: { children: React.ReactNode }) {
	return <code className="whitespace-nowrap rounded bg-muted px-1.5 py-0.5">{children}</code>;
}
