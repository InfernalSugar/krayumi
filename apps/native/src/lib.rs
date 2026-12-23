//! Krayumi, native: the shell and its state, as a library (the binary, `krayumi`,
//! and tests use it).

pub mod a11y;
pub mod ai;
pub mod applog;
pub mod badges;
pub mod bug_report;
pub mod challenges;
pub mod cloud_saves;
pub mod community;
pub mod community_post;
pub mod courses;
pub mod crash;
pub mod devices;
/// The debugging tool: local builds only (`--features devtools`)
#[cfg(feature = "devtools")]
pub mod devtools;
pub mod drawn_together;
pub mod hub_packs;
pub mod looks;
pub mod packs;
pub mod paths;
pub mod perfcheck;
pub mod phone;
pub mod plugins;
pub mod priority;
pub mod profile;
pub mod prompts;
pub mod room;
pub mod rooms;
pub mod screen_pick;
pub mod scripts;
pub mod settings;
pub mod settings_sync;
pub mod share_links;
pub mod shell;
pub mod state;
pub mod subscription;
pub mod subscription_brushes;
pub mod subscription_packs;
pub mod sysmem;
pub mod titles;
pub mod update;
pub mod voice;
pub mod xp;
