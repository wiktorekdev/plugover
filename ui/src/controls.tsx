import * as Pick from "@radix-ui/react-select";
import * as Dialog from "@radix-ui/react-dialog";
import { Skeleton } from "skullet/react";
import { Children, isValidElement, useEffect, useState } from "react";
import { Check, ChevronDown, LoaderCircle, X } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

export const cn = (...args: unknown[]) => args.filter(Boolean).join(" ");
type ButtonProps = ComponentProps<"button"> & { variant?: string; size?: string };
export function Button({ variant = "primary", size, className, ...props }: ButtonProps) {
	return <button type="button" className={cn("btn", variant, size, className)} {...props} />;
}
export function InputText({ className, ...props }: ComponentProps<"input">) {
	return <input className={cn("field", className)} {...props} />;
}
export function Select({
	value,
	onValueChange,
	disabled,
	children,
	className,
	...props
}: PickProps & { value: string; onValueChange: (value: string) => void; children: ReactNode }) {
	return (
		<Pick.Root value={value} onValueChange={onValueChange} disabled={disabled}>
			<Pick.Trigger {...props} className={cn("picker", className)}>
				<Pick.Value />
				<Pick.Icon>
					<ChevronDown />
				</Pick.Icon>
			</Pick.Trigger>
			<Pick.Portal>
				<Pick.Content position="popper" sideOffset={5} collisionPadding={10} className="pop-list">
					<Pick.Viewport>
						{Children.map(children, (child) => {
							if (!isValidElement<ComponentProps<"option">>(child)) return null;
							return (
								<Pick.Item className="pop-item" value={String(child.props.value)} disabled={child.props.disabled}>
									<Pick.ItemText>{child.props.children}</Pick.ItemText>
									<Pick.ItemIndicator>
										<Check />
									</Pick.ItemIndicator>
								</Pick.Item>
							);
						})}
					</Pick.Viewport>
				</Pick.Content>
			</Pick.Portal>
		</Pick.Root>
	);
}
type PickProps = Pick<ComponentProps<"button">, "disabled" | "aria-label" | "title" | "className">;

export function Sheet({
	title,
	subtitle,
	close,
	children,
	className,
	busy,
}: {
	title: string;
	subtitle: string;
	close: () => void;
	children: ReactNode;
	className?: string;
	busy?: boolean;
}) {
	const [open, setOpen] = useState(true);
	return (
		<Dialog.Root
			open={open}
			onOpenChange={(open) => {
				if (!open && !busy) setOpen(false);
			}}
		>
			<Dialog.Portal>
				<Dialog.Overlay className="veil" />
				<Dialog.Content
					onCloseAutoFocus={() => {
						if (!open) close();
					}}
					className={cn("sheet", className)}
				>
					<div className="sheet-heading">
						<div>
							<Dialog.Title>{title}</Dialog.Title>
							<Dialog.Description>{subtitle}</Dialog.Description>
						</div>
						<Dialog.Close className="btn ghost icon" disabled={busy} aria-label="Close">
							<X />
						</Dialog.Close>
					</div>
					{children}
				</Dialog.Content>
			</Dialog.Portal>
		</Dialog.Root>
	);
}

export function LoadingRows({ label, count = 2 }: { label: string; count?: number }) {
	// Skip placeholder flashes for cached data and quick local responses.
	const [show, setShow] = useState(false);
	useEffect(() => {
		const t = setTimeout(() => setShow(true), 180);
		return () => clearTimeout(t);
	}, []);
	return (
		<div className="reading" role="status">
			<span className="sr-only">{label}</span>
			{show && (
				<Skeleton loading label={label}>
					{Array.from({ length: count }, (_, i) => (
						<div className="row" key={i}>
							<LoaderCircle />
							<div className="grow">
								<strong>{label}</strong>
								<small>Reading the current status</small>
							</div>
						</div>
					))}
				</Skeleton>
			)}
		</div>
	);
}

export function Switch({
	checked,
	onCheckedChange,
	className,
	...props
}: ComponentProps<"button"> & { checked: boolean; onCheckedChange: (checked: boolean) => void }) {
	return (
		<button
			type="button"
			role="switch"
			aria-checked={checked}
			data-state={checked ? "checked" : "unchecked"}
			onClick={() => onCheckedChange(!checked)}
			className={cn("toggle", className)}
			{...props}
		>
			<span />
		</button>
	);
}
export function Card({
	children,
	padding = true,
	className,
	muted,
}: {
	children: ReactNode;
	padding?: boolean;
	className?: string;
	muted?: boolean;
}) {
	return <div className={cn("panel flex flex-col", padding && "p-5", muted && "soft", className)}>{children}</div>;
}
export function Badge({ children }: { children: ReactNode; size?: string; variant?: string }) {
	return <span className="badge">{children}</span>;
}
export const Spinner = () => <LoaderCircle aria-label="Loading" className="size-4 animate-spin" />;
