//! The promise that your work is yours (S15-T19): a project worked on alone never goes
//! online. Every workspace is built and used with the engine running, for a while, and the
//! things that could go online by themselves are shown to stay put: the update check (off
//! in Settings here), the community brushes' sync (no account linked), the phone helper
//! (not turned on).
//!
//! On its own this test only sees what the app does through its own code. CI runs it
//! under `strace` as well (`tools/offline/check.sh`): any connection to a network address,
//! however it's made, fails it.

use std::time::{Duration, Instant};

use krayumi_gpu::NoAtlas;
use krayumi_ui::ui::Ui;

use crate::shell::build;
use crate::shell::engine::Engine;
use crate::state::{State, Workspace};

const W: f32 = 1440.0;
const H: f32 = 900.0;

#[test]
fn a_solo_session_never_goes_online() {
    for ws in Workspace::ALL {
        let mut s = State::demo();
        s.workspace = ws;
        s.settings.check_updates = false;
        let mut e = Engine::new(320, 180);
        let mut ui = Ui::new(1.0);
        ui.text.wait_for_fonts();
        let start = Instant::now();
        for i in 0..24u64 {
            let mut atlas = NoAtlas;
            ui.pass(&mut atlas, W, H, |f| {
                build(f, &mut s, W, H);
            });
            for a in std::mem::take(&mut s.actions) {
                e.apply(&mut s, &a);
            }
            // (time going on: half a second a pass, as the app's timers see it)
            e.tick(&mut s, start + Duration::from_millis(500 * i));
        }
    }
    // the update check: off in Settings, it never looks, even when it's due
    let mut u = crate::update::Updater::start_with(
        "http://192.0.2.1/latest.json".into(),
        String::new(),
        || None,
    );
    u.make_due();
    u.tick(false, "");
    assert!(!u.waiting(), "the update check looked while turned off");
    // no account linked: nothing to sync; the phone helper isn't on
    assert!(crate::community::load_account().is_none());
    assert!(!crate::shell::phone_ui::running());
}
