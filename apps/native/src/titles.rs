//! Special titles (S17-T27): a few words under the name, unlocked by levels, badges and the
//! subscription; one is chosen to show to others. The website keeps the choice and checks it
//! (`apps/web/src/lib/server/titles.ts` in Krayumi-Web: keep [`TITLES`] the same as its list);
//! only the id is kept, so a renamed title shows its new name everywhere.

/// What unlocks a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Level(u32),
    Badge(&'static str),
    /// while subscribed
    Supporter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Title {
    pub id: &'static str,
    pub name: &'static str,
    pub rule: Rule,
}

const fn t(id: &'static str, name: &'static str, rule: Rule) -> Title {
    Title { id, name, rule }
}

pub const TITLES: &[Title] = &[
    t("beginner", "Beginner", Rule::Level(1)),
    t("sketcher", "Sketcher", Rule::Level(5)),
    t("illustrator", "Illustrator", Rule::Level(15)),
    t("master", "Master Artist", Rule::Level(30)),
    t("line-master", "Line Master", Rule::Badge("drills-100")),
    t(
        "drill-sergeant",
        "Drill Sergeant",
        Rule::Badge("drills-1000"),
    ),
    t("daily-drawer", "Daily Drawer", Rule::Badge("streak-30")),
    t("unstoppable", "Unstoppable", Rule::Badge("streak-365")),
    t(
        "thousand-hours",
        "Thousand-Hour Artist",
        Rule::Badge("hours-1000"),
    ),
    t("challenger", "Challenger", Rule::Badge("challenges-30")),
    t("prompt-hunter", "Prompt Hunter", Rule::Badge("prompts-30")),
    t(
        "app-expert",
        "Knows Every Corner",
        Rule::Badge("practice-50"),
    ),
    t("marathoner", "Marathoner", Rule::Badge("marathon")),
    t("sharpshooter", "Sharpshooter", Rule::Badge("bullseye")),
    t("returner", "The Returner", Rule::Badge("comeback")),
    // community work (the community badges)
    t(
        "community-favourite",
        "Community Favourite",
        Rule::Badge("likes-100"),
    ),
    t(
        "featured-artist",
        "Featured Artist",
        Rule::Badge("featured-1"),
    ),
    t("brush-maker", "Brush Maker", Rule::Badge("favs-10")),
    t("idea-maker", "Idea Maker", Rule::Badge("idea-built")),
    t("graduate", "Graduate", Rule::Badge("course-1")),
    t("supporter", "Krayumi Supporter", Rule::Supporter),
];

pub fn title(id: &str) -> Option<&'static Title> {
    TITLES.iter().find(|t| t.id == id)
}

impl Title {
    /// Hidden until unlocked (its badge is hidden).
    pub fn hidden(&self) -> bool {
        matches!(self.rule, Rule::Badge(b) if crate::badges::badge(b).is_some_and(|b| b.hidden))
    }

    /// How to unlock it, in words.
    pub fn how(&self) -> String {
        match self.rule {
            Rule::Level(n) => format!("Reach level {n}"),
            Rule::Badge(b) => format!(
                "Earn the {} badge",
                crate::badges::badge(b).map_or(b, |b| b.name)
            ),
            Rule::Supporter => "Subscribe to Krayumi".into(),
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_whole_and_unlocks() {
        let ids: std::collections::BTreeSet<&str> = TITLES.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), TITLES.len());
        assert_eq!(TITLES.len(), 21, "the website's list has 21 too");
        for t in TITLES {
            if let Rule::Badge(b) = t.rule {
                assert!(crate::badges::badge(b).is_some(), "{}", t.id);
            }
        }
        let badges: std::collections::BTreeSet<String> = ["marathon".to_string()].into();
        let m = title("marathoner").unwrap();
        assert!(m.hidden() && m.unlocked(1, &badges, false));
        assert!(!title("supporter").unwrap().unlocked(50, &badges, false));
        assert_eq!(title("sketcher").unwrap().how(), "Reach level 5");
    }
}
