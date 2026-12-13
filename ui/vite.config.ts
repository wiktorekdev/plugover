import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Relative paths work in the desktop page and in an embedded console.
export default defineConfig({
	base: "./",
	plugins: [react(), tailwindcss()],
});
