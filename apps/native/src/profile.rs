//! Profile pictures and borders (S17-T26): the picture is set on krayumi.com (an upload or a
//! preset) or from the app (one of your drawings, made 256 × 256); borders are rings round
//! it, unlocked every 10 levels, by badges and while subscribed. The website keeps both and
//! checks them (`apps/web/src/lib/server/profile.ts` in Krayumi-Web: keep [`BORDERS`] the same).

/// What unlocks a border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Level(u32),
    Badge(&'static str),
    Supporter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Border {
    pub id: &'static str,
    pub name: &'static str,
    pub rule: Rule,
    pub animated: bool,
}

const fn b(id: &'static str, name: &'static str, rule: Rule, animated: bool) -> Border {
    Border {
        id,
        name,
        rule,
        animated,
    }
}

pub const BORDERS: &[Border] = &[
    b("ring-10", "Bronze ring", Rule::Level(10), false),
    b("ring-20", "Silver ring", Rule::Level(20), false),
    b("ring-30", "Gold ring", Rule::Level(30), false),
    b("ring-40", "Rose gold", Rule::Level(40), false),
    b("ring-50", "Aurora", Rule::Level(50), true),
    b("ink", "Ink ring", Rule::Badge("hours-100"), false),
    b("grid", "Drill grid", Rule::Badge("drills-100"), false),
    b("flame", "Daily flame", Rule::Badge("streak-30"), true),
    b("eternal", "Eternal flame", Rule::Badge("streak-365"), true),
    b("night", "Night sky", Rule::Badge("marathon"), true),
    b("spotlight", "Spotlight", Rule::Badge("featured-5"), true),
    b("supporter", "Supporter coral", Rule::Supporter, true),
];

impl Border {
    pub fn unlocked(
        &self,
        level: u32,
        badges: &std::collections::BTreeSet<String>,
        sub: bool,
    ) -> bool {
        match self.rule {
            Rule::Level(n) => level >= n,
            Rule::Badge(b) => badges.contains(b),
            Rule::Supporter => sub,
        }
    }
}

/// The picture's side.
pub const SIDE: u32 = 256;

/// A drawing (straight RGBA, `w` × `h`) as a profile picture: its middle square, 256 × 256,
/// on white, as a PNG.
pub fn picture_of(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    square_png(rgba, w, h, SIDE)
}

/// A drawing's middle square, `out` × `out`, on white, as a PNG.
pub fn square_png(rgba: &[u8], w: u32, h: u32, out: u32) -> Option<Vec<u8>> {
    let side = w.min(h);
    if side == 0 {
        return None;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba.get(..(w * h * 4) as usize)?.to_vec())?;
    let sq = image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image();
    crate::share_links::png_of(sq.as_raw(), side, side, out.min(side), out.min(side))
}

/// Sends the picture (a PNG) and/or the border ("": none) to krayumi.com. Off the window's
/// thread. The website's answer when it says no.
pub fn send(
    site: &str,
    token: &str,
    png: Option<&[u8]>,
    border: Option<&str>,
) -> Result<(), String> {
    use base64::Engine as _;
    let mut body = serde_json::Map::new();
    if let Some(p) = png {
        body.insert(
            "png".into(),
            format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(p)
            )
            .into(),
        );
    }
    if let Some(b) = border {
        body.insert("border".into(), b.into());
    }
    let r = crate::community::agent(60)
        .post(&format!("{site}/api/app/avatar"))
        .header("authorization", &format!("Bearer {token}"))
        .config()
        .http_status_as_error(false)
        .build()
        .send_json(serde_json::Value::Object(body));
    match r {
        Ok(r) if r.status().as_u16() == 200 => Ok(()),
        Ok(mut r) => {
            #[derive(serde::Deserialize, Default)]
            #[serde(default)]
            struct No {
                message: String,
            }
            let code = r.status().as_u16();
            let no: No = r.body_mut().read_json().unwrap_or_default();
            Err(if no.message.is_empty() {
                format!("krayumi.com said no ({code})")
            } else {
                no.message
            })
        }
        Err(e) => Err(format!("couldn't reach krayumi.com: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_unlock_and_a_drawing_becomes_a_picture() {
        assert_eq!(BORDERS.len(), 12, "the website's list has 12 too");
        let none = std::collections::BTreeSet::new();
        assert!(BORDERS[0].unlocked(10, &none, false));
        assert!(!BORDERS[0].unlocked(9, &none, false));
        assert!(!BORDERS[11].unlocked(99, &none, false));
        // (a wide red drawing: its middle square, 256 × 256)
        let (w, h) = (600u32, 300u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|_| [200u8, 30, 30, 255]).collect();
        let png = picture_of(&rgba, w, h).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (SIDE, SIDE));
        assert!(picture_of(&[], 0, 0).is_none());
    }
}
