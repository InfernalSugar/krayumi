//! The lessons (`content/lessons/*.md`), for the native app's reader: each one's
//! frontmatter (title, skill, minutes, summary, what you'll learn, its drill, the next
//! lesson) and its steps, each a heading, paragraphs, lists and diagrams (SVG, styled as the
//! website styles them). The website reads the same files.

/// Every lesson file, built in (a test keeps the list the folder's).
const FILES: &[(&str, &str)] = &[
    (
        "acting-and-staging",
        include_str!("../../../content/lessons/acting-and-staging.md"),
    ),
    (
        "anatomy-abdomen",
        include_str!("../../../content/lessons/anatomy-abdomen.md"),
    ),
    (
        "anatomy-back",
        include_str!("../../../content/lessons/anatomy-back.md"),
    ),
    (
        "anatomy-chest",
        include_str!("../../../content/lessons/anatomy-chest.md"),
    ),
    (
        "anatomy-for-artists",
        include_str!("../../../content/lessons/anatomy-for-artists.md"),
    ),
    (
        "anatomy-forearm",
        include_str!("../../../content/lessons/anatomy-forearm.md"),
    ),
    (
        "anatomy-hips",
        include_str!("../../../content/lessons/anatomy-hips.md"),
    ),
    (
        "anatomy-in-motion",
        include_str!("../../../content/lessons/anatomy-in-motion.md"),
    ),
    (
        "anatomy-landmarks",
        include_str!("../../../content/lessons/anatomy-landmarks.md"),
    ),
    (
        "anatomy-lower-leg",
        include_str!("../../../content/lessons/anatomy-lower-leg.md"),
    ),
    (
        "anatomy-neck",
        include_str!("../../../content/lessons/anatomy-neck.md"),
    ),
    (
        "anatomy-shoulder",
        include_str!("../../../content/lessons/anatomy-shoulder.md"),
    ),
    (
        "anatomy-simplify",
        include_str!("../../../content/lessons/anatomy-simplify.md"),
    ),
    (
        "anatomy-thigh",
        include_str!("../../../content/lessons/anatomy-thigh.md"),
    ),
    (
        "anatomy-upper-arm",
        include_str!("../../../content/lessons/anatomy-upper-arm.md"),
    ),
    (
        "animal-construction",
        include_str!("../../../content/lessons/animal-construction.md"),
    ),
    (
        "anime-cel-shading",
        include_str!("../../../content/lessons/anime-cel-shading.md"),
    ),
    (
        "anime-chibi-and-heads",
        include_str!("../../../content/lessons/anime-chibi-and-heads.md"),
    ),
    (
        "anime-expressions",
        include_str!("../../../content/lessons/anime-expressions.md"),
    ),
    (
        "anime-eyes",
        include_str!("../../../content/lessons/anime-eyes.md"),
    ),
    (
        "anime-faces",
        include_str!("../../../content/lessons/anime-faces.md"),
    ),
    (
        "anime-hair",
        include_str!("../../../content/lessons/anime-hair.md"),
    ),
    (
        "anime-turned-head",
        include_str!("../../../content/lessons/anime-turned-head.md"),
    ),
    (
        "anticipation-and-follow-through",
        include_str!("../../../content/lessons/anticipation-and-follow-through.md"),
    ),
    ("arcs", include_str!("../../../content/lessons/arcs.md")),
    (
        "atmospheric-perspective",
        include_str!("../../../content/lessons/atmospheric-perspective.md"),
    ),
    (
        "big-shapes-first",
        include_str!("../../../content/lessons/big-shapes-first.md"),
    ),
    (
        "buildings-and-streets",
        include_str!("../../../content/lessons/buildings-and-streets.md"),
    ),
    (
        "cartoon-exaggeration",
        include_str!("../../../content/lessons/cartoon-exaggeration.md"),
    ),
    (
        "cast-shadows",
        include_str!("../../../content/lessons/cast-shadows.md"),
    ),
    (
        "checking-as-you-go",
        include_str!("../../../content/lessons/checking-as-you-go.md"),
    ),
    (
        "colour-harmonies",
        include_str!("../../../content/lessons/colour-harmonies.md"),
    ),
    (
        "colour-in-shadows",
        include_str!("../../../content/lessons/colour-in-shadows.md"),
    ),
    (
        "colour-scripts-and-mood",
        include_str!("../../../content/lessons/colour-scripts-and-mood.md"),
    ),
    (
        "comparing-width-and-height",
        include_str!("../../../content/lessons/comparing-width-and-height.md"),
    ),
    (
        "composition-and-cropping",
        include_str!("../../../content/lessons/composition-and-cropping.md"),
    ),
    (
        "depth-in-layers",
        include_str!("../../../content/lessons/depth-in-layers.md"),
    ),
    (
        "draw-what-you-see",
        include_str!("../../../content/lessons/draw-what-you-see.md"),
    ),
    (
        "drawing-ellipses",
        include_str!("../../../content/lessons/drawing-ellipses.md"),
    ),
    (
        "drawing-from-imagination",
        include_str!("../../../content/lessons/drawing-from-imagination.md"),
    ),
    (
        "drawing-from-the-shoulder",
        include_str!("../../../content/lessons/drawing-from-the-shoulder.md"),
    ),
    (
        "drawing-hands-simply",
        include_str!("../../../content/lessons/drawing-hands-simply.md"),
    ),
    (
        "drawing-nature",
        include_str!("../../../content/lessons/drawing-nature.md"),
    ),
    (
        "ease-in-and-out",
        include_str!("../../../content/lessons/ease-in-and-out.md"),
    ),
    (
        "eye-level-and-scale",
        include_str!("../../../content/lessons/eye-level-and-scale.md"),
    ),
    (
        "finding-angles",
        include_str!("../../../content/lessons/finding-angles.md"),
    ),
    (
        "folds-and-drapery",
        include_str!("../../../content/lessons/folds-and-drapery.md"),
    ),
    (
        "foreshortening",
        include_str!("../../../content/lessons/foreshortening.md"),
    ),
    (
        "gesture-and-flow",
        include_str!("../../../content/lessons/gesture-and-flow.md"),
    ),
    (
        "hands-and-feet",
        include_str!("../../../content/lessons/hands-and-feet.md"),
    ),
    (
        "hard-and-soft-edges",
        include_str!("../../../content/lessons/hard-and-soft-edges.md"),
    ),
    (
        "hatching",
        include_str!("../../../content/lessons/hatching.md"),
    ),
    (
        "hue-value-saturation",
        include_str!("../../../content/lessons/hue-value-saturation.md"),
    ),
    (
        "interiors",
        include_str!("../../../content/lessons/interiors.md"),
    ),
    (
        "keys-breakdowns-inbetweens",
        include_str!("../../../content/lessons/keys-breakdowns-inbetweens.md"),
    ),
    (
        "light-and-form-shadow",
        include_str!("../../../content/lessons/light-and-form-shadow.md"),
    ),
    (
        "limited-palettes",
        include_str!("../../../content/lessons/limited-palettes.md"),
    ),
    (
        "line-of-action",
        include_str!("../../../content/lessons/line-of-action.md"),
    ),
    (
        "line-of-action-animation",
        include_str!("../../../content/lessons/line-of-action-animation.md"),
    ),
    (
        "line-of-action-pose",
        include_str!("../../../content/lessons/line-of-action-pose.md"),
    ),
    (
        "line-weight",
        include_str!("../../../content/lessons/line-weight.md"),
    ),
    (
        "lip-sync-and-dialogue",
        include_str!("../../../content/lessons/lip-sync-and-dialogue.md"),
    ),
    (
        "local-colour-and-light",
        include_str!("../../../content/lessons/local-colour-and-light.md"),
    ),
    (
        "materials-and-texture",
        include_str!("../../../content/lessons/materials-and-texture.md"),
    ),
    (
        "measuring-with-units",
        include_str!("../../../content/lessons/measuring-with-units.md"),
    ),
    (
        "multiple-lights",
        include_str!("../../../content/lessons/multiple-lights.md"),
    ),
    (
        "negative-space",
        include_str!("../../../content/lessons/negative-space.md"),
    ),
    (
        "occlusion-and-contact",
        include_str!("../../../content/lessons/occlusion-and-contact.md"),
    ),
    (
        "one-confident-stroke",
        include_str!("../../../content/lessons/one-confident-stroke.md"),
    ),
    (
        "overlap-and-contour",
        include_str!("../../../content/lessons/overlap-and-contour.md"),
    ),
    (
        "overlapping-action",
        include_str!("../../../content/lessons/overlapping-action.md"),
    ),
    (
        "perspective-basics",
        include_str!("../../../content/lessons/perspective-basics.md"),
    ),
    (
        "planes-and-form",
        include_str!("../../../content/lessons/planes-and-form.md"),
    ),
    (
        "planning-the-page",
        include_str!("../../../content/lessons/planning-the-page.md"),
    ),
    (
        "proportions-of-the-face",
        include_str!("../../../content/lessons/proportions-of-the-face.md"),
    ),
    (
        "proportions-of-the-figure",
        include_str!("../../../content/lessons/proportions-of-the-figure.md"),
    ),
    (
        "saturation-and-focus",
        include_str!("../../../content/lessons/saturation-and-focus.md"),
    ),
    (
        "secondary-action-and-appeal",
        include_str!("../../../content/lessons/secondary-action-and-appeal.md"),
    ),
    (
        "seeing-the-whole-subject",
        include_str!("../../../content/lessons/seeing-the-whole-subject.md"),
    ),
    (
        "shading-basic-forms",
        include_str!("../../../content/lessons/shading-basic-forms.md"),
    ),
    (
        "simplifying-into-shapes",
        include_str!("../../../content/lessons/simplifying-into-shapes.md"),
    ),
    (
        "squint-for-values",
        include_str!("../../../content/lessons/squint-for-values.md"),
    ),
    (
        "storytelling-environments",
        include_str!("../../../content/lessons/storytelling-environments.md"),
    ),
    (
        "the-bouncing-ball",
        include_str!("../../../content/lessons/the-bouncing-ball.md"),
    ),
    (
        "the-five-tones",
        include_str!("../../../content/lessons/the-five-tones.md"),
    ),
    (
        "the-mannequin-figure",
        include_str!("../../../content/lessons/the-mannequin-figure.md"),
    ),
    (
        "the-walk-cycle",
        include_str!("../../../content/lessons/the-walk-cycle.md"),
    ),
    (
        "three-point-perspective",
        include_str!("../../../content/lessons/three-point-perspective.md"),
    ),
    (
        "time-of-day-light",
        include_str!("../../../content/lessons/time-of-day-light.md"),
    ),
    (
        "timing-and-spacing",
        include_str!("../../../content/lessons/timing-and-spacing.md"),
    ),
    (
        "two-point-perspective",
        include_str!("../../../content/lessons/two-point-perspective.md"),
    ),
    (
        "value-composition",
        include_str!("../../../content/lessons/value-composition.md"),
    ),
    (
        "value-range",
        include_str!("../../../content/lessons/value-range.md"),
    ),
    (
        "warm-and-cool-light",
        include_str!("../../../content/lessons/warm-and-cool-light.md"),
    ),
    (
        "weight-and-force",
        include_str!("../../../content/lessons/weight-and-force.md"),
    ),
    (
        "what-animation-is",
        include_str!("../../../content/lessons/what-animation-is.md"),
    ),
];

/// A part of a step.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Para(String),
    /// a list's items (numbered or not)
    List(Vec<String>, bool),
    /// an SVG diagram, ready to draw (styled, `rasterize` takes it), and what it shows
    Diagram {
        svg: String,
        label: String,
    },
    /// a picture to learn from (a public-domain plate, a photo): its address, its page, its
    /// credit (always shown under it), and what it shows
    Photo {
        src: String,
        page: String,
        credit: String,
        alt: String,
    },
    /// a practice from references: Find references opened on `query` in `category`, and
    /// what to draw from them
    References {
        query: String,
        category: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub title: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    pub skill: String,
    pub minutes: f64,
    pub summary: String,
    pub learn: Vec<String>,
    pub drill: String,
    pub next: String,
    pub steps: Vec<Step>,
}

/// The skills as the lessons group them, in the website's order (id, name).
pub const SKILLS: [(&str, &str); 10] = [
    ("placement", "Size & placement"),
    ("proportions", "Proportions & angles"),
    ("silhouette", "Big shapes"),
    ("outline", "Outlines"),
    ("tone", "Light & dark"),
    ("line_confidence", "Line confidence"),
    ("colour", "Colour"),
    ("environment", "Environments"),
    ("animation", "Animation"),
    ("figure", "Figure & anatomy"),
];

/// Every lesson, by title (as the website lists them).
pub fn lessons() -> &'static [Lesson] {
    static ALL: std::sync::OnceLock<Vec<Lesson>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<Lesson> = FILES
            .iter()
            .filter_map(|(id, src)| parse(id, src))
            .collect();
        v.sort_by_key(|l| l.title.to_lowercase());
        v
    })
}

pub fn lesson(id: &str) -> Option<&'static Lesson> {
    lessons().iter().find(|l| l.id == id)
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        v[1..v.len() - 1].replace("''", "'")
    } else {
        v.split(" #").next().unwrap_or(v).trim().to_string()
    }
}

/// Markdown's inline marks taken out: **bold**, *italic*, `code`, [links](…).
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match (after.find("]("), after.find(')')) {
            (Some(a), Some(b)) if a < b => {
                out.push_str(&after[..a]);
                rest = &after[b + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "")
        .replace('`', "")
        .replace(" *", " ")
        .replace("* ", " ")
        .replace("_", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The style the website gives its lesson diagrams, for a drawing without CSS.
const DIAGRAM_STYLE: &str = "<style>.accent{stroke:#e8492f}.faint{stroke:#8a877f;opacity:.7}.fill-yellow{fill:#ffd84d}.fill-lilac{fill:#d9d2ff}.fill-paper{fill:#ffffff}.label{font-family:sans-serif;font-weight:600;stroke:none}</style>";

fn diagram(svg: &str) -> Block {
    let label = svg
        .split("aria-label=\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap_or("")
        .to_string();
    let open = svg.find('>').unwrap_or(0);
    let styled = format!(
        "<svg color=\"#16161a\"{}{DIAGRAM_STYLE}{}",
        &svg[4..=open],
        &svg[open + 1..]
    );
    Block::Diagram { svg: styled, label }
}

/// An attribute's value in a tag (`name="…"`), entities in it undone.
fn attr(tag: &str, name: &str) -> String {
    tag.split(&format!("{name}=\""))
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap_or("")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut rest = text;
    // diagrams, pictures and reference practices, in place
    loop {
        let next = ["<svg", "<photo", "<references"]
            .iter()
            .filter_map(|t| rest.find(t).map(|i| (i, *t)))
            .min();
        let Some((s, tag)) = next else {
            out.extend(prose(rest));
            break;
        };
        out.extend(prose(&rest[..s]));
        let close = match tag {
            "<svg" => "</svg>",
            "<photo" => "/>",
            _ => "</references>",
        };
        let Some(e) = rest[s..].find(close) else {
            break;
        };
        let whole = &rest[s..s + e + close.len()];
        out.push(match tag {
            "<svg" => diagram(whole),
            "<photo" => Block::Photo {
                src: attr(whole, "src"),
                page: attr(whole, "page"),
                credit: attr(whole, "credit"),
                alt: attr(whole, "alt"),
            },
            _ => {
                let open = whole.find('>').unwrap_or(0);
                Block::References {
                    query: attr(&whole[..open], "query"),
                    category: attr(&whole[..open], "category"),
                    text: plain(whole[open + 1..whole.len() - close.len()].trim()),
                }
            }
        });
        rest = &rest[s + e + close.len()..];
    }
    out
}

fn prose(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    for chunk in text.split("\n\n") {
        let lines: Vec<&str> = chunk
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let bullet = |l: &str| l.starts_with("- ") || l.starts_with("* ");
        let number = |l: &str| {
            let d = l.chars().take_while(char::is_ascii_digit).count();
            d > 0 && l[d..].starts_with(". ")
        };
        if lines.iter().all(|l| bullet(l)) {
            out.push(Block::List(
                lines.iter().map(|l| plain(&l[2..])).collect(),
                false,
            ));
        } else if lines.iter().all(|l| number(l)) {
            out.push(Block::List(
                lines
                    .iter()
                    .map(|l| plain(l.split_once(". ").map_or(*l, |x| x.1)))
                    .collect(),
                true,
            ));
        } else {
            out.push(Block::Para(plain(&lines.join(" "))));
        }
    }
    out
}

/// A lesson from its file (None: no frontmatter, or a field missing).
pub fn parse(id: &str, src: &str) -> Option<Lesson> {
    let src = src.replace("\r\n", "\n");
    let body = src.strip_prefix("---\n")?;
    let (front, body) = body.split_once("\n---\n")?;
    let mut map: Vec<(String, String)> = Vec::new();
    let mut learn = Vec::new();
    let mut in_learn = false;
    for line in front.lines() {
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if in_learn {
                learn.push(unquote(item));
            }
            continue;
        }
        let (k, v) = line.split_once(':')?;
        in_learn = k.trim() == "learn";
        map.push((k.trim().to_string(), unquote(v)));
    }
    let get = |k: &str| map.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    let steps = body
        .split("\n## ")
        .skip(1)
        .map(|part| {
            let (title, rest) = part.split_once('\n').unwrap_or((part, ""));
            Step {
                title: plain(title.trim()),
                blocks: blocks(rest),
            }
        })
        .collect();
    Some(Lesson {
        id: id.to_string(),
        title: get("title")?,
        skill: get("skill")?,
        minutes: get("minutes")?.parse().ok()?,
        summary: get("summary")?,
        learn,
        drill: get("drill")?,
        next: get("next")?,
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lesson_file_is_built_in_and_reads() {
        let mut dir: Vec<String> = std::fs::read_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../content/lessons"
        ))
        .unwrap()
        .filter_map(|e| {
            e.ok()?
                .file_name()
                .into_string()
                .ok()?
                .strip_suffix(".md")
                .map(str::to_string)
        })
        .collect();
        dir.sort();
        let built: Vec<String> = FILES.iter().map(|f| f.0.to_string()).collect();
        assert_eq!(
            built, dir,
            "content/lessons and FILES differ: add the new lesson to FILES"
        );
        assert_eq!(lessons().len(), FILES.len(), "every lesson parses");
        for l in lessons() {
            assert!(lesson(&l.next).is_some(), "{}: next {}", l.id, l.next);
            assert!(
                crate::drill(&l.drill).is_some(),
                "{}: drill {}",
                l.id,
                l.drill
            );
            assert!((3..=5).contains(&l.steps.len()), "{}", l.id);
            assert_eq!(l.learn.len(), 3, "{}", l.id);
            assert!(SKILLS.iter().any(|s| s.0 == l.skill), "{}", l.id);
            assert!(
                l.steps
                    .iter()
                    .flat_map(|s| &s.blocks)
                    .any(|b| matches!(b, Block::Diagram { .. })),
                "{}: a diagram",
                l.id
            );
        }
    }

    #[test]
    fn photos_keep_their_credit_and_references_their_topic() {
        for l in lessons() {
            for b in l.steps.iter().flat_map(|s| &s.blocks) {
                match b {
                    Block::Photo {
                        src,
                        page,
                        credit,
                        alt,
                    } => {
                        assert!(
                            src.starts_with("https://") && page.starts_with("https://"),
                            "{}",
                            l.id
                        );
                        assert!(
                            credit.contains("ublic domain") || credit.contains("CC BY"),
                            "{}: {credit}",
                            l.id
                        );
                        assert!(!alt.is_empty(), "{}", l.id);
                    }
                    Block::References {
                        query,
                        category,
                        text,
                    } => {
                        assert!(!query.is_empty() && !text.is_empty(), "{}", l.id);
                        assert!(
                            ["Real life", "Animals", "Environment", "Master studies"]
                                .contains(&category.as_str()),
                            "{}: {category}",
                            l.id
                        );
                    }
                    _ => {}
                }
            }
        }
        let l = lesson("anatomy-shoulder").unwrap();
        let blocks: Vec<&Block> = l.steps.iter().flat_map(|s| &s.blocks).collect();
        assert!(blocks.iter().any(|b| matches!(b, Block::Photo { .. })));
        assert!(blocks.iter().any(|b| matches!(b, Block::References { .. })));
    }

    #[test]
    fn markdown_becomes_paragraphs_lists_and_diagrams() {
        let src = "---\ntitle: T\nskill: tone\nminutes: 3\nsummary: S\nlearn:\n  - a\n  - b\n  - c\ndrill: ghosted-lines\nnext: x\n---\n\n## One\n\nA **bold** [link](/x) here.\n\n- first\n- second\n\n<svg viewBox=\"0 0 10 10\" role=\"img\" aria-label=\"A dot\"><circle class=\"accent\" r=\"2\"/></svg>\n\n## Two\n\n1. Do\n2. Then\n";
        let l = parse("x", src).unwrap();
        assert_eq!(l.learn, vec!["a", "b", "c"]);
        assert_eq!(l.steps.len(), 2);
        assert_eq!(
            l.steps[0].blocks[0],
            Block::Para("A bold link here.".into())
        );
        assert_eq!(
            l.steps[0].blocks[1],
            Block::List(vec!["first".into(), "second".into()], false)
        );
        match &l.steps[0].blocks[2] {
            Block::Diagram { svg, label } => {
                assert_eq!(label, "A dot");
                assert!(svg.starts_with("<svg color=") && svg.contains("<style>"));
            }
            b => panic!("{b:?}"),
        }
        assert_eq!(
            l.steps[1].blocks[0],
            Block::List(vec!["Do".into(), "Then".into()], true)
        );
    }
}
