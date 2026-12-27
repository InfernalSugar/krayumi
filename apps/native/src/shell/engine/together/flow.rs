//! Big things (a pasted picture's tiles, reference pictures) go a piece at a time, each
//! once the ones before have arrived: a connection through a relay carries about 45 KB/s,
//! and whatever is put on it at once is a queue the strokes drawn meanwhile wait behind
//! (1.6 s usually, 4.5 s at worst, measured; 0.15 s and 0.3 s this way, the picture as soon).
//!
//! After each piece the members it went to are asked to say it came (`flow`, answered with
//! `flowed`). Each app says it does as soon as it sees another ([`HELLO`]); a version from
//! before this never does, and isn't waited for.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

/// How much goes at once (of a piece) at least, and is on its way at least and at most.
const PIECE: usize = 8 << 10;
const LEAST: usize = 16 << 10;
/// What fits at once before anything's known of the connection (a picture's first look).
const START: usize = 32 << 10;
/// What fits at once when the others are reached straight.
const QUICK: usize = 1 << 20;
/// How long a piece may wait behind others on its way.
const QUEUE: Duration = Duration::from_millis(200);
/// The number that answers nothing: "I answer".
pub const HELLO: u64 = 0;
const MOST: usize = 4 << 20;
/// Someone who has never answered in this long doesn't (an older version); someone who has
/// is given up on (for that piece) after this long.
const NEVER: Duration = Duration::from_secs(8);
const LOST: Duration = Duration::from_secs(20);

struct Going {
    n: u64,
    bytes: usize,
    at: Instant,
    left: HashSet<String>,
}

pub struct Flow {
    n: u64,
    going: VecDeque<Going>,
    /// how much may be on its way: more while the answers come quickly
    window: usize,
    /// the quickest answer yet
    best: Option<Duration>,
    answers: HashSet<String>,
    silent: HashSet<String>,
}

impl Default for Flow {
    fn default() -> Self {
        Flow {
            n: 0,
            going: VecDeque::new(),
            window: START,
            best: None,
            answers: HashSet::new(),
            silent: HashSet::new(),
        }
    }
}

impl Flow {
    /// The others are reached straight (`quick`), or by a relay: how much to begin with.
    pub fn quick(&mut self, quick: bool) {
        self.window = if quick {
            self.window.max(QUICK)
        } else {
            self.window.min(START)
        };
    }

    /// How big a piece may be: half of what may be on its way (each piece that comes is
    /// work there, so on a quick connection a few big ones, not many small).
    pub fn piece(&self) -> usize {
        (self.window / 2).max(PIECE)
    }

    /// How many bytes more may go now.
    pub fn room(&self) -> usize {
        let going: usize = self.going.iter().map(|g| g.bytes).sum();
        self.window.saturating_sub(going)
    }

    /// `bytes` went to `to`: the number to ask them about, and who to ask.
    pub fn sent(&mut self, bytes: usize, to: &[String], now: Instant) -> (u64, Vec<String>) {
        self.n += 1;
        let ask: Vec<String> = to
            .iter()
            .filter(|m| !self.silent.contains(*m))
            .cloned()
            .collect();
        if !ask.is_empty() {
            self.going.push_back(Going {
                n: self.n,
                bytes,
                at: now,
                left: ask.iter().cloned().collect(),
            });
        }
        (self.n, ask)
    }

    /// `from` says piece `n` came.
    pub fn came(&mut self, from: &str, n: u64, now: Instant) {
        self.answers.insert(from.into());
        self.silent.remove(from);
        for g in &mut self.going {
            if g.n <= n {
                g.left.remove(from);
            }
        }
        while let Some(g) = self.going.front()
            && g.left.is_empty()
        {
            let took = now.saturating_duration_since(g.at);
            let best = self.best.map_or(took, |b| b.min(took));
            self.best = Some(best);
            // (quick: the connection has room for more; slow: it's queueing somewhere. A
            // little queue keeps the connection busy; a stroke waits that long at most)
            if took <= best + QUEUE {
                self.window = (self.window + self.window / 4).min(MOST);
            } else if took > best + QUEUE * 2 {
                self.window = (self.window * 3 / 4).max(LEAST);
            }
            self.going.pop_front();
        }
    }

    /// Those who don't answer aren't waited for.
    pub fn tick(&mut self, now: Instant) {
        for g in &mut self.going {
            let waited = now.saturating_duration_since(g.at);
            if waited >= LOST {
                g.left.clear();
                self.window = LEAST;
            } else if waited >= NEVER {
                let (answers, silent) = (&self.answers, &mut self.silent);
                g.left.retain(|m| {
                    let known = answers.contains(m);
                    if !known {
                        silent.insert(m.clone());
                    }
                    known
                });
            }
        }
        self.going.retain(|g| !g.left.is_empty());
    }

    /// `id` left.
    pub fn left(&mut self, id: &str) {
        for g in &mut self.going {
            g.left.remove(id);
        }
        self.going.retain(|g| !g.left.is_empty());
        self.answers.remove(id);
        self.silent.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_slow_connection_never_has_much_on_its_way() {
        let (mut f, t0) = (Flow::default(), Instant::now());
        let to = ["a".to_string()];
        // 45 KB/s, 200 ms there and back
        let (mut free, mut now, mut queue) = (t0, t0, VecDeque::new());
        let mut worst = Duration::ZERO;
        for _ in 0..4000 {
            now += ms(5);
            while f.room() > 0 {
                let (n, _) = f.sent(PIECE, &to, now);
                free = free.max(now) + ms(PIECE as u64 * 1000 / 45_000);
                worst = worst.max(free - now);
                queue.push_back((free + ms(200), n));
            }
            while queue.front().is_some_and(|(at, _)| *at <= now) {
                let (_, n) = queue.pop_front().unwrap();
                f.came("a", n, now);
            }
        }
        assert!(worst < ms(1100), "a stroke would wait {worst:?}");
    }

    #[test]
    fn a_fast_connection_opens_up() {
        let (mut f, mut now) = (Flow::default(), Instant::now());
        let to = ["a".to_string()];
        let mut went = 0;
        for _ in 0..30 {
            let mut last = 0;
            while f.room() > 0 {
                last = f.sent(PIECE, &to, now).0;
                went += PIECE;
            }
            now += ms(5);
            f.came("a", last, now);
        }
        assert!(went > 4 << 20, "{went} in 150 ms");
    }

    #[test]
    fn an_older_version_isnt_waited_for() {
        let (mut f, t0) = (Flow::default(), Instant::now());
        let to = ["old".to_string(), "new".to_string()];
        while f.room() > 0 {
            f.sent(PIECE, &to, t0);
        }
        f.came("new", 99, t0 + ms(100));
        assert_eq!(f.room(), 0, "the other may still answer");
        f.tick(t0 + NEVER);
        assert!(f.room() > 0);
        let (_, ask) = f.sent(PIECE, &to, t0 + NEVER);
        assert_eq!(ask, ["new"]);
        // the one who does answer leaves: nothing is waited for
        f.left("new");
        assert!(f.room() >= LEAST);
    }
}
