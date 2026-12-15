import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "skullet/styles.css";
import "./styles.css";
import "./panel.css";
import "./models.css";
import "./local.css";
import "./motion.css";

createRoot(document.getElementById("root") as HTMLElement).render(
	<StrictMode>
		<App />
	</StrictMode>,
);
