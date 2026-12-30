//! Line icons from Lucide (https://lucide.dev, ISC licence) and @lucide/lab, and Plugover's own
//! drawings of devices, where the accent marks the part you hold or move.

use crate::catalog::Kind;
use rune::Icon;

pub static ACTIVITY: Icon = Icon {
    name: "activity",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/></g>"##,
};
pub static ARROW_LEFT: Icon = Icon {
    name: "arrow-left",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></g>"##,
};
pub static BATTERY_LOW: Icon = Icon {
    name: "battery-low",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 14v-4"/><path d="M6 14v-4"/><rect x="2" y="6" width="16" height="12" rx="2"/></g>"##,
};
pub static BLUETOOTH: Icon = Icon {
    name: "bluetooth",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 7 10 10-5 5V2l5 5L7 17"/></g>"##,
};
pub static BLUETOOTH_SEARCHING: Icon = Icon {
    name: "bluetooth-searching",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 7 10 10-5 5V2l5 5L7 17"/><path d="M20.83 14.83a4 4 0 0 0 0-5.66"/><path d="M18 12h.01"/></g>"##,
};
pub static CABLE: Icon = Icon {
    name: "cable",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 19a1 1 0 0 1-1-1v-2a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a1 1 0 0 1-1 1z"/><path d="M17 21v-2"/><path d="M19 14V6.5a1 1 0 0 0-7 0v11a1 1 0 0 1-7 0V10"/><path d="M21 21v-2"/><path d="M3 5V3"/><path d="M4 10a2 2 0 0 1-2-2V6a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2a2 2 0 0 1-2 2z"/><path d="M7 5V3"/></g>"##,
};
pub static CHECK: Icon = Icon {
    name: "check",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></g>"##,
};
pub static CHEVRON_DOWN: Icon = Icon {
    name: "chevron-down",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></g>"##,
};
pub static CIRCLE_ALERT: Icon = Icon {
    name: "circle-alert",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/></g>"##,
};
pub static CIRCLE_QUESTION_MARK: Icon = Icon {
    name: "circle-question-mark",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/></g>"##,
};
pub static COPY: Icon = Icon {
    name: "copy",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></g>"##,
};
pub static DOWNLOAD: Icon = Icon {
    name: "download",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/></g>"##,
};
pub static ELLIPSIS: Icon = Icon {
    name: "ellipsis",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></g>"##,
};
pub static JOYSTICK: Icon = Icon {
    name: "joystick",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 17a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v2a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-2Z"/><path d="M6 15v-2"/><path d="M12 15V9"/><circle cx="12" cy="6" r="3"/></g>"##,
};
pub static KEY_ROUND: Icon = Icon {
    name: "key-round",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/></g>"##,
};
pub static LIST: Icon = Icon {
    name: "list",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 5h.01"/><path d="M3 12h.01"/><path d="M3 19h.01"/><path d="M8 5h13"/><path d="M8 12h13"/><path d="M8 19h13"/></g>"##,
};
pub static LOCK: Icon = Icon {
    name: "lock",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></g>"##,
};
pub static MONITOR: Icon = Icon {
    name: "monitor",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></g>"##,
};
pub static PLUS: Icon = Icon {
    name: "plus",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></g>"##,
};
pub static POWER: Icon = Icon {
    name: "power",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/></g>"##,
};
pub static RADIO: Icon = Icon {
    name: "radio",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16.247 7.761a6 6 0 0 1 0 8.478"/><path d="M19.075 4.933a10 10 0 0 1 0 14.134"/><path d="M4.925 19.067a10 10 0 0 1 0-14.134"/><path d="M7.753 16.239a6 6 0 0 1 0-8.478"/><circle cx="12" cy="12" r="2"/></g>"##,
};
pub static REFRESH_CW: Icon = Icon {
    name: "refresh-cw",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></g>"##,
};
pub static ROTATE_CCW: Icon = Icon {
    name: "rotate-ccw",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></g>"##,
};
pub static SERVER: Icon = Icon {
    name: "server",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/></g>"##,
};
pub static STETHOSCOPE: Icon = Icon {
    name: "stethoscope",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 2v2"/><path d="M5 2v2"/><path d="M5 3H4a2 2 0 0 0-2 2v4a6 6 0 0 0 12 0V5a2 2 0 0 0-2-2h-1"/><path d="M8 15a6 6 0 0 0 12 0v-3"/><circle cx="20" cy="10" r="2"/></g>"##,
};
pub static SUN: Icon = Icon {
    name: "sun",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></g>"##,
};
pub static TRASH_2: Icon = Icon {
    name: "trash-2",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 11v6"/><path d="M14 11v6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M3 6h18"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></g>"##,
};
pub static HOURGLASS: Icon = Icon {
    name: "hourglass",
    view: 24.0,
    body: r##"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M5 22h14M5 2h14M17 22v-4.172a2 2 0 0 0-.586-1.414L12 12l-4.414 4.414A2 2 0 0 0 7 17.828V22M7 2v4.172a2 2 0 0 0 .586 1.414L12 12l4.414-4.414A2 2 0 0 0 17 6.172V2"/>"##,
};
pub static UNPLUG: Icon = Icon {
    name: "unplug",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m19 5 3-3"/><path d="m2 22 3-3"/><path d="M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z"/><path d="M7.5 13.5 10 11"/><path d="M10.5 16.5 13 14"/><path d="m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z"/></g>"##,
};
pub static HEADPHONES: Icon = Icon {
    name: "headphones",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/></g>"##,
};
pub static SERVER_OFF: Icon = Icon {
    name: "server-off",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 2h13a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2h-5"/><path d="M10 10 2.5 2.5C2 2 2 2.5 2 5v3a2 2 0 0 0 2 2h6z"/><path d="M22 17v-1a2 2 0 0 0-2-2h-1"/><path d="M4 14a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h16.5l1-.5.5.5-8-8H4z"/><path d="M6 18h.01"/><path d="m2 2 20 20"/></g>"##,
};
pub static USB: Icon = Icon {
    name: "usb",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="10" cy="7" r="1"/><circle cx="4" cy="20" r="1"/><path d="M4.7 19.3 19 5"/><path d="m21 3-3 1 2 2Z"/><path d="M9.26 7.68 5 12l2 5"/><path d="m10 14 5 2 3.5-3.5"/><path d="m18 12 1-1 1 1-1 1Z"/></g>"##,
};
pub static WEBCAM: Icon = Icon {
    name: "webcam",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="10" r="8"/><circle cx="12" cy="10" r="3"/><path d="M7 22h10"/><path d="M12 22v-4"/></g>"##,
};
pub static PENCIL: Icon = Icon {
    name: "pencil",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></g>"##,
};
pub static GEARBOX: Icon = Icon {
    name: "gearbox",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 4v16"/><path d="M12 4v16"/><path d="M19 4v8H5"/></g>"##,
};
pub static APP_WINDOW: Icon = Icon {
    name: "app-window",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18"/><path d="M7 6.5h.01"/></g>"##,
};
pub static BATTERY_CHARGING: Icon = Icon {
    name: "battery-charging",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m11 7-3 5h4l-3 5"/><path d="M14.856 6H16a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.935"/><path d="M22 14v-4"/><path d="M5.14 18H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h2.936"/></g>"##,
};
pub static BELL: Icon = Icon {
    name: "bell",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/></g>"##,
};
pub static CLOCK: Icon = Icon {
    name: "clock",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/></g>"##,
};
pub static FILE: Icon = Icon {
    name: "file",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></g>"##,
};
pub static FORK: Icon = Icon {
    name: "fork",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v6"/><path d="m12 9-6 6v6"/><path d="m12 9 6 6v6"/></g>"##,
};
pub static GAMEPAD: Icon = Icon {
    name: "gamepad-2",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" x2="10" y1="11" y2="11"/><line x1="8" x2="8" y1="9" y2="13"/><line x1="15" x2="15.01" y1="12" y2="12"/><line x1="18" x2="18.01" y1="10" y2="10"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z"/></g>"##,
};
pub static GLOBE: Icon = Icon {
    name: "globe",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></g>"##,
};
pub static KEYBOARD: Icon = Icon {
    name: "keyboard",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8h.01"/><path d="M12 12h.01"/><path d="M14 8h.01"/><path d="M16 12h.01"/><path d="M18 8h.01"/><path d="M6 8h.01"/><path d="M7 16h10"/><path d="M8 12h.01"/><rect width="20" height="16" x="2" y="4" rx="2"/></g>"##,
};
pub static MOON: Icon = Icon {
    name: "moon",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></g>"##,
};
pub static PLAY: Icon = Icon {
    name: "play",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3.5 20 12 6 20.5z"/></g>"##,
};
pub static SQUARE: Icon = Icon {
    name: "square",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="5" y="5" rx="2"/></g>"##,
};
pub static TERMINAL: Icon = Icon {
    name: "terminal",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 17 6-6-6-6"/><path d="M12 19h8"/></g>"##,
};
pub static VOLUME: Icon = Icon {
    name: "volume-2",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/></g>"##,
};
pub static X: Icon = Icon {
    name: "x",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></g>"##,
};
static WHEEL_DARK: Icon = Icon::svg(
    "wheel-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><circle cx="24" cy="24" r="18" stroke-width="5" /> <path d="M22 6h4" stroke="#b59aff" stroke-width="5" stroke-linecap="butt" /> <path fill="#f4f3fc" d="M6 19l17 3 19-3v5l-13 5-3 13h-4l-3-13-13-5z" /> <circle cx="24" cy="25" r="7" stroke="#191a22" fill="#f4f3fc" /> <circle cx="24" cy="25" r="2" fill="#191a22" /></svg>"##,
);
static WHEEL_LIGHT: Icon = Icon::svg(
    "wheel-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><circle cx="24" cy="24" r="18" stroke-width="5" /> <path d="M22 6h4" stroke="#633bce" stroke-width="5" stroke-linecap="butt" /> <path fill="#191c2b" d="M6 19l17 3 19-3v5l-13 5-3 13h-4l-3-13-13-5z" /> <circle cx="24" cy="25" r="7" stroke="#ffffff" fill="#191c2b" /> <circle cx="24" cy="25" r="2" fill="#ffffff" /></svg>"##,
);
static AUDIO_DARK: Icon = Icon::svg(
    "audio-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M7 29v-7a17 17 0 0 1 34 0v7" stroke-width="4" /> <path d="M11 11q13-12 26 0" stroke="#b59aff" stroke-width="5" /> <rect x="5" y="23" width="10" height="17" rx="4" fill="#f4f3fc" /> <rect x="33" y="23" width="10" height="17" rx="4" fill="#f4f3fc" /> <path d="M36 37q-1 6-10 6h-3" stroke-width="2.5" /></svg>"##,
);
static AUDIO_LIGHT: Icon = Icon::svg(
    "audio-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M7 29v-7a17 17 0 0 1 34 0v7" stroke-width="4" /> <path d="M11 11q13-12 26 0" stroke="#633bce" stroke-width="5" /> <rect x="5" y="23" width="10" height="17" rx="4" fill="#191c2b" /> <rect x="33" y="23" width="10" height="17" rx="4" fill="#191c2b" /> <path d="M36 37q-1 6-10 6h-3" stroke-width="2.5" /></svg>"##,
);
static KEYS_DARK: Icon = Icon::svg(
    "keys-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="2" y="11" width="44" height="26" rx="4" fill="#f4f3fc" /> <path d="M7 17h34M7 23h34M7 29h6m22 0h6" stroke="#191a22" stroke-width="3" stroke-dasharray="2 4" stroke-linecap="butt" /> <path d="M17 29h14" stroke="#b59aff" stroke-width="4" /></svg>"##,
);
static KEYS_LIGHT: Icon = Icon::svg(
    "keys-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="2" y="11" width="44" height="26" rx="4" fill="#191c2b" /> <path d="M7 17h34M7 23h34M7 29h6m22 0h6" stroke="#ffffff" stroke-width="3" stroke-dasharray="2 4" stroke-linecap="butt" /> <path d="M17 29h14" stroke="#633bce" stroke-width="4" /></svg>"##,
);
static MICE_DARK: Icon = Icon::svg(
    "mice-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="10" y="3" width="28" height="42" rx="14" fill="#f4f3fc" /> <path d="M24 4v17m-13 0h26" stroke="#191a22" /> <path d="M24 9v6" stroke-width="5" stroke="#b59aff" /></svg>"##,
);
static MICE_LIGHT: Icon = Icon::svg(
    "mice-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="10" y="3" width="28" height="42" rx="14" fill="#191c2b" /> <path d="M24 4v17m-13 0h26" stroke="#ffffff" /> <path d="M24 9v6" stroke-width="5" stroke="#633bce" /></svg>"##,
);
static PAD_DARK: Icon = Icon::svg(
    "pad-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M5 19q2-9 10-8l9 1 9-1q8-1 10 8l3 14c1 6-4 9-8 5l-7-7H17l-7 7c-4 4-9 1-8-5z" fill="#f4f3fc" /> <path d="M10 20h8m-4-4v8" stroke="#191a22" stroke-width="2.5" /> <g stroke="none" fill="#191a22"> <circle cx="34" cy="16" r="1.7" /> <circle cx="38" cy="20" r="1.7" /> <circle cx="30" cy="20" r="1.7" /> <circle cx="34" cy="24" r="1.7" /> </g> <circle cx="19" cy="29" r="4" fill="#b59aff" stroke="#191a22" stroke-width="1.5"/><circle cx="29" cy="29" r="4" fill="#b59aff" stroke="#191a22" stroke-width="1.5"/></svg>"##,
);
static PAD_LIGHT: Icon = Icon::svg(
    "pad-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M5 19q2-9 10-8l9 1 9-1q8-1 10 8l3 14c1 6-4 9-8 5l-7-7H17l-7 7c-4 4-9 1-8-5z" fill="#191c2b" /> <path d="M10 20h8m-4-4v8" stroke="#ffffff" stroke-width="2.5" /> <g stroke="none" fill="#ffffff"> <circle cx="34" cy="16" r="1.7" /> <circle cx="38" cy="20" r="1.7" /> <circle cx="30" cy="20" r="1.7" /> <circle cx="34" cy="24" r="1.7" /> </g> <circle cx="19" cy="29" r="4" fill="#633bce" stroke="#ffffff" stroke-width="1.5"/><circle cx="29" cy="29" r="4" fill="#633bce" stroke="#ffffff" stroke-width="1.5"/></svg>"##,
);
static PEDALS_DARK: Icon = Icon::svg(
    "pedals-dark",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#f4f3fc" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M6 36h36l2 5H4zM11 35l1-12m12 12 1-12m11 12 2-12" fill="#f4f3fc" stroke-width="3" /><g transform="translate(6 12) skewX(-5)"><rect x="1" width="10" height="17" rx="2.5" fill="#f4f3fc" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#191a22" stroke-width="1.5"/></g><g transform="translate(19 12) skewX(-5)"><rect x="1" width="10" height="17" rx="2.5" fill="#f4f3fc" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#191a22" stroke-width="1.5"/></g><g transform="translate(32 5) skewX(-5)"><rect x="1" width="10" height="24" rx="2.5" fill="#b59aff" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#191a22" stroke-width="1.5"/></g></svg>"##,
);
static PEDALS_LIGHT: Icon = Icon::svg(
    "pedals-light",
    r##"<svg viewBox="0 0 48 48" fill="none" stroke="#191c2b" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M6 36h36l2 5H4zM11 35l1-12m12 12 1-12m11 12 2-12" fill="#191c2b" stroke-width="3" /><g transform="translate(6 12) skewX(-5)"><rect x="1" width="10" height="17" rx="2.5" fill="#191c2b" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#ffffff" stroke-width="1.5"/></g><g transform="translate(19 12) skewX(-5)"><rect x="1" width="10" height="17" rx="2.5" fill="#191c2b" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#ffffff" stroke-width="1.5"/></g><g transform="translate(32 5) skewX(-5)"><rect x="1" width="10" height="24" rx="2.5" fill="#633bce" stroke="none"/><path d="M4 5h4M4 9h4M4 13h4" stroke="#ffffff" stroke-width="1.5"/></g></svg>"##,
);
/// The mark without its tile, for the header.
pub static MARK_WHITE: Icon = Icon::svg("mark-white", include_str!("../../data/mark-white.svg"));
pub static MARK: Icon = Icon::svg("mark", include_str!("../../data/plugover.svg"));

/// The picture of a kind of device.
pub fn device(kind: Kind, dark: bool) -> &'static Icon {
    let (on_dark, on_light) = match kind {
        Kind::Wheel => (&WHEEL_DARK, &WHEEL_LIGHT),
        Kind::Pedals => (&PEDALS_DARK, &PEDALS_LIGHT),
        Kind::Gamepad => (&PAD_DARK, &PAD_LIGHT),
        Kind::Audio => (&AUDIO_DARK, &AUDIO_LIGHT),
        Kind::Keyboard => (&KEYS_DARK, &KEYS_LIGHT),
        Kind::Mouse => (&MICE_DARK, &MICE_LIGHT),
        Kind::Shifter => return &GEARBOX,
        Kind::Joystick => return &JOYSTICK,
        Kind::Camera => return &WEBCAM,
        Kind::Bluetooth => return &BLUETOOTH,
        Kind::Other => return &USB,
    };
    if dark { on_dark } else { on_light }
}

// The marks of streaming apps, each its own project's.
pub static MONITOR_PLAY: Icon = Icon {
    name: "monitor-play",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.033 9.44a.647.647 0 0 1 0 1.12l-4.065 2.352a.645.645 0 0 1-.968-.56V7.648a.645.645 0 0 1 .967-.56z"/><path d="M12 17v4"/><path d="M8 21h8"/><rect x="2" y="3" width="20" height="14" rx="2"/></g>"##,
};
pub static SQUARE_ROUND_CORNER: Icon = Icon {
    name: "square-round-corner",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 11a8 8 0 0 0-8-8"/><path d="M21 16v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3"/></g>"##,
};
/// https://github.com/LizardByte/Sunshine
pub static SUNSHINE: Icon = Icon {
    name: "sunshine",
    view: 256.0,
    body: r##"<path fill="#FDD107" d="M118.7688675,20.7120476c0,0-63.8333359,26-74.3333359,83.8333282s37.1666718,91.5,86.3333282,75.3333282 s70.3333435-51,81.8333435-86.9999924c0,0-9.3333435,100.4999924-96.1666718,115.4999924s-118.1666641-50-82.1666641-119.8333282 C44.2688675,67.0453796,80.5188675,29.6287155,118.7688675,20.7120476z"/><path fill="#F89A1C" d="M118.7688675,20.7120476c0,0-41.125,3.6666679-83.25,61.0416679s-28.125,139.125,34.25,149.375 s115.8749924-44.875,133.5-82.375s15.1666718-61.4583282,9.75-77.8749924c0,0,0.6666718,36.4166641-13.3333282,59.6666641 s-29.75,46.3333282-65.0833282,62.1666718s-74.1666718,13.75-95.4166718-19.25s-5.9166641-76.0833359-0.2916641-85.3333359 S72.3938675,33.7953796,118.7688675,20.7120476z"/><path fill="#EF3E23" d="M73.0188675,39.6287155c0,0,38.125-28.125,76.8749924-28.125s63,28.25,68.5,52.25s6,54.125-11.5,87.6249924 s-37.375,56-79.1249924,76.125s-84.625,2.75-84.625,2.75s25.9769745,25.8750153,71.0509872,16.5 c45.0740051-9.375,82.2406769-40.875,98.4073486-69.5s28.7916565-57.3749924,27.6666565-92.2499924s-23.75-54.5-31.25-60.25 s-23.1875-17.8125-58.1875-16.5625S86.4563675,29.8162155,73.0188675,39.6287155z"/><path fill="#F26222" d="M73.0188675,39.6287155c0,0,35-32.8125,82.4374924-32.8125s69.1875,24.8125,78.875,44.6875 s21.8125,70-12.1875,122.9999924s-74.625,67.375-93.625,71.625s-42.4311447,4.269165-59.1114044-1.2299957 c0,0,35.1947479,8.3966675,66.7780762-7.4366608s51.6666718-32.1666718,74.0833282-68.8333435 s25.9166718-72.7499924,22.1666718-93.9166565s-12.1666718-42.4166718-36.5-56.3333359s-56.7291718-10.531251-74.4791641-4.531251 S91.9876175,26.4099655,73.0188675,39.6287155z"/>"##,
};
/// https://github.com/punktfunk/punktfunk
pub static PUNKTFUNK: Icon = Icon {
    name: "punktfunk",
    view: 1000.0,
    body: r##"<rect x="0" y="0" width="1000" height="1000" rx="180" ry="180" fill="#1c1530"/><path d="M403.037,791.672c107.586,0 194.41,-86.824 194.41,-194.41c0,-107.586 -86.824,-194.41 -194.41,-194.41c-107.586,0 -194.41,86.824 -194.41,194.41c0,107.586 86.824,194.41 194.41,194.41Z" fill="#a79ff8"/><path d="M735.276,540.321c76.075,-76.075 76.075,-198.862 0,-274.937c-76.075,-76.075 -198.862,-76.075 -274.937,0c-76.075,76.075 -76.075,198.862 0,274.937c76.075,76.075 198.862,76.075 274.937,0Z" fill="#6c5bf3"/><path d="M647.84,590.737c-64.853,17.403 -136.871,0.597 -187.885,-50.416c-51.013,-51.013 -67.819,-123.032 -50.416,-187.885c64.853,-17.403 136.871,-0.597 187.885,50.416c51.013,51.013 67.819,123.032 50.416,187.885Z" fill="#d2c9fb"/>"##,
};

/// https://store.steampowered.com
pub static STEAM: Icon = Icon {
    name: "steam",
    view: 259.0,
    body: r##"<path fill="currentColor" d="M127.778579,0 C60.4203546,0 5.24030561,52.412282 0,119.013983 L68.7236558,147.68805 C74.5451924,143.665561 81.5845466,141.322185 89.1497766,141.322185 C89.8324924,141.322185 90.5059824,141.340637 91.1702465,141.377541 L121.735621,96.668877 L121.735621,96.0415165 C121.735621,69.1388208 143.425688,47.2457835 170.088511,47.2457835 C196.751333,47.2457835 218.441401,69.1388208 218.441401,96.0415165 C218.441401,122.944212 196.751333,144.846475 170.088511,144.846475 C169.719475,144.846475 169.359666,144.83725 168.99063,144.828024 L125.398299,176.205276 C125.425977,176.786507 125.444428,177.367738 125.444428,177.939743 C125.444428,198.144443 109.160732,214.575753 89.1497766,214.575753 C71.5836817,214.575753 56.8868387,201.917832 53.5655182,185.163615 L4.40997549,164.654462 C19.6326942,218.967277 69.0834655,258.786219 127.778579,258.786219 C198.596511,258.786219 256,200.847629 256,129.393109 C256,57.9293643 198.596511,0 127.778579,0 Z M80.3519677,196.332478 L64.6033732,189.763644 C67.389592,195.63131 72.2239585,200.539484 78.6359521,203.233444 C92.4932392,209.064206 108.472481,202.430791 114.247888,188.435116 C117.043333,181.663313 117.061785,174.190342 114.294018,167.400086 C111.526251,160.609831 106.295171,155.31417 99.5879487,152.491048 C92.9176301,149.695603 85.7767911,149.797088 79.5031858,152.186594 L95.777656,158.976849 C105.999942,163.276114 110.834309,175.122157 106.571948,185.436702 C102.318812,195.751247 90.574254,200.631743 80.3519677,196.332478 Z M202.30901,96.0424391 C202.30901,78.1165345 187.85204,63.5211763 170.092201,63.5211763 C152.323137,63.5211763 137.866167,78.1165345 137.866167,96.0424391 C137.866167,113.968344 152.323137,128.554476 170.092201,128.554476 C187.85204,128.554476 202.30901,113.968344 202.30901,96.0424391 Z M145.938821,95.9870838 C145.938821,82.4988323 156.779242,71.5661525 170.138331,71.5661525 C183.506646,71.5661525 194.347066,82.4988323 194.347066,95.9870838 C194.347066,109.475335 183.506646,120.408015 170.138331,120.408015 C156.779242,120.408015 145.938821,109.475335 145.938821,95.9870838 Z"/>"##,
};
pub fn app(id: &str) -> &'static Icon {
    match id {
        "sunshine" => &SUNSHINE,
        "punktfunk" => &PUNKTFUNK,
        id if id.starts_with("steam") => &STEAM,
        _ => &MONITOR_PLAY,
    }
}
