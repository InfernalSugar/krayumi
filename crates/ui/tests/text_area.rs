//! The text box for several lines: typing, Enter, wrapping, Up and Down, pasting. Skips
//! without Vulkan.

use krayumi_gpu::{Error, Gpu, Renderer2d};
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Key, Rect, Ui};

fn key(name: &str, text: Option<&str>) -> Key {
    Key {
        name: name.into(),
        text: text.map(Into::into),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

#[test]
fn a_text_box_takes_lines_wraps_and_moves_between_them() {
    let gpu = match Gpu::new() {
        Ok(g) => g,
        Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => return eprintln!("skipped: {e}"),
        Err(e) => panic!("{e}"),
    };
    let mut r = Renderer2d::new(&gpu).unwrap();
    let mut ui = Ui::new(1.0);
    ui.text.wait_for_fonts();
    let mut value = String::new();
    let mut lines = Vec::new();
    let mut pass = |ui: &mut Ui, value: &mut String, lines: &mut Vec<(usize, usize)>| {
        ui.pass(&mut r, 600.0, 400.0, |f| {
            f.card(Rect::new(20.0, 20.0, 560.0, 360.0), |f| {
                f.text_area("box", value, "What happened?", 240.0, 160.0);
                let t = f.theme();
                *lines = f.wrap_lines(value, &Style::body(t.text, t.ink), 240.0 - 28.0);
            });
        })
    };
    pass(&mut ui, &mut value, &mut lines);
    // a click gives it the keyboard
    ui.pointer_moved(80.0, 80.0);
    pass(&mut ui, &mut value, &mut lines);
    ui.pointer_button(true);
    pass(&mut ui, &mut value, &mut lines);
    ui.pointer_button(false);
    pass(&mut ui, &mut value, &mut lines);
    assert!(ui.typing(), "the box has the keyboard");

    // typing, Enter for a new line
    ui.key(key("h", Some("Hi")));
    ui.key(key("Return", None));
    ui.key(key("t", Some("there")));
    pass(&mut ui, &mut value, &mut lines);
    assert_eq!(value, "Hi\nthere");
    assert_eq!(lines, vec![(0, 3), (3, 8)]);

    // Up goes to the line above, as many letters in (or its end)
    ui.key(key("Up", None));
    ui.key(key("x", Some("!")));
    pass(&mut ui, &mut value, &mut lines);
    assert_eq!(
        value, "Hi!\nthere",
        "Up put the caret at the first line's end"
    );
    // Down, then Backspace at the line's start joins the lines
    ui.key(key("Down", None));
    ui.key(key("Home", None));
    ui.key(key("BackSpace", None));
    pass(&mut ui, &mut value, &mut lines);
    assert_eq!(value, "Hi!there");

    // a pasted text keeps its lines, without carriage returns
    ui.key(key("End", None));
    ui.key(key("paste", Some(" one\r\ntwo")));
    pass(&mut ui, &mut value, &mut lines);
    assert_eq!(value, "Hi!there one\ntwo");

    // long text wraps at the box's width, word by word; nothing is lost
    value.clear();
    ui.key(key(
        "x",
        Some("the brush stroke vanished after pressing undo twice quickly"),
    ));
    pass(&mut ui, &mut value, &mut lines);
    assert!(lines.len() >= 2, "wrapped: {lines:?}");
    let joined: String = lines.iter().map(|&(s, e)| &value[s..e]).collect();
    assert_eq!(joined, value, "the lines cover the whole text");
    for &(s, _) in &lines[1..] {
        assert!(
            value[..s].ends_with(' '),
            "a wrapped line starts after a space"
        );
    }

    // a word longer than the box breaks by letters
    value.clear();
    ui.key(key("x", Some(&"w".repeat(80))));
    pass(&mut ui, &mut value, &mut lines);
    assert!(lines.len() >= 2, "{lines:?}");

    // Escape lets go of the keyboard
    ui.key(key("Escape", None));
    pass(&mut ui, &mut value, &mut lines);
    assert!(!ui.typing());
}
