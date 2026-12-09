//! Every drill draws the website's target, to the character, for the same seed and size
//! (fixtures written by the website's own generators).

use serde_json::Value;

#[test]
fn every_target_matches_the_websites() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/targets.json")).unwrap();
    let mut missing = std::collections::BTreeSet::new();
    let mut wrong = Vec::new();
    let mut checked = 0;
    for c in &cases {
        let id = c["id"].as_str().unwrap();
        let (seed, w, h) = (
            c["seed"].as_u64().unwrap() as u32,
            c["w"].as_f64().unwrap(),
            c["h"].as_f64().unwrap(),
        );
        let Some(t) = drills::target(id, seed, w, h) else {
            missing.insert(id.to_string());
            continue;
        };
        checked += 1;
        for (k, got) in [
            ("prompt", Some(t.prompt.as_str())),
            ("answer", Some(t.answer.as_str())),
            ("guide", t.guide.as_deref()),
        ] {
            let want = c.get(k).and_then(Value::as_str);
            if want != got {
                wrong.push(format!(
                    "{id} seed {seed} {w}×{h} {k}:\n  want {}\n  got  {}",
                    want.unwrap_or("-"),
                    got.unwrap_or("-")
                ));
            }
        }
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        if let Some(s) = c.get("segment") {
            let (a, b) = t.segment.expect("segment");
            assert!(
                close(s["a"]["x"].as_f64().unwrap(), a.x)
                    && close(s["b"]["y"].as_f64().unwrap(), b.y),
                "{id}"
            );
        }
        if let Some(v) = c.get("angle").and_then(Value::as_f64) {
            assert!(close(v, t.angle.expect("angle")), "{id}");
        }
        if let Some(s) = c.get("taper") {
            let (a, b) = t.taper.expect("taper");
            assert!(
                close(s["a"]["x"].as_f64().unwrap(), a.x)
                    && close(s["b"]["y"].as_f64().unwrap(), b.y),
                "{id}"
            );
        }
    }
    let first: Vec<_> = wrong.iter().take(3).collect();
    assert!(
        wrong.is_empty(),
        "{} wrong of {checked}:\n{}",
        wrong.len(),
        first
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(missing.is_empty(), "not ported yet: {missing:?}");
}
