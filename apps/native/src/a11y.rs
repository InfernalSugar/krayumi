//! Assistive technology (S14-T16): the interface's accessibility tree (the toolkit's nodes,
//! `krayumi_ui::a11y`) handed to the system through AccessKit, so screen readers (Orca,
//! NVDA, Narrator), switch access and voice control can see and use the app: on Linux over
//! AT-SPI, on Windows through UI Automation. What they ask (press, focus, set a slider) comes
//! back as the toolkit's requests.
//!
//! The tree is only built while something is listening: the adapters say when.

use std::sync::{Arc, Mutex};

use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Node,
    NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use krayumi_ui::a11y::{Node as UiNode, Request, Role as UiRole};

/// The window's node.
const ROOT: NodeId = NodeId(0);

/// A toolkit node's id as AccessKit's (never the root's).
fn nid(id: u64) -> NodeId {
    NodeId(if id == 0 { 1 } else { id })
}

fn role(r: UiRole) -> Role {
    match r {
        UiRole::Button => Role::Button,
        UiRole::Switch => Role::Switch,
        UiRole::Slider => Role::Slider,
        UiRole::Tab => Role::Tab,
        UiRole::TextInput => Role::TextInput,
        UiRole::MenuItem => Role::MenuItem,
        UiRole::ListItem => Role::ListItem,
        UiRole::Heading => Role::Heading,
        UiRole::Image => Role::Image,
        UiRole::Canvas => Role::Canvas,
        UiRole::Generic => Role::Button,
    }
}

/// The whole tree: the window, and each node drawn (in order; a node drawn twice in a pass
/// counts once). `scale`: logical → window pixels.
pub fn tree(nodes: &[UiNode], focus: Option<u64>, scale: f32, title: &str) -> TreeUpdate {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(NodeId, Node)> = Vec::with_capacity(nodes.len() + 1);
    let mut children = Vec::with_capacity(nodes.len());
    let k = scale as f64;
    for n in nodes {
        if n.rect.w <= 0.0 || n.rect.h <= 0.0 || !seen.insert(n.id) {
            continue;
        }
        let mut a = Node::new(role(n.role));
        if !n.name.is_empty() {
            a.set_label(n.name.as_str());
        }
        if let Some(v) = &n.value {
            a.set_value(v.as_str());
        }
        a.set_bounds(Rect {
            x0: n.rect.x as f64 * k,
            y0: n.rect.y as f64 * k,
            x1: (n.rect.x + n.rect.w) as f64 * k,
            y1: (n.rect.y + n.rect.h) as f64 * k,
        });
        if let Some(t) = n.toggled {
            a.set_toggled(if t { Toggled::True } else { Toggled::False });
        }
        if let Some(sel) = n.selected {
            a.set_selected(sel);
        }
        if let Some([v, lo, hi]) = n.range {
            a.set_numeric_value(v as f64);
            a.set_min_numeric_value(lo as f64);
            a.set_max_numeric_value(hi as f64);
            a.set_numeric_value_step(((hi - lo) / 20.0).abs() as f64);
            a.add_action(Action::Increment);
            a.add_action(Action::Decrement);
            a.add_action(Action::SetValue);
        }
        if n.disabled {
            a.set_disabled();
        } else if n.role.interactive() {
            a.add_action(Action::Click);
        }
        if n.focusable {
            a.add_action(Action::Focus);
        }
        children.push(nid(n.id));
        out.push((nid(n.id), a));
    }
    let mut root = Node::new(Role::Window);
    root.set_label(title);
    root.set_children(children);
    out.insert(0, (ROOT, root));
    let focus = focus
        .map(nid)
        .filter(|f| out.iter().any(|(i, _)| i == f))
        .unwrap_or(ROOT);
    let mut info = TreeInfo::new(ROOT);
    info.toolkit_name = Some("Krayumi".into());
    info.toolkit_version = Some(env!("CARGO_PKG_VERSION").into());
    TreeUpdate {
        nodes: out,
        tree: Some(info),
        tree_id: TreeId::ROOT,
        focus,
    }
}

/// An AccessKit request as the toolkit's.
pub fn request_of(r: &ActionRequest) -> Option<(u64, Request)> {
    let id = r.target_node.0;
    let q = match (r.action, &r.data) {
        (Action::Click, _) => Request::Click,
        (Action::Focus, _) => Request::Focus,
        (Action::Increment, _) => Request::Increment,
        (Action::Decrement, _) => Request::Decrement,
        (Action::SetValue, Some(ActionData::NumericValue(v))) => Request::SetValue(*v as f32),
        (Action::SetValue, Some(ActionData::Value(v))) => Request::SetValue(v.trim().parse().ok()?),
        _ => return None,
    };
    Some((id, q))
}

/// What the adapter's threads and the window share: the requests come in, and whether a
/// full tree is wanted.
#[derive(Default)]
struct Shared {
    requests: Vec<(u64, Request)>,
    active: bool,
    /// the whole tree is to go out (assistive technology just started listening)
    fresh: bool,
    /// wakes the window (it may be waiting for input: what's asked must come now)
    waker: Option<krayumi_window::Waker>,
}

impl Shared {
    fn wake(&self) {
        if let Some(w) = &self.waker {
            w.wake();
        }
    }
}

#[derive(Clone)]
struct Handlers(Arc<Mutex<Shared>>);

impl ActivationHandler for Handlers {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        // (the next update sends the whole tree)
        if let Ok(mut s) = self.0.lock() {
            s.active = true;
            s.fresh = true;
            s.wake();
        }
        None
    }
}

impl ActionHandler for Handlers {
    fn do_action(&mut self, request: ActionRequest) {
        if let (Some(r), Ok(mut s)) = (request_of(&request), self.0.lock()) {
            s.requests.push(r);
            s.wake();
        }
    }
}

impl DeactivationHandler for Handlers {
    fn deactivate_accessibility(&mut self) {
        if let Ok(mut s) = self.0.lock() {
            s.active = false;
        }
    }
}

#[cfg(windows)]
thread_local! {
    /// The Windows adapter: made on the window's thread before it shows.
    static WINDOWS: std::cell::RefCell<Option<accesskit_windows::SubclassingAdapter>> =
        const { std::cell::RefCell::new(None) };
}

/// The app's link to assistive technology.
pub struct A11y {
    shared: Arc<Mutex<Shared>>,
    #[cfg(target_os = "linux")]
    adapter: accesskit_unix::Adapter,
}

impl Default for A11y {
    fn default() -> Self {
        A11y::new()
    }
}

impl A11y {
    /// Ready for the window about to open (on Windows: call before it's created, so the
    /// adapter is attached as it's made).
    pub fn new() -> A11y {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let h = Handlers(shared.clone());
        #[cfg(windows)]
        {
            let h = h.clone();
            krayumi_window::before_show(Box::new(move |hwnd: isize| {
                let hwnd = accesskit_windows::HWND(hwnd as *mut core::ffi::c_void);
                let a = accesskit_windows::SubclassingAdapter::new(hwnd, h.clone(), h);
                WINDOWS.with(|w| *w.borrow_mut() = Some(a));
            }));
        }
        A11y {
            #[cfg(target_os = "linux")]
            adapter: accesskit_unix::Adapter::new(h.clone(), h.clone(), h),
            shared,
        }
    }

    /// The window's waker: what assistive technology asks wakes it.
    pub fn set_waker(&mut self, w: krayumi_window::Waker) {
        if let Ok(mut s) = self.shared.lock() {
            s.waker = Some(w);
        }
    }

    /// Whether assistive technology is listening.
    pub fn listening(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.active)
    }

    /// Whether the whole tree must go out now, changed or not (it just started listening).
    /// Asking clears it.
    pub fn take_fresh(&self) -> bool {
        self.shared
            .lock()
            .map(|mut s| std::mem::take(&mut s.fresh))
            .unwrap_or(false)
    }

    /// The tree as the interface was last drawn, to whatever's listening.
    pub fn update(&mut self, ui: &krayumi_ui::ui::Ui, title: &str, scale: f32) {
        let make = || tree(ui.nodes(), ui.keyboard_focus(), scale, title);
        #[cfg(target_os = "linux")]
        self.adapter.update_if_active(make);
        #[cfg(windows)]
        WINDOWS.with(|w| {
            if let Some(a) = w.borrow_mut().as_mut()
                && let Some(ev) = a.update_if_active(make)
            {
                ev.raise();
            }
        });
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = make;
    }

    /// The window gained or lost the system's focus.
    pub fn focused(&mut self, on: bool) {
        #[cfg(target_os = "linux")]
        self.adapter.update_window_focus_state(on);
        #[cfg(not(target_os = "linux"))]
        let _ = on;
    }

    /// The window's size (window pixels), for where things are on screen.
    pub fn resized(&mut self, w: f64, h: f64) {
        #[cfg(target_os = "linux")]
        {
            let r = Rect {
                x0: 0.0,
                y0: 0.0,
                x1: w,
                y1: h,
            };
            self.adapter.set_root_window_bounds(r, r);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (w, h);
    }

    /// What assistive technology asked since the last call.
    pub fn requests(&self) -> Vec<(u64, Request)> {
        self.shared
            .lock()
            .map(|mut s| std::mem::take(&mut s.requests))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krayumi_ui::ui::Rect as URect;

    fn n(id: u64, role: UiRole, name: &str) -> UiNode {
        let mut x = UiNode::new(id, role, URect::new(10.0, 20.0, 100.0, 30.0));
        x.name = name.into();
        x
    }

    #[test]
    fn the_tree_says_what_each_widget_is() {
        let mut slider = n(7, UiRole::Slider, "Opacity");
        slider.range = Some([0.5, 0.0, 1.0]);
        let mut sw = n(8, UiRole::Switch, "Onion skin");
        sw.toggled = Some(true);
        let mut off = n(9, UiRole::Button, "Paste");
        off.disabled = true;
        let nodes = vec![
            n(5, UiRole::Button, "Export"),
            slider,
            sw,
            off,
            n(5, UiRole::Button, "again"),
        ];
        let t = tree(&nodes, Some(7), 2.0, "Krayumi");
        assert_eq!(
            t.nodes.len(),
            5,
            "the window and four (a repeat counts once)"
        );
        assert_eq!(t.focus, NodeId(7));
        let get = |i: u64| &t.nodes.iter().find(|(id, _)| id.0 == i).unwrap().1;
        assert_eq!(get(0).role(), Role::Window);
        assert_eq!(get(0).children().len(), 4);
        assert_eq!(get(5).label(), Some("Export"));
        assert!(get(5).supports_action(Action::Click));
        assert_eq!(get(5).bounds().unwrap().x1, 220.0, "window pixels");
        assert_eq!(get(7).numeric_value(), Some(0.5));
        assert!(get(7).supports_action(Action::Increment));
        assert_eq!(get(8).toggled(), Some(Toggled::True));
        assert!(get(9).is_disabled() && !get(9).supports_action(Action::Click));
        // focus on something gone: the window
        assert_eq!(tree(&nodes, Some(99), 1.0, "K").focus, ROOT);
    }

    #[test]
    fn requests_come_back_as_the_toolkits() {
        let r = |action, data| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data,
        };
        assert_eq!(
            request_of(&r(Action::Click, None)),
            Some((42, Request::Click))
        );
        assert_eq!(
            request_of(&r(Action::SetValue, Some(ActionData::NumericValue(3.0)))),
            Some((42, Request::SetValue(3.0)))
        );
        assert_eq!(
            request_of(&r(Action::SetValue, Some(ActionData::Value("7".into())))),
            Some((42, Request::SetValue(7.0)))
        );
        assert_eq!(request_of(&r(Action::ScrollDown, None)), None);
    }
}
