import { LoaderCircle } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

export const cn = (...args: unknown[]) => args.filter(Boolean).join(" ");
type ButtonProps = ComponentProps<"button"> & { variant?: string; size?: string };
export function Button({ variant = "primary", size, className, ...props }: ButtonProps) {
	return <button type="button" className={cn("btn", variant, size, className)} {...props} />;
}
export function InputText({ className, ...props }: ComponentProps<"input">) {
	return <input className={cn("field", className)} {...props} />;
}
export function Select({ onValueChange, ...props }: ComponentProps<"select"> & { onValueChange: (value: string) => void }) {
	return <select {...props} onChange={(event) => onValueChange(event.target.value)} />;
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
