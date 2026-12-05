//! The accessibility tree and the keyboard, with no GPU: what each widget says it is, Tab
//! and Shift+Tab, Enter on a button, the arrows on a slider and tabs, a screen reader's
//! requests, and the ring.

use krayumi_gpu::NoAtlas;
use krayumi_ui::a11y::{Request, Role};
use krayumi_ui::ui::{Frame, Key, Kind, Rect, Ui, id};

#[derive(Default)]
struct App {
    onion: bool,
    zoom: f32,
    tab: usize,
    clicks: u32,
    name: String,
}

fn panel(f: &mut Frame, app: &mut App) {
    f.card(Rect::new(24.0, 24.0, 472.0, 400.0), |f| {
        f.heading("Animate");
        f.tabs("workspace", &["Animate", "Draw", "Colour"], &mut app.tab);
        f.row(44.0, |f| {
            if f.button("new", "New drawing", Kind::Primary).clicked {
                app.clicks += 1;
            }
            f.icon_button("undo", "M4 4", "Undo", false, false);
        });
        f.toggle("onion", "Onion skin", &mut app.onion);
        f.row(30.0, |f| {
            f.label("Zoom");
            f.slider("zoom", &mut app.zoom, 0.0, 100.0, 200.0);
        });
        f.text_field("name", &mut app.name, "Project name", 200.0);
        // an area clicked that shows no text: named by hand
        let r = f.alloc(60.0, 60.0);
        f.interact(id("swatch"), r);
        f.describe("swatch", Role::ListItem, "Red swatch");
    });
}

fn key(name: &str, shift: bool) -> Key {
    Key {
        name: name.into(),
        text: None,
        ctrl: false,
        shift,
        alt: false,
    }
}

#[test]
fn widgets_say_what_they_are_and_the_keyboard_works_them() {
    let mut ui = Ui::new(1.0);
    ui.a11y_wanted = true;
    ui.text.wait_for_fonts();
    let mut atlas = NoAtlas;
    let mut app = App::default();
    let mut pass = |ui: &mut Ui, app: &mut App| {
        ui.pass(&mut atlas, 520.0, 460.0, |f| panel(f, app));
    };
    pass(&mut ui, &mut app);
    let find = |ui: &Ui, n: &str| ui.nodes().iter().find(|x| x.id == id(n)).cloned().unwrap();
    assert_eq!(find(&ui, "new").role, Role::Button);
    assert_eq!(find(&ui, "new").name, "New drawing");
    assert_eq!(
        find(&ui, "undo").name,
        "Undo",
        "an icon button's tooltip names it"
    );
    assert_eq!(find(&ui, "onion").toggled, Some(false));
    assert_eq!(find(&ui, "workspace/0").selected, Some(true));
    assert_eq!(find(&ui, "workspace/1").role, Role::Tab);
    let zoom = find(&ui, "zoom");
    assert_eq!(zoom.role, Role::Slider);
    assert_eq!(zoom.name, "Zoom", "named by the label beside it");
    assert_eq!(zoom.range, Some([0.0, 0.0, 100.0]));
    assert_eq!(find(&ui, "name").role, Role::TextInput);
    assert_eq!(find(&ui, "name").name, "Project name");
    assert_eq!(find(&ui, "swatch").name, "Red swatch");
    assert!(
        ui.nodes()
            .iter()
            .any(|n| n.role == Role::Heading && n.name == "Animate")
    );
    // every widget used is named
    let unnamed: Vec<_> = ui
        .nodes()
        .iter()
        .filter(|n| n.role.interactive() && n.name.is_empty())
        .collect();
    assert!(unnamed.is_empty(), "{unnamed:?}");

    // Tab: the first tab, then the next; Shift+Tab back
    ui.key(key("Tab", false));
    pass(&mut ui, &mut app);
    assert_eq!(ui.keyboard_focus(), Some(id("workspace/0")));
    assert!(ui.keyboard_shown());
    // the arrows move along the tabs and pick them
    ui.key(key("Right", false));
    pass(&mut ui, &mut app);
    assert_eq!(app.tab, 1);
    assert_eq!(ui.keyboard_focus(), Some(id("workspace/1")));
    // on to the button: Enter presses it
    ui.key(key("Tab", false));
    ui.key(key("Tab", false));
    pass(&mut ui, &mut app);
    assert_eq!(ui.keyboard_focus(), Some(id("new")));
    ui.key(key("Return", false));
    pass(&mut ui, &mut app);
    assert_eq!(app.clicks, 1);
    // Space flips the switch
    ui.key(key("Tab", false));
    ui.key(key("Tab", false));
    pass(&mut ui, &mut app);
    assert_eq!(ui.keyboard_focus(), Some(id("onion")));
    ui.key(key("space", false));
    pass(&mut ui, &mut app);
    assert!(app.onion);
    // the arrows step the slider a twentieth
    ui.key(key("Tab", false));
    ui.key(key("Right", false));
    ui.key(key("Right", false));
    pass(&mut ui, &mut app);
    assert_eq!(ui.keyboard_focus(), Some(id("zoom")));
    assert!((app.zoom - 10.0).abs() < 1e-3, "{}", app.zoom);
    // Tab into the text field: typing goes there
    ui.key(key("Tab", false));
    pass(&mut ui, &mut app);
    assert!(ui.typing());
    ui.key(Key {
        text: Some("x".into()),
        ..key("x", false)
    });
    pass(&mut ui, &mut app);
    assert_eq!(app.name, "x");
    // Shift+Tab back out of it, to the slider
    ui.key(key("Tab", true));
    pass(&mut ui, &mut app);
    assert!(!ui.typing());
    assert_eq!(ui.keyboard_focus(), Some(id("zoom")));
    // any other key (a shortcut) hands the keyboard back to the drawing: Enter is the app's
    ui.key(key("Tab", true));
    pass(&mut ui, &mut app);
    assert!(ui.keyboard_shown());
    let clicks = app.clicks;
    ui.key(key("b", false));
    ui.key(key("Return", false));
    pass(&mut ui, &mut app);
    assert!(!ui.keyboard_shown());
    assert_eq!(app.clicks, clicks);
    // a held Enter repeats: it presses once
    while ui.keyboard_focus() != Some(id("new")) {
        ui.key(key("Tab", false));
        pass(&mut ui, &mut app);
    }
    for _ in 0..5 {
        ui.key(key("Return", false));
        pass(&mut ui, &mut app);
    }
    assert_eq!(app.clicks, clicks + 1);
    // a click hides the ring
    ui.pointer_moved(500.0, 450.0);
    ui.pointer_button(true);
    ui.pointer_button(false);
    pass(&mut ui, &mut app);
    assert!(!ui.keyboard_shown());

    // a screen reader's requests
    let before = app.clicks;
    ui.request(id("new"), Request::Click);
    pass(&mut ui, &mut app);
    assert_eq!(app.clicks, before + 1);
    ui.request(id("zoom"), Request::SetValue(55.0));
    pass(&mut ui, &mut app);
    assert_eq!(app.zoom, 55.0);
    ui.request(id("zoom"), Request::Decrement);
    pass(&mut ui, &mut app);
    assert_eq!(app.zoom, 50.0);
    ui.request(id("onion"), Request::Focus);
    pass(&mut ui, &mut app);
    assert_eq!(ui.keyboard_focus(), Some(id("onion")));
    assert!(ui.keyboard_shown());
}
