import { MonitorPlay } from "lucide-react";
import sunshine from "./brands/sunshine.svg";
import punktfunk from "./brands/punktfunk.svg";

export function Brand({ name }: { name: string }) {
	const key = name.toLowerCase();
	const src = key === "sunshine" || key === "sunshine-flatpak" ? sunshine : key === "punktfunk" ? punktfunk : null;
	return src ? <img className="app-mark" src={src} alt="" /> : <MonitorPlay aria-hidden />;
}
