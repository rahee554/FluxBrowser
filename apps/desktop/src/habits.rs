//! What Flux learns from how tabs are used (OD-050): which websites the user comes back to every day, and which ones never.
//! Kept on this computer only, one short line for each website, none for private tabs and the secret profile. It decides
//! one thing: how long a tab nobody looks at stays loaded.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A tab left alone this long counts as left. Also when a tab of a website nobody comes back to is unloaded.
pub const LEFT_S: u32 = 600;
const DAY_MS: i64 = 86_400_000;
/// Seen on this many of the last seven days: a daily website.
const DAILY: u32 = 4;
/// Left this often before "never comes back" is believed.
const SURE: u16 = 3;
const MOST: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Habit {
    /// The last day it was looked at, counted from 1970.
    day: i64,
    /// That day and those before it, one bit each.
    days: u8,
    /// How often one of its tabs was left alone for `LEFT_S`, and how often the user came back to such a tab.
    left: u16,
    back: u16,
}

impl Habit {
    fn at(&self, today: i64) -> u8 {
        match u32::try_from(today - self.day) {
            Ok(n) if n < 7 => (self.days << n) & 0x7f,
            // The clock was set back.
            Err(_) => self.days & 0x7f,
            _ => 0,
        }
    }
}

#[derive(Default)]
pub struct Habits {
    sites: BTreeMap<String, Habit>,
    /// Tabs looked at in this run, and those from before: when last, and whether they count as left. Never saved.
    tabs: HashMap<String, (i64, bool)>,
    /// Pages that were open when their website was forgotten: nothing is learned from them until the tab shows another.
    hushed: HashMap<String, String>,
    pub dirty: bool,
}

fn today(now: i64) -> i64 {
    now.div_euclid(DAY_MS)
}

impl Habits {
    pub fn load(json: &str) -> Self {
        Self {
            sites: serde_json::from_str(json).unwrap_or_default(),
            tabs: HashMap::new(),
            hushed: HashMap::new(),
            dirty: false,
        }
    }

    pub fn json(&self) -> String {
        serde_json::to_string(&self.sites).unwrap_or_default()
    }

    /// The tabs from before the start count as left: who opens one comes back.
    pub fn start<'a>(&mut self, tabs: impl Iterator<Item = &'a str>) {
        self.tabs = tabs.map(|t| (t.to_string(), (0, true))).collect();
    }

    /// Called every few seconds for each tab that may be remembered. `looks`: None = the tab is not on screen,
    /// Some(false) = it is, but the user works in another program.
    pub fn tab(&mut self, id: &str, url: &str, looks: Option<bool>, now: i64) {
        if self.hushed.get(id).is_some_and(|u| u == url) {
            return;
        }
        self.hushed.remove(id);
        let site = || crate::site::Site::of(url).map(|s| s.name);
        let e = self.tabs.get(id).copied();
        match (looks, e) {
            (Some(true), _) => {
                let back = e.is_some_and(|e| e.1);
                self.tabs.insert(id.to_string(), (now, false));
                if let Some(s) = site() {
                    self.seen(&s, back, now);
                }
            }
            (Some(false), Some((_, false))) => {
                self.tabs.insert(id.to_string(), (now, false));
            }
            (None, Some((at, false))) if now - at >= i64::from(LEFT_S) * 1000 => {
                self.tabs.insert(id.to_string(), (at, true));
                if let Some(s) = site() {
                    self.left(&s);
                }
            }
            _ => {}
        }
    }

    pub fn closed(&mut self, open: impl Fn(&str) -> bool) {
        self.tabs.retain(|id, _| open(id));
        self.hushed.retain(|id, _| open(id));
    }

    /// The user looks at a page of `site`. `back` = at a tab that had been left.
    pub fn seen(&mut self, site: &str, back: bool, now: i64) {
        let d = today(now);
        let h = self.sites.entry(site.to_string()).or_default();
        let old = h.clone();
        h.days = h.at(d) | 1;
        h.day = d;
        if back {
            h.back = h.back.saturating_add(1);
        }
        self.dirty |= *h != old;
        while self.sites.len() > MOST {
            let oldest = self.sites.iter().min_by_key(|(_, h)| h.day);
            let Some(k) = oldest.map(|(k, _)| k.clone()) else {
                break;
            };
            self.sites.remove(&k);
        }
    }

    pub fn left(&mut self, site: &str) {
        if let Some(h) = self.sites.get_mut(site) {
            h.left += 1;
            // What was true last month counts less.
            if h.left >= 40 {
                (h.left, h.back) = (h.left / 2, h.back / 2);
            }
            self.dirty = true;
        }
    }

    /// Seconds after which a tab of `site` is unloaded, where all others are after `usual`; None = not by time.
    pub fn unload(&self, site: &str, usual: u32, now: i64) -> Option<u32> {
        let Some(h) = self.sites.get(site) else {
            return Some(usual);
        };
        if h.at(today(now)).count_ones() >= DAILY {
            return None;
        }
        let never = h.left >= SURE && u32::from(h.back) * 10 <= u32::from(h.left);
        Some(if never { usual.min(LEFT_S) } else { usual })
    }

    pub fn clear(&mut self) {
        self.forget(|_| true);
        self.tabs.clear();
    }

    pub fn hush(&mut self, tab: &str, url: &str) {
        self.hushed.insert(tab.to_string(), url.to_string());
    }

    pub fn forget(&mut self, site: impl Fn(&str) -> bool) {
        let n = self.sites.len();
        self.sites.retain(|s, _| !site(s));
        self.dirty |= self.sites.len() != n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: i64 = 20_000 * DAY_MS;

    #[test]
    fn a_daily_site_stays_loaded() {
        let mut h = Habits::default();
        assert_eq!(h.unload("a.com", 3600, T), Some(3600), "nothing known");
        for d in 0..4 {
            h.seen("a.com", false, T + d * DAY_MS);
            h.seen("a.com", false, T + d * DAY_MS + 5); // twice a day counts once
        }
        let day = |d: i64| h.unload("a.com", 3600, T + d * DAY_MS);
        assert_eq!(day(3), None);
        assert_eq!(day(6), None, "still four days of the last seven");
        assert_eq!(day(7), Some(3600), "a week off");
        assert_eq!(day(400), Some(3600));
        assert_eq!(day(-1), None, "the clock was set back");
    }

    #[test]
    fn a_site_nobody_comes_back_to_goes_early() {
        let mut h = Habits::default();
        h.left("x.com");
        assert!(!h.dirty, "one that was never looked at is not kept");
        h.seen("x.com", false, T);
        for _ in 0..2 {
            h.left("x.com");
        }
        assert_eq!(h.unload("x.com", 3600, T), Some(3600), "not sure yet");
        h.left("x.com");
        assert_eq!(h.unload("x.com", 3600, T), Some(LEFT_S));
        assert_eq!(h.unload("x.com", 300, T), Some(300), "never later");
        h.seen("x.com", true, T);
        assert_eq!(
            h.unload("x.com", 3600, T),
            Some(3600),
            "one return is enough"
        );
    }

    #[test]
    fn a_tab_is_left_and_opened_again() {
        let mut h = Habits::default();
        let (u, min) = ("https://www.x.com/a", 60_000);
        let n = |h: &Habits| h.sites.get("x.com").map_or((0, 0), |h| (h.left, h.back));
        h.start(["old"].into_iter());
        h.tab("new", u, None, T);
        h.tab("new", u, None, T + 60 * min);
        assert!(
            h.sites.is_empty(),
            "opened in the background and never looked at"
        );
        h.tab("a", u, Some(true), T);
        h.tab("a", u, None, T + 9 * min);
        assert_eq!(n(&h), (0, 0));
        h.tab("a", u, None, T + 10 * min);
        h.tab("a", u, None, T + 20 * min);
        assert_eq!(n(&h), (1, 0), "counted once");
        h.tab("a", u, Some(false), T + 20 * min);
        assert_eq!(n(&h), (1, 0), "on screen, but nobody looks");
        h.tab("a", u, Some(true), T + 21 * min);
        h.tab("a", u, Some(true), T + 22 * min);
        assert_eq!(n(&h), (1, 1));
        h.tab("old", u, None, T + 60 * min);
        assert_eq!(n(&h), (1, 1), "a start is no leaving");
        h.tab("old", u, Some(true), T + 60 * min);
        assert_eq!(n(&h), (1, 2));
        h.tab("p", "flux://newtab", Some(true), T);
        assert_eq!(h.sites.len(), 1);
        h.clear();
        assert!(h.sites.is_empty() && h.tabs.is_empty());
    }

    #[test]
    fn kept_forgotten_and_limited() {
        let mut h = Habits::default();
        for i in 0..MOST + 5 {
            h.seen(&format!("s{i}.com"), false, T + i as i64 * DAY_MS);
        }
        assert_eq!(h.sites.len(), MOST);
        assert!(!h.sites.contains_key("s0.com"), "the oldest goes");
        assert_eq!(Habits::load(&h.json()).sites, h.sites);
        h.dirty = false;
        h.forget(|s| s == "s9.com");
        assert!(h.dirty && !h.sites.contains_key("s9.com"));
        assert!(Habits::load("nonsense").sites.is_empty());
    }
}
