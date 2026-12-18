//! The hub's icons: SVG paths in a 24 × 24 box, drawn as lines (as the design's).

pub const HOME: &str = "M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z";
pub const PROJECTS: &str = "M4.5 3h4a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 8.5 10h-4A1.5 1.5 0 0 1 3 8.5v-4A1.5 1.5 0 0 1 4.5 3z M15.5 3h4A1.5 1.5 0 0 1 21 4.5v4a1.5 1.5 0 0 1-1.5 1.5h-4A1.5 1.5 0 0 1 14 8.5v-4A1.5 1.5 0 0 1 15.5 3z M4.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4A1.5 1.5 0 0 1 8.5 21h-4A1.5 1.5 0 0 1 3 19.5v-4A1.5 1.5 0 0 1 4.5 14z M15.5 14h4a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1-1.5 1.5h-4a1.5 1.5 0 0 1-1.5-1.5v-4a1.5 1.5 0 0 1 1.5-1.5z";
pub const PRACTICE: &str = "M4 20c4-1 6-5 9-9l4-4a2.1 2.1 0 0 0-3-3l-4 4c-4 3-8 5-9 9z M13 7l4 4";
pub const RESOURCES: &str = "M21 8l-9-5-9 5 9 5z M3 8v8l9 5 9-5V8 M12 13v8";
pub const LIBRARY: &str = "M4 4h4v16H4z M10 4h4v16h-4z M16.5 4.8l3.8-1 3.2 15.4-3.8 1z";
pub const LEARN: &str =
    "M2 5h7a3 3 0 0 1 3 3v12a2 2 0 0 0-2-2H2z M22 5h-7a3 3 0 0 0-3 3v12a2 2 0 0 1 2-2h8z";
pub const PROGRESS: &str = "M4 20V10 M10 20V4 M16 20v-7 M22 20H2";
pub const COMMUNITY: &str = "M5.5 8a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0 M2.5 20a6.5 6.5 0 0 1 13 0 M16 4.5a3.5 3.5 0 0 1 0 7 M18 14.5a6.5 6.5 0 0 1 3.5 5.5";
pub const GEAR: &str = "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0";
pub const BELL: &str = "M6 9a6 6 0 0 1 12 0c0 6 2.5 7.5 2.5 7.5h-17S6 15 6 9z M10 20a2 2 0 0 0 4 0";
pub const MORE: &str = "M4 12h.01 M12 12h.01 M20 12h.01";
pub const SEARCH: &str = "M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0 M20 20l-3.5-3.5";
pub const FILTER: &str = "M3 5h18l-7 8v6l-4 2v-8z";
pub const CLOSE: &str = "M6 6l12 12 M18 6L6 18";
pub const BACK: &str = "M15 5l-7 7 7 7";
pub const NEXT: &str = "M9 5l7 7-7 7";
pub const TRASH: &str = "M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13";
pub const PLAY: &str = "M7 4l13 8-13 8z";
pub const PAUSE: &str = "M6 4h4v16H6z M14 4h4v16h-4z";
pub const CHEER: &str = "M12 2.5l2.3 6.2 6.2 2.3-6.2 2.3L12 19.5l-2.3-6.2L3.5 11l6.2-2.3z M19 17l.8 2.2 2.2.8-2.2.8L19 23l-.8-2.2-2.2-.8 2.2-.8z";
pub const NOTE: &str = "M20 12a8 8 0 0 1-11.6 7.1L4 20l1-4.2A8 8 0 1 1 20 12z";
pub const SAVE: &str = "M6 3h12v18l-6-4.5L6 21z";
pub const PLAYBOOK: &str = "M4 4h12a4 4 0 0 1 4 4v12H8a4 4 0 0 1-4-4z M8 9h8 M8 13h5";
pub const PLUS: &str = "M12 5v14 M5 12h14";
pub const CHECK: &str = "M5 12.5l4.5 4.5L19 7";
pub const UPDATE: &str = "M20 11a8 8 0 1 0-2.3 5.7 M20 4v7h-7";
pub const FOLLOW: &str = "M5 8a4 4 0 1 0 8 0a4 4 0 1 0-8 0 M2 21a7 7 0 0 1 14 0 M19 8v6 M16 11h6";
