// Bridges punktfunk and the Plugover host daemon: tells the daemon when a stream starts and
// stops. All USB work happens in the daemon, which runs outside the plugin sandbox.

import { definePlugin } from "@punktfunk/host";
import { followStreams } from "./streams";

export default definePlugin({
	name: "plugover",
	main: async (pf) => {
		followStreams(pf);
		await new Promise(() => {});
	},
});
