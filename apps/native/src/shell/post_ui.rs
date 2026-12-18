//! File › Post to the community… (S24-T05): the window that posts the drawing to the
//! krayumi.com gallery (`crate::community_post`). A title, a few words, the brushes it was
//! drawn with (untick any to leave it off), its palette, and whether others may download it
//! (off unless ticked). The app must be linked to an account (Settings › Account); the post
//! shows that account's name. Made in the design's language as the app's other windows are.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krayumi_gpu::Quad;
use krayumi_ui::ui::{Frame, Kind, Rect};

use crate::community;
use crate::community_post::{self as cp, Brush, Outcome, Post, Sending};
use crate::shell::kit::{self, subtle};
use crate::state::State;

/// The window's size, and once it's posted.
const SIZE: (f32, f32) = (620.0, 820.0);
const DONE_SIZE: (f32, f32) = (560.0, 300.0);
const NAME: &str = "dialog/post";
/// Brushes listed in the window (each can be unticked); the rest of a long list stay off.
pub const BRUSHES_SHOWN: usize = 12;

/// The window's state (in [`State::post`]).
#[derive(Debug, Clone, Default)]
pub struct PostUi {
    pub open: bool,
    was: bool,
    pub title: String,
    pub words: String,
    /// others may download the picture (off unless ticked)
    pub downloadable: bool,
    /// the drawing as it was when the window opened: (w, h, straight RGBA)
    pub picture: Option<Arc<(u32, u32, Vec<u8>)>>,
    pub palette: Vec<String>,
    /// each brush, its name, and whether it's listed
    pub brushes: Vec<(Brush, String, bool)>,
    pub sending: Option<Sending>,
    pub outcome: Option<Outcome>,
    /// how posts are sent: the network (None), or a check's stand-in
    pub send_with: Option<cp::SendWith>,
    /// where Post was at the last pass
    pub post_at: Rect,
    /// an animation: its frames (posted as an animation, not a picture)
    pub moving: Option<cp::Moving>,
    /// its frames being written out to be read (the export's settings, put back after)
    pub collecting: Option<Collecting>,
}

/// An animation's frames being gathered: where the export writes them, and the export
/// window's settings as they were.
#[derive(Debug, Clone)]
pub struct Collecting {
    pub dir: std::path::PathBuf,
    pub saved: Box<crate::shell::engine::export::ExportUi>,
}

impl PostUi {
    /// Opens the window (a fresh form, titled after the project, after a post went up).
    pub fn show(&mut self, project: &str) {
        if matches!(self.outcome, Some(Outcome::Posted { .. })) || self.title.is_empty() {
            self.title = project.chars().take(cp::MAX_TITLE).collect();
            self.words.clear();
            self.downloadable = false;
            self.outcome = None;
        }
        self.open = true;
    }

    /// The post as it goes (the picture made into a PNG on the sending thread).
    fn post(&self) -> Post {
        Post {
            title: self.title.trim().to_string(),
            description: self.words.trim().to_string(),
            palette: self.palette.clone(),
            brushes: self
                .brushes
                .iter()
                .take(BRUSHES_SHOWN)
                .filter(|b| b.2)
                .map(|b| b.0.clone())
                .collect(),
            downloadable: self.downloadable,
            png: String::new(),
        }
    }
}

/// The network's send, with the picture made into the PNG it takes first (off the window's
/// thread: a big picture takes a moment).
fn send_with_picture(
    pic: Arc<(u32, u32, Vec<u8>)>,
    how: cp::SendWith,
) -> impl FnOnce(&str, &str, &Post) -> Outcome + Send + 'static {
    move |site: &str, token: &str, p: &Post| {
        let Some(png) = cp::picture_png(&pic.2, pic.0, pic.1) else {
            return Outcome::Refused("This drawing is too big to post, even made smaller.".into());
        };
        let mut p = p.clone();
        p.png = cp::data_url(&png);
        how(site, token, &p)
    }
}

/// The window, while it's open (drawn over everything, with the app's other windows).
pub fn window(f: &mut Frame, win: Rect, s: &mut State) {
    if let Some(o) = s.post.sending.as_ref().and_then(Sending::outcome) {
        s.post.sending = None;
        if o == Outcome::Unlinked {
            s.account.linked = false;
        }
        s.post.outcome = Some(o);
    } else if s.post.sending.is_some() {
        f.again_at(Instant::now() + Duration::from_millis(150));
    }
    let linked = s.account.linked || community::load_account().is_some();
    let mut open = s.post.open;
    let mut was = s.post.was;
    let p = &mut s.post;
    let mut send = false;
    let mut done = false;
    let mut to_account = false;
    let mut see: Option<String> = None;
    let size = if matches!(p.outcome, Some(Outcome::Posted { .. })) {
        DONE_SIZE
    } else {
        SIZE
    };
    let ready = Post::ready(&p.title, &p.words);
    kit::modal(
        f,
        NAME,
        &mut open,
        &mut was,
        win,
        size,
        "Post to the community",
        |f| {
            let t = f.theme();
            if let Some(Outcome::Posted { url }) = &p.outcome {
                f.alloc(0.0, 4.0);
                kit::text(f, "Posted! It's in the gallery now.", 17.0, t.ink, 700);
                kit::text(
                    f,
                    "It shows your name. You can delete it, or change whether people may download it, in My shared drawings on krayumi.com.",
                    13.0,
                    subtle(),
                    500,
                );
                f.alloc(0.0, 8.0);
                if kit::button(
                    f,
                    "dialog/post/see",
                    "See it on krayumi.com",
                    Kind::Primary,
                    true,
                ) {
                    see = Some(url.clone());
                }
                done = kit::button(f, "dialog/post/done", "Done", Kind::Secondary, true);
                return;
            }
            if !linked {
                kit::text(
                    f,
                    "Posting needs your krayumi.com account. Link this app to it in Settings › Account, then come back here.",
                    14.0,
                    subtle(),
                    500,
                );
                f.alloc(0.0, 8.0);
                to_account = kit::button(
                    f,
                    "dialog/post/link",
                    "Link my account…",
                    Kind::Primary,
                    true,
                );
                done = kit::button(f, "dialog/post/cancel", "Cancel", Kind::Secondary, true);
                return;
            }
            kit::text(
                f,
                "Share this drawing in the krayumi.com gallery, under your account's name.",
                14.0,
                subtle(),
                500,
            );
            let w = f.remaining().w;
            kit::text(f, "Title", 13.0, t.ink, 700);
            f.text_field("dialog/post/title", &mut p.title, "Give it a name", w);
            kit::text(f, "About it (optional)", 13.0, t.ink, 700);
            f.text_area(
                "dialog/post/words",
                &mut p.words,
                "What you drew, how, what you tried",
                w,
                96.0,
            );
            // the palette, as the post shows it
            if !p.palette.is_empty() {
                kit::text(f, "Its colours", 13.0, t.ink, 700);
                let row = f.alloc(w, 28.0);
                for (i, hex) in p.palette.iter().enumerate() {
                    let c = colour(hex);
                    let x = row.x + i as f32 * 34.0;
                    f.put(Quad::rect(x, row.y, 28.0, 28.0, c).radius(8.0));
                }
            }
            if !p.brushes.is_empty() {
                kit::text(f, "Brushes to list", 13.0, t.ink, 700);
                for (i, (_, name, on)) in p.brushes.iter_mut().take(BRUSHES_SHOWN).enumerate() {
                    f.toggle(&format!("dialog/post/brush/{i}"), name, on);
                }
                if p.brushes.len() > BRUSHES_SHOWN {
                    kit::text(
                        f,
                        &format!("({} more not listed)", p.brushes.len() - BRUSHES_SHOWN),
                        12.0,
                        subtle(),
                        500,
                    );
                }
            }
            f.toggle(
                "dialog/post/download",
                "Let people download this picture",
                &mut p.downloadable,
            );
            kit::text(
                f,
                "Posts are public. Only drawings you made yourself: no traced, pasted or AI-made pictures.",
                12.0,
                subtle(),
                500,
            );
            match &p.outcome {
                Some(Outcome::Refused(why)) => kit::text(f, why, 13.0, t.coral, 600),
                Some(Outcome::Offline) => kit::text(
                    f,
                    "Krayumi couldn't reach krayumi.com. Check your connection and try again.",
                    13.0,
                    t.coral,
                    600,
                ),
                Some(Outcome::Unlinked) => kit::text(
                    f,
                    "This app isn't linked any more. Link it again in Settings › Account.",
                    13.0,
                    t.coral,
                    600,
                ),
                _ => {}
            }
            let row = f.alloc(0.0, 44.0);
            let sending = p.sending.is_some();
            let text = if sending { "Posting…" } else { "Post" };
            let pw = kit::pill_width(f, text);
            let cw = kit::pill_width(f, "Cancel");
            let pr = Rect::new(row.right() - pw, row.y, pw, 44.0);
            let cr = Rect::new(pr.x - 10.0 - cw, row.y, cw, 44.0);
            p.post_at = pr;
            if kit::pill(
                f,
                "dialog/post/cancel",
                cr,
                "Cancel",
                Kind::Secondary,
                !sending,
            ) {
                done = true;
            }
            let ok = ready.is_ok() && !sending && p.picture.is_some();
            if kit::pill(f, "dialog/post/send", pr, text, Kind::Primary, ok) {
                send = true;
            }
            if let Err(why) = ready {
                let l = f.lay_out(
                    why,
                    &krayumi_ui::text::Style::body(12.0, subtle()).weight(500),
                    None,
                );
                f.put_text(&l, row.x, row.y + (row.h - l.height) / 2.0);
            }
        },
    );
    if send
        && s.post.collecting.is_none()
        && let Some(m) = s.post.moving.clone()
        && let Some(acct) = community::load_account()
    {
        // an animation: its frames, on a thread of its own
        let post = s.post.post();
        s.post.outcome = None;
        s.post.sending = Some(Sending::start_with(
            community::site(),
            acct.token,
            post,
            Box::new(move |site: &str, token: &str, p: &Post| cp::send_moving(site, token, p, &m)),
        ));
        f.unfocus();
    } else if send
        && let (Some(acct), Some(pic)) = (community::load_account(), s.post.picture.clone())
    {
        let how = s.post.send_with.unwrap_or(cp::send);
        let post = s.post.post();
        s.post.outcome = None;
        s.post.sending = Some(start(community::site(), acct.token, post, pic, how));
        f.unfocus();
    }
    if let Some(url) = see {
        crate::shell::account_ui::open_in_browser(&url);
    }
    if to_account {
        done = true;
        s.dialogs.settings.open = true;
        s.dialogs.settings.section = crate::shell::account_ui::section_index();
    }
    if done {
        open = false;
        was = false;
        f.close();
    }
    s.post.open = open;
    s.post.was = was;
}

/// Sends on a thread of its own: the PNG made there, then `how`.
fn start(
    site: String,
    token: String,
    post: Post,
    pic: Arc<(u32, u32, Vec<u8>)>,
    how: cp::SendWith,
) -> Sending {
    Sending::start_with(site, token, post, Box::new(send_with_picture(pic, how)))
}

/// `#rrggbb` as the renderer's colour.
fn colour(hex: &str) -> [f32; 4] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [
        ((n >> 16) & 255) as f32 / 255.0,
        ((n >> 8) & 255) as f32 / 255.0,
        (n & 255) as f32 / 255.0,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posted(_: &str, token: &str, p: &Post) -> Outcome {
        assert_eq!(token, "t");
        assert_eq!(p.title, "Harbour");
        assert!(
            p.png.starts_with("data:image/png;base64,"),
            "the picture went"
        );
        assert_eq!(p.brushes.len(), 1, "the unticked brush stayed off");
        assert!(!p.downloadable, "downloads off unless ticked");
        Outcome::Posted {
            url: "https://krayumi.com/community/p/1".into(),
        }
    }

    #[test]
    fn a_fresh_form_titled_after_the_project_downloads_off() {
        let mut p = PostUi::default();
        p.show("Harbour at dusk");
        assert_eq!(p.title, "Harbour at dusk");
        assert!(!p.downloadable);
        p.title = "Mine".into();
        p.show("Other");
        assert_eq!(p.title, "Mine", "an unposted form keeps what was typed");
        p.outcome = Some(Outcome::Posted { url: String::new() });
        p.show("Next");
        assert_eq!(p.title, "Next");
        assert!(p.outcome.is_none());
    }

    #[test]
    fn what_goes_with_the_picture_made_on_the_thread() {
        let mut p = PostUi::default();
        p.show("Harbour");
        p.brushes = vec![
            (
                Brush {
                    id: "a".into(),
                    pack: None,
                },
                "A".into(),
                true,
            ),
            (
                Brush {
                    id: "b".into(),
                    pack: None,
                },
                "B".into(),
                false,
            ),
        ];
        let pic = Arc::new((2, 2, vec![0u8; 16]));
        let sending = start("s".into(), "t".into(), p.post(), pic, posted);
        let mut out = None;
        for _ in 0..200 {
            out = sending.outcome();
            if out.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            out,
            Some(Outcome::Posted {
                url: "https://krayumi.com/community/p/1".into()
            })
        );
        assert_eq!(colour("#ff0000"), [1.0, 0.0, 0.0, 1.0]);
    }
}
