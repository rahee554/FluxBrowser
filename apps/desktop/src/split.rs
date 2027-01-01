//! Split view (OD-037): several tabs side by side. Pure state: which tab is where, and the rectangles that follow.
//! `browser.rs` keeps the splits in step with the tabs; `webviews.rs` places the pages.
use crate::{
    browser::{is_chrome_page, Browser, AGENT_SPACE, LOCKED},
    model::{new_id, Tab, TabState},
};
use serde::{Deserialize, Serialize};

/// Each visible page costs as much as a tab in front.
pub const MOST: usize = 6;
/// Between two tiles, where the edge can be dragged (logical px).
pub const GAP: f64 = 6.0;
/// The bar of a tile, which always names its site.
pub const BAR: f64 = 28.0;
/// No edge can be dragged so far that a tile gets smaller than this share of its row or column.
const LEAST: f64 = 0.1;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    /// Parts from left to right.
    Row,
    /// Parts from top to bottom.
    Column,
}

/// The ready arrangements. Tabs fill them in their order.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Columns,
    Rows,
    /// One large tile on the left, the others under each other beside it.
    Main,
    /// The same with the large one on the right.
    MainRight,
    /// One large tile at the top, the others side by side below it.
    Top,
    Grid,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Node {
    Tile { tab: String },
    Parts { dir: Dir, parts: Vec<Part> },
}

/// `share`: of the length of its row or column. All of one add up to 1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Part {
    pub share: f64,
    pub node: Node,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Split {
    pub id: String,
    pub workspace_id: String,
    pub root: Node,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Where a tab is: the whole tile, its bar at the top included.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub tab: String,
    pub rect: Rect,
}

impl Side {
    fn dir(self) -> Dir {
        match self {
            Self::Left | Self::Right => Dir::Row,
            Self::Top | Self::Bottom => Dir::Column,
        }
    }

    fn first(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

impl Dir {
    fn other(self) -> Self {
        match self {
            Self::Row => Self::Column,
            Self::Column => Self::Row,
        }
    }
}

impl Layout {
    fn main_dir(self) -> Dir {
        match self {
            Self::Top => Dir::Column,
            _ => Dir::Row,
        }
    }
}

fn tile(tab: &str) -> Node {
    Node::Tile { tab: tab.into() }
}

/// Parts of equal size. A single one stands for itself.
fn even(dir: Dir, nodes: Vec<Node>) -> Node {
    if nodes.len() == 1 {
        return nodes.into_iter().next().unwrap_or_else(|| tile(""));
    }
    let share = 1.0 / nodes.len().max(1) as f64;
    let parts = nodes.into_iter().map(|node| Part { share, node }).collect();
    Node::Parts { dir, parts }
}

fn level(parts: &mut [Part]) {
    let sum: f64 = parts.iter().map(|p| p.share).sum();
    let n = parts.len() as f64;
    for p in parts {
        p.share = if sum > 0.0 { p.share / sum } else { 1.0 / n };
    }
}

impl Node {
    fn tabs_into<'a>(&'a self, v: &mut Vec<&'a str>) {
        match self {
            Self::Tile { tab } => v.push(tab),
            Self::Parts { parts, .. } => parts.iter().for_each(|p| p.node.tabs_into(v)),
        }
    }

    /// Puts `new` beside the tile of `at`. In a row that runs the same way it becomes one more part, which takes half of
    /// the room of its neighbour; otherwise the tile is divided.
    fn put(&mut self, at: &str, side: Side, new: &str) -> bool {
        if let Self::Tile { tab } = self {
            if tab != at {
                return false;
            }
            let (a, b) = (tile(tab), tile(new));
            let both = if side.first() { vec![b, a] } else { vec![a, b] };
            *self = even(side.dir(), both);
            return true;
        }
        let Self::Parts { dir, parts } = self else {
            return false;
        };
        let here = parts
            .iter()
            .position(|p| matches!(&p.node, Self::Tile { tab } if tab == at));
        if let (Some(i), true) = (here, *dir == side.dir()) {
            let share = parts[i].share / 2.0;
            parts[i].share = share;
            let node = tile(new);
            parts.insert(i + usize::from(!side.first()), Part { share, node });
            return true;
        }
        parts.iter_mut().any(|p| p.node.put(at, side, new))
    }

    /// Without that tab. None: nothing is left. A row with one part becomes that part, and a row in a row dissolves.
    fn without(self, gone: &str) -> Option<Self> {
        let Self::Parts { dir, parts } = self else {
            return (!matches!(&self, Self::Tile { tab } if tab == gone)).then_some(self);
        };
        let mut left: Vec<Part> = vec![];
        for p in parts {
            let share = p.share;
            match p.node.without(gone) {
                Some(Self::Parts { dir: d, parts }) if d == dir => {
                    left.extend(parts.into_iter().map(|q| Part {
                        share: q.share * share,
                        node: q.node,
                    }));
                }
                Some(node) => left.push(Part { share, node }),
                None => {}
            }
        }
        level(&mut left);
        match left.len() {
            0 => None,
            1 => left.pop().map(|p| p.node),
            _ => Some(Self::Parts { dir, parts: left }),
        }
    }

    /// Every tile gets the tab that `f` gives for its own.
    fn rename(&mut self, f: &impl Fn(&str) -> Option<String>) {
        match self {
            Self::Tile { tab } => {
                if let Some(n) = f(tab) {
                    *tab = n;
                }
            }
            Self::Parts { parts, .. } => parts.iter_mut().for_each(|p| p.node.rename(f)),
        }
    }

    fn at_path(&mut self, path: &[usize]) -> Option<&mut Self> {
        let Some((i, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Self::Parts { parts, .. } => parts.get_mut(*i)?.node.at_path(rest),
            Self::Tile { .. } => None,
        }
    }

    fn place(&self, r: Rect, tiles: &mut Vec<Tile>) {
        let (dir, parts) = match self {
            Self::Tile { tab } => {
                let tab = tab.clone();
                return tiles.push(Tile { tab, rect: r });
            }
            Self::Parts { dir, parts } => (*dir, parts),
        };
        let row = dir == Dir::Row;
        let gaps = GAP * parts.len().saturating_sub(1) as f64;
        let length = (if row { r.w } else { r.h } - gaps).max(0.0);
        let mut from = if row { r.x } else { r.y };
        for p in parts {
            let len = p.share * length;
            let part = match row {
                true => Rect {
                    x: from,
                    w: len,
                    ..r
                },
                false => Rect {
                    y: from,
                    h: len,
                    ..r
                },
            };
            p.node.place(part, tiles);
            from += len + GAP;
        }
    }

    /// Of a saved file: shares that make sense, no empty row, no tab twice, not too many tiles.
    fn valid(&self) -> bool {
        fn ok(n: &Node, depth: usize) -> bool {
            match n {
                Node::Tile { tab } => !tab.is_empty(),
                Node::Parts { parts, .. } => {
                    let sum: f64 = parts.iter().map(|p| p.share).sum();
                    let real = |p: &Part| p.share.is_finite() && p.share > 0.0;
                    depth < MOST
                        && parts.len() >= 2
                        && (sum - 1.0).abs() < 0.01
                        && parts.iter().all(|p| real(p) && ok(&p.node, depth + 1))
                }
            }
        }
        let mut t = vec![];
        self.tabs_into(&mut t);
        let n = t.len();
        t.sort_unstable();
        t.dedup();
        ok(self, 0) && t.len() == n && (2..=MOST).contains(&n)
    }
}

impl Split {
    /// None with fewer than two tabs, too many, or one twice.
    pub fn new(id: String, workspace_id: String, tabs: &[String], layout: Layout) -> Option<Self> {
        let mut all: Vec<Node> = tabs.iter().map(|t| tile(t)).collect();
        if !(2..=MOST).contains(&all.len()) {
            return None;
        }
        let root = match layout {
            Layout::Columns => even(Dir::Row, all),
            Layout::Rows => even(Dir::Column, all),
            Layout::Main | Layout::MainRight | Layout::Top => {
                let rest = all.split_off(1);
                let (large, dir) = (all.remove(0), layout.main_dir());
                let mut two = vec![large, even(dir.other(), rest)];
                if layout == Layout::MainRight {
                    two.reverse();
                }
                let mut root = even(dir, two);
                if let Node::Parts { parts, .. } = &mut root {
                    let first = if layout == Layout::MainRight {
                        0.4
                    } else {
                        0.6
                    };
                    (parts[0].share, parts[1].share) = (first, 1.0 - first);
                }
                root
            }
            Layout::Grid => {
                let below = all.split_off(all.len().div_ceil(2));
                even(
                    Dir::Column,
                    vec![even(Dir::Row, all), even(Dir::Row, below)],
                )
            }
        };
        let s = Self {
            id,
            workspace_id,
            root,
        };
        s.root.valid().then_some(s)
    }

    pub fn valid(&self) -> bool {
        self.root.valid()
    }

    /// From left to right and top to bottom, as they are drawn.
    pub fn tabs(&self) -> Vec<&str> {
        let mut v = vec![];
        self.root.tabs_into(&mut v);
        v
    }

    pub fn has(&self, tab: &str) -> bool {
        self.tabs().contains(&tab)
    }

    pub fn add(&mut self, at: &str, side: Side, tab: &str) -> bool {
        self.tabs().len() < MOST && !self.has(tab) && self.root.put(at, side, tab)
    }

    /// False: fewer than two tiles are left, so this is no split any more.
    pub fn take_out(&mut self, tab: &str) -> bool {
        let root = std::mem::replace(&mut self.root, tile(""));
        self.root = root.without(tab).unwrap_or_else(|| tile(""));
        self.tabs().len() >= 2
    }

    /// The same tile with another tab.
    pub fn rename(&mut self, tab: &str, new: &str) {
        fn walk(n: &mut Node, tab: &str, new: &str) {
            match n {
                Node::Tile { tab: t } if t == tab => *t = new.into(),
                Node::Tile { .. } => {}
                Node::Parts { parts, .. } => {
                    parts.iter_mut().for_each(|p| walk(&mut p.node, tab, new))
                }
            }
        }
        walk(&mut self.root, tab, new);
    }

    /// A tile to another side of another one.
    pub fn shift(&mut self, tab: &str, at: &str, side: Side) -> bool {
        if tab == at || !self.has(tab) || !self.has(at) {
            return false;
        }
        let mut s = self.clone();
        s.take_out(tab);
        let done = s.root.put(at, side, tab);
        if done {
            *self = s;
        }
        done
    }

    /// Moves the edge after part `at` by `share`; None makes all parts of that row or column equal.
    pub fn drag(&mut self, path: &[usize], at: usize, share: Option<f64>) -> bool {
        let Some(Node::Parts { parts, .. }) = self.root.at_path(path) else {
            return false;
        };
        if at + 1 >= parts.len() {
            return false;
        }
        let Some(by) = share else {
            let n = parts.len() as f64;
            parts.iter_mut().for_each(|p| p.share = 1.0 / n);
            return true;
        };
        if !by.is_finite() {
            return false;
        }
        let both = parts[at].share + parts[at + 1].share;
        let least = LEAST.min(both / 2.0);
        let first = (parts[at].share + by).clamp(least, both - least);
        (parts[at].share, parts[at + 1].share) = (first, both - first);
        true
    }

    /// The interface draws the same tree with the sizes above, so it needs no places from here.
    pub fn places(&self, area: Rect) -> Vec<Tile> {
        let mut tiles = vec![];
        self.root.place(area, &mut tiles);
        tiles
    }
}

type R<T> = Result<T, String>;

impl Browser {
    /// What a file says is only used if it makes sense.
    pub(crate) fn check_splits(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let mut all = std::mem::take(&mut self.splits);
        all.retain(|s| {
            s.valid()
                && self.workspaces.iter().any(|w| w.id == s.workspace_id)
                && s.tabs().iter().all(|t| seen.insert(t.to_string()))
        });
        self.splits = all;
    }

    pub fn split_of(&self, tab: &str) -> Option<&Split> {
        self.splits.iter().find(|s| s.has(tab))
    }

    /// The tabs that are visible now: the one in front, and those beside it. A locked tab stands alone, so that the lock
    /// is all there is to see.
    pub fn on_screen(&self) -> Vec<&str> {
        let Some(front) = self.active_tab_id.as_deref() else {
            return vec![];
        };
        match self.split_of(front).filter(|_| !self.tab_locked(front)) {
            Some(s) => s.tabs(),
            None => vec![front],
        }
    }

    pub fn is_on_screen(&self, tab: &str) -> bool {
        self.on_screen().contains(&tab)
    }

    /// The tab strip as the keys see it: a split counts as one, as its tile that was used last.
    pub fn strip(&self) -> Vec<String> {
        let last = |s: &Split| {
            let tabs = self.tabs.iter().filter(|t| s.has(&t.id));
            // On a tie the first one, as `stripTabs` of the interface has it: `min_by_key` keeps that one.
            let front = |t: &Tab| Some(&t.id) == self.active_tab_id.as_ref();
            tabs.min_by_key(|t| (!front(t), std::cmp::Reverse(t.last_active_at)))
                .map(|t| t.id.clone())
        };
        self.tabs
            .iter()
            .filter(|t| t.workspace_id == self.active_workspace_id)
            .filter(|t| {
                self.split_of(&t.id)
                    .is_none_or(|s| last(s).as_ref() == Some(&t.id))
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// The tabs, and those that share a split with one of them: a split is pinned and grouped as one.
    pub(crate) fn with_split(&self, ids: &[String]) -> Vec<String> {
        let mut all = ids.to_vec();
        for s in &self.splits {
            if ids.iter().any(|t| s.has(t)) {
                all.extend(s.tabs().into_iter().map(String::from));
            }
        }
        all
    }

    /// The secret profile is never side by side with anything else.
    fn may_share(&self, a: &Tab, b: &Tab) -> R<()> {
        if self.is_secret_tab(a) != self.is_secret_tab(b) {
            return Err("Tabs of the secret profile cannot be shown beside others".into());
        }
        if self.tab_locked(&a.id) {
            return Err(LOCKED.into());
        }
        if a.workspace_id != b.workspace_id || a.workspace_id == AGENT_SPACE {
            return Err("Only tabs of one workspace can be shown side by side".into());
        }
        Ok(())
    }

    pub fn split_make(&mut self, ids: &[String], layout: Layout, now: i64) -> R<()> {
        let mut ids: Vec<String> = ids.to_vec();
        let mut seen = std::collections::HashSet::new();
        ids.retain(|t| seen.insert(t.clone()));
        let tabs: Vec<&Tab> = ids.iter().filter_map(|t| self.tab(t)).collect();
        if tabs.len() != ids.len() {
            return Err("Unknown tab".into());
        }
        let first = *tabs.first().ok_or("Choose two tabs or more")?;
        for t in &tabs {
            self.may_share(first, t)?;
        }
        let ws = first.workspace_id.clone();
        let s = Split::new(new_id(), ws, &ids, layout)
            .ok_or(format!("A split shows two to {MOST} tabs"))?;
        for t in &ids {
            self.split_take_out(t);
        }
        self.splits.push(s);
        self.dirty = true;
        // The one the user works in keeps the keyboard.
        if !self.active_tab_id.as_ref().is_some_and(|a| ids.contains(a)) {
            self.activate(&ids[0], now);
        }
        Ok(())
    }

    /// Shows `tab` beside `at`, which may be in a split already. Also moves a tile within its split.
    pub fn split_add(&mut self, tab: &str, at: &str, side: Side, now: i64) -> R<()> {
        let (a, b) = self.tab(at).zip(self.tab(tab)).ok_or("Unknown tab")?;
        self.may_share(a, b)?;
        if tab == at {
            return Err("A tab can be in a split once".into());
        }
        if let Some(i) = self.splits.iter().position(|s| s.has(at)) {
            if self.splits[i].has(tab) {
                self.splits[i].shift(tab, at, side);
            } else {
                if self.splits[i].tabs().len() >= MOST {
                    return Err(format!("A split shows at most {MOST} tabs"));
                }
                self.split_take_out(tab);
                // Its old split may have been dropped from the list.
                if let Some(s) = self.splits.iter_mut().find(|s| s.has(at)) {
                    s.add(at, side, tab);
                }
            }
        } else {
            let ws = a.workspace_id.clone();
            let mut two = [at.to_string(), tab.to_string()];
            if side.first() {
                two.reverse();
            }
            let layout = match side.dir() {
                Dir::Row => Layout::Columns,
                Dir::Column => Layout::Rows,
            };
            let s = Split::new(new_id(), ws, &two, layout).ok_or("This cannot be split")?;
            self.split_take_out(tab);
            self.splits.push(s);
        }
        self.dirty = true;
        self.activate(tab, now);
        Ok(())
    }

    /// `tab` takes the place of `at`. Within one split the two change places; otherwise `at` leaves it and stays open.
    pub fn split_swap(&mut self, tab: &str, at: &str, now: i64) -> R<()> {
        let (a, b) = self.tab(at).zip(self.tab(tab)).ok_or("Unknown tab")?;
        self.may_share(a, b)?;
        let id = self.split_of(at).ok_or("That tab is not in a split")?;
        let (id, both) = (id.id.clone(), id.has(tab));
        if !both {
            self.split_take_out(tab);
        }
        if let Some(s) = self.splits.iter_mut().find(|s| s.id == id) {
            s.root.rename(&|t| match t {
                t if t == at => Some(tab.into()),
                t if t == tab => Some(at.into()),
                _ => None,
            });
        }
        self.dirty = true;
        self.activate(tab, now);
        Ok(())
    }

    /// A ready arrangement with `count` places for the tab in front. The tabs of its split come first, then those used
    /// last, then new ones. Tabs without a place leave the split and stay open.
    pub fn split_pick(&mut self, layout: Layout, count: usize, now: i64) -> R<()> {
        let front = self.active_tab_id.clone().ok_or("No tab is open")?;
        if !(2..=MOST).contains(&count) {
            return Err(format!("A split shows two to {MOST} tabs"));
        }
        let mut ids: Vec<String> = match self.split_of(&front) {
            Some(s) => s.tabs().iter().map(|t| t.to_string()).collect(),
            None => vec![front.clone()],
        };
        // The one in front always keeps a place.
        let mut dropped = vec![];
        while ids.len() > count {
            let i = ids.iter().rposition(|t| *t != front).unwrap_or(0);
            dropped.push(ids.remove(i));
        }
        let me = self.tab(&front).ok_or("Unknown tab")?;
        // Before any tab is made for it: whether this one can be in a split at all.
        self.may_share(me, me)?;
        let secret = self.is_secret_tab(me);
        let mut more: Vec<&Tab> = self
            .tabs
            .iter()
            .filter(|t| !ids.contains(&t.id) && self.split_of(&t.id).is_none())
            .filter(|t| !is_chrome_page(&t.url) && self.may_share(me, t).is_ok())
            .collect();
        more.sort_by_key(|t| std::cmp::Reverse(t.last_active_at));
        let more: Vec<String> = more.into_iter().map(|t| t.id.clone()).collect();
        ids.extend(more.into_iter().take(count - ids.len()));
        // A new tab belongs to the space in front, which is not the profile of a visitor from the secret one.
        let space = self.space_owner(&self.active_workspace_id);
        if ids.len() < count && secret && space.map(|s| &s.id) != self.secret().map(|s| &s.id) {
            return Err("There are not enough tabs of the secret profile for this".into());
        }
        while ids.len() < count {
            ids.push(self.new_tab(None, None, None, None, now)?);
        }
        self.activate(&front, now);
        self.split_make(&ids, layout, now)?;
        // Those without a place stand alone, not split among themselves.
        for t in &dropped {
            self.split_take_out(t);
        }
        Ok(())
    }

    /// The tab stays open.
    pub fn split_take_out(&mut self, tab: &str) {
        let n = self.splits.len();
        self.splits.retain_mut(|s| !s.has(tab) || s.take_out(tab));
        self.dirty |= n != self.splits.len();
        self.dirty = true;
    }

    pub fn split_end(&mut self, id: &str) {
        self.splits.retain(|s| s.id != id);
        self.dirty = true;
    }

    pub fn split_drag(&mut self, id: &str, path: &[usize], at: usize, share: Option<f64>) {
        if let Some(s) = self.splits.iter_mut().find(|s| s.id == id) {
            self.dirty |= s.drag(path, at, share);
        }
    }

    /// Another arrangement of the same tabs.
    pub fn split_layout(&mut self, id: &str, layout: Layout) {
        if let Some(s) = self.splits.iter_mut().find(|s| s.id == id) {
            let tabs: Vec<String> = s.tabs().iter().map(|t| t.to_string()).collect();
            if let Some(n) = Split::new(s.id.clone(), s.workspace_id.clone(), &tabs, layout) {
                *s = n;
                self.dirty = true;
            }
        }
    }

    /// Brings splits in step with the tabs, whatever happened to those: closed, moved, locked. And the state of every tab
    /// with what is visible. Before each reconcile of the pages.
    pub fn splits_tidy(&mut self, now: i64) {
        if !self.splits.is_empty() {
            let mut all = std::mem::take(&mut self.splits);
            let before = all.clone();
            all.retain_mut(|s| {
                let gone: Vec<String> = s
                    .tabs()
                    .into_iter()
                    .filter(|id| {
                        self.tab(id)
                            .is_none_or(|t| t.workspace_id != s.workspace_id)
                    })
                    .map(String::from)
                    .collect();
                gone.iter().all(|t| s.take_out(t)) && {
                    let secret = |id: &&str| self.tab(id).is_some_and(|t| self.is_secret_tab(t));
                    let n = s.tabs().iter().filter(|t| secret(t)).count();
                    n == 0 || n == s.tabs().len()
                }
            });
            for s in &all {
                self.stand_together(s);
            }
            self.dirty |= all != before;
            self.splits = all;
        }
        let front: Vec<String> = self.on_screen().iter().map(|t| t.to_string()).collect();
        for id in &front {
            let locked = self.tab_locked(id);
            let Some(t) = self.tabs.iter_mut().find(|t| t.id == *id) else {
                continue;
            };
            t.state = match t.state {
                s if locked => s,
                s if s.is_background() => TabState::Active,
                TabState::Unloaded | TabState::Suspended | TabState::Idle => {
                    t.thumb = None;
                    match is_chrome_page(&t.url) {
                        true => TabState::Active,
                        false => TabState::Loading,
                    }
                }
                s => s,
            };
        }
        // The tile that had the keyboard stays the one used last: the others of its split are stamped before it.
        let used: Vec<(String, i64)> = self
            .splits
            .iter()
            .flat_map(|s| {
                let tabs = s.tabs();
                let times = tabs.iter().filter_map(|t| self.tab(t));
                let last = times.map(|t| t.last_active_at).max().unwrap_or(now);
                tabs.into_iter().map(move |t| (t.to_string(), last))
            })
            .collect();
        for t in &mut self.tabs {
            if t.state == TabState::Active && !front.contains(&t.id) {
                t.state = TabState::Background;
                let tile = used.iter().find(|u| u.0 == t.id);
                t.last_active_at = tile.map_or(now, |u| now.min(u.1 - 1));
            }
        }
    }

    /// The tabs of a split are one item in the tab strip: next to each other and in one group.
    fn stand_together(&mut self, s: &Split) {
        let at: Vec<usize> = (0..self.tabs.len())
            .filter(|&i| s.has(&self.tabs[i].id))
            .collect();
        let (Some(&first), Some(&last)) = (at.first(), at.last()) else {
            return;
        };
        let (group, pinned) = (self.tabs[first].group_id.clone(), self.tabs[first].pinned);
        let near = self.tabs[first..=last]
            .iter()
            .filter(|t| t.workspace_id == s.workspace_id)
            .all(|t| s.has(&t.id) && t.group_id == group && t.pinned == pinned);
        if near {
            return;
        }
        let mut v = vec![];
        for i in at.into_iter().rev() {
            let mut t = self.tabs.remove(i);
            (t.group_id, t.pinned) = (group.clone(), pinned);
            v.insert(0, t);
        }
        for t in v.into_iter().rev() {
            self.tabs.insert(first, t);
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 80.0,
        w: 1206.0,
        h: 806.0,
    };

    fn split(n: usize, l: Layout) -> Split {
        let tabs: Vec<String> = (0..n).map(|i| format!("t{i}")).collect();
        Split::new("s".into(), "w".into(), &tabs, l).unwrap()
    }

    /// Tiles lie inside the area, do not touch each other, and leave nothing out but the gaps.
    fn sound(s: &Split) {
        assert!(s.valid(), "{s:?}");
        let t = s.places(AREA);
        assert_eq!(t.len(), s.tabs().len());
        for (i, a) in t.iter().enumerate() {
            let r = a.rect;
            assert!(r.w > 0.0 && r.h > 0.0, "{t:?}");
            assert!(r.x >= AREA.x && r.x + r.w <= AREA.x + AREA.w + 0.01);
            assert!(r.y >= AREA.y && r.y + r.h <= AREA.y + AREA.h + 0.01);
            for b in &t[i + 1..] {
                let q = b.rect;
                let apart =
                    r.x + r.w <= q.x || q.x + q.w <= r.x || r.y + r.h <= q.y || q.y + q.h <= r.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        // What is missing are the gaps, none of which is wider than it should be.
        let all: f64 = t.iter().map(|x| x.rect.w * x.rect.h).sum();
        let most = GAP * (AREA.w + AREA.h) * (t.len() - 1) as f64;
        let gaps = AREA.w * AREA.h - all;
        assert!(gaps > 0.0 && gaps < most, "{gaps}");
    }

    #[test]
    fn layouts_fill_the_area() {
        use Layout::*;
        for l in [Columns, Rows, Main, MainRight, Top, Grid] {
            for n in 2..=MOST {
                sound(&split(n, l));
            }
        }
        let t: Vec<String> = vec!["a".into()];
        assert!(Split::new("s".into(), "w".into(), &t, Layout::Rows).is_none());
        let same = ["a".to_string(), "a".to_string()];
        assert!(Split::new("s".into(), "w".into(), &same, Layout::Rows).is_none());
        let tiles = split(2, Layout::Columns).places(AREA);
        assert_eq!((tiles[0].rect.w, tiles[1].rect.x), (600.0, 606.0));
    }

    #[test]
    fn tabs_come_and_go() {
        let mut s = split(2, Layout::Columns);
        assert!(s.add("t1", Side::Right, "x")); // the same way: one more column
        assert_eq!(s.tabs(), ["t0", "t1", "x"]);
        assert!(s.add("t0", Side::Bottom, "y")); // across: the tile is divided
        assert_eq!(s.tabs(), ["t0", "y", "t1", "x"]);
        sound(&s);
        assert!(!s.add("t0", Side::Left, "x"), "already there");
        assert!(!s.add("nobody", Side::Left, "z"));
        assert!(s.add("x", Side::Top, "5") && s.add("x", Side::Left, "6"));
        assert!(!s.add("x", Side::Left, "7"), "not more than six");
        sound(&s);
        for t in ["t0", "x", "5", "6"] {
            assert!(s.take_out(t));
            sound(&s);
        }
        assert!(!s.take_out("y"), "one tab is no split");
    }

    #[test]
    fn a_row_in_a_row_dissolves() {
        let mut s = split(2, Layout::Columns);
        s.add("t1", Side::Bottom, "b");
        s.add("b", Side::Right, "c"); // t0 | (t1 / (b | c))
        assert!(s.take_out("t1")); // t0 | b | c
        let Node::Parts { dir, parts } = &s.root else {
            panic!("{s:?}")
        };
        assert_eq!((*dir, parts.len()), (Dir::Row, 3));
        sound(&s);
    }

    #[test]
    fn a_tile_moves_to_another_side() {
        let mut s = split(3, Layout::Columns);
        assert!(s.shift("t0", "t2", Side::Bottom));
        assert_eq!(s.tabs(), ["t1", "t2", "t0"]);
        sound(&s);
        let before = s.clone();
        assert!(!s.shift("t0", "t0", Side::Left) && !s.shift("t0", "no", Side::Left));
        assert_eq!(s, before);
        let mut two = split(2, Layout::Columns);
        assert!(two.shift("t0", "t1", Side::Right));
        assert_eq!(two.tabs(), ["t1", "t0"]);
        sound(&two);
    }

    #[test]
    fn edges_move_share_between_two_neighbours() {
        let mut s = split(3, Layout::Columns);
        assert!(s.drag(&[], 0, Some(0.1)));
        sound(&s);
        let w = |s: &Split| s.places(AREA).iter().map(|t| t.rect.w).collect::<Vec<_>>();
        let v = w(&s);
        assert!(v[0] > v[2] && v[1] < v[2], "{v:?}");
        assert!(s.drag(&[], 0, Some(9.0)), "stops before the tile is gone");
        sound(&s);
        assert!(w(&s)[1] > 100.0);
        assert!(s.drag(&[], 1, None));
        assert!((w(&s)[0] - w(&s)[1]).abs() <= 1.0);
        for bad in [
            (&[][..], 2, Some(0.1)),
            (&[0][..], 0, Some(0.1)),
            (&[9][..], 0, None),
            (&[][..], 0, Some(f64::NAN)),
        ] {
            assert!(!s.drag(bad.0, bad.1, bad.2), "{bad:?}");
        }
    }

    #[test]
    fn a_damaged_file_is_not_used() {
        let part = |share: f64, t: &str| Part {
            share,
            node: tile(t),
        };
        let bad = |parts: Vec<Part>| {
            let root = Node::Parts {
                dir: Dir::Row,
                parts,
            };
            !Split {
                id: "s".into(),
                workspace_id: "w".into(),
                root,
            }
            .valid()
        };
        assert!(bad(vec![]) && bad(vec![part(1.0, "a")]));
        assert!(bad(vec![part(0.5, "a"), part(0.5, "a")]));
        assert!(bad(vec![part(5.0, "a"), part(0.5, "b")]));
        assert!(bad(vec![part(f64::NAN, "a"), part(0.5, "b")]));
        assert!(bad(vec![part(1.5, "a"), part(-0.5, "b")]));
        assert!(!bad(vec![part(0.5, "a"), part(0.5, "b")]));
        // Written and read again it is the same.
        let s = split(5, Layout::Main);
        let back: Split = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    /// A browser with web tabs a, b, c, d; `a` is in front.
    fn four() -> (Browser, Vec<String>) {
        let mut b = Browser::default();
        let ids: Vec<String> = ["a", "b", "c", "d"]
            .iter()
            .map(|n| {
                b.new_tab(Some(&format!("{n}.com")), None, None, None, 1)
                    .unwrap()
            })
            .collect();
        for t in &ids {
            b.activate(t, 2);
            b.set_loading(t, false);
        }
        b.activate(&ids[0], 3);
        b.splits_tidy(3);
        (b, ids)
    }

    fn states(b: &Browser) -> Vec<TabState> {
        b.tabs.iter().map(|t| t.state).collect()
    }

    #[test]
    fn a_split_is_shown_and_left_like_one_tab() {
        use TabState::{Active, Background};
        let (mut b, t) = four();
        assert_eq!(b.on_screen(), [&t[0]]);
        b.split_make(&[t[0].clone(), t[2].clone()], Layout::Columns, 4)
            .unwrap();
        b.splits_tidy(4);
        // They stand together now, and both are in front; the keyboard stays where it was.
        assert_eq!(b.active_tab_id.as_ref(), Some(&t[0]));
        assert_eq!(b.tabs[1].id, t[2]);
        assert_eq!(states(&b), [Active, Active, Background, Background]);
        // The keys see one item, and it is the tile used last.
        assert_eq!(b.strip(), [&*t[0], &*t[1], &*t[3]]);
        b.activate(&t[2], 5);
        b.splits_tidy(5);
        assert_eq!(b.strip(), [&*t[2], &*t[1], &*t[3]]);
        b.activate(&t[1], 6);
        b.splits_tidy(6);
        assert_eq!(states(&b), [Background, Background, Active, Background]);
        assert_eq!(b.strip()[0], t[2]);
        // Nothing puts a visible tab to sleep.
        b.activate(&t[2], 7);
        b.splits_tidy(7);
        assert!(!b.set_idle(&t[0], None));
        b.set_saver_state(&t[0], TabState::Frozen);
        assert_eq!(b.tab(&t[0]).unwrap().state, Active);
        assert!(!b.idle_due(i64::MAX / 2, &[]).contains(&t[0]));
        b.set_loading(&t[0], true);
        b.set_loading(&t[0], false);
        assert_eq!(b.tab(&t[0]).unwrap().state, Active);
    }

    #[test]
    fn a_split_follows_its_tabs() {
        let (mut b, t) = four();
        b.split_add(&t[1], &t[0], Side::Left, 4).unwrap();
        assert_eq!(b.on_screen(), [&t[1], &t[0]]);
        b.split_add(&t[2], &t[0], Side::Bottom, 5).unwrap();
        assert_eq!(b.active_tab_id.as_ref(), Some(&t[2]));
        // The one in front is closed: another tile of the same split takes its place.
        b.close_tabs(&[t[2].clone()], 6);
        b.splits_tidy(6);
        assert!(b.split_of(b.active_tab_id.as_ref().unwrap()).is_some());
        // To another workspace: it leaves the split, and one tab is no split.
        let w = b.create_workspace("W").unwrap();
        b.tabs
            .iter_mut()
            .find(|x| x.id == t[1])
            .unwrap()
            .workspace_id = w;
        b.splits_tidy(7);
        assert!(b.splits.is_empty());
        assert!(
            b.split_add(&t[1], &t[0], Side::Left, 8).is_err(),
            "two workspaces"
        );
        assert!(b
            .split_make(&[t[0].clone(), "x".into()], Layout::Rows, 8)
            .is_err());
        // A tab is in one split at most.
        b.split_make(&[t[0].clone(), t[3].clone()], Layout::Rows, 9)
            .unwrap();
        b.split_make(&[t[3].clone(), t[0].clone()], Layout::Columns, 9)
            .unwrap();
        assert_eq!(b.splits.len(), 1);
    }

    #[test]
    fn a_tab_takes_the_place_of_another() {
        let (mut b, t) = four();
        b.split_make(&t[0..2], Layout::Columns, 4).unwrap();
        b.split_swap(&t[0], &t[1], 5).unwrap();
        assert_eq!(b.on_screen(), [&t[1], &t[0]]);
        // From outside: the other one leaves, and stays open.
        b.split_swap(&t[3], &t[1], 6).unwrap();
        b.splits_tidy(6);
        assert_eq!(b.on_screen(), [&t[3], &t[0]]);
        assert_eq!(b.active_tab_id.as_ref(), Some(&t[3]));
        assert!(b.tab(&t[1]).is_some() && b.splits[0].valid());
        assert!(b.split_swap(&t[0], &t[1], 7).is_err(), "no split there");
    }

    #[test]
    fn a_link_opens_beside_its_page() {
        let (mut b, t) = four();
        b.activate(&t[0], 4);
        let new = b.open_linked(&t[0], "https://x.test/", true, 5).unwrap();
        b.split_add(&new, &t[0], Side::Right, 5).unwrap();
        b.splits_tidy(5);
        assert_eq!(b.on_screen(), [&t[0], &new]);
        assert_eq!(b.active_tab_id.as_ref(), Some(&new));
        assert_eq!(
            b.tab(&new).unwrap().session_id,
            b.tab(&t[0]).unwrap().session_id
        );
    }

    #[test]
    fn a_ready_layout_fills_its_places() {
        let (mut b, t) = four();
        b.activate(&t[2], 4);
        b.activate(&t[0], 5);
        // The one in front, then the one used before it.
        b.split_pick(Layout::Columns, 2, 6).unwrap();
        assert_eq!(b.on_screen(), [&t[0], &t[2]]);
        // More places than tabs: new ones, and the keyboard stays.
        b.split_pick(Layout::Grid, 6, 7).unwrap();
        b.splits_tidy(7);
        assert_eq!(
            (b.on_screen().len(), b.tabs.len(), b.splits.len()),
            (6, 6, 1)
        );
        assert_eq!(b.on_screen()[..2], [&t[0], &t[2]]);
        assert_eq!(b.active_tab_id.as_ref(), Some(&t[0]));
        // Fewer places: the rest stays open, the front one stays in it.
        b.activate(&t[3], 8);
        b.split_pick(Layout::Top, 2, 9).unwrap();
        assert!(b.on_screen().contains(&&*t[3]) && b.on_screen().len() == 2);
        assert_eq!(b.splits.len(), 1);
        assert_eq!(b.tabs.len(), 6);
        assert!(b.split_pick(Layout::Grid, 7, 9).is_err());
    }

    fn order(b: &Browser) -> Vec<&str> {
        b.tabs.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn a_split_is_pinned_and_grouped_as_one() {
        let (mut b, t) = four();
        b.split_make(&t[0..2], Layout::Columns, 4).unwrap();
        b.splits_tidy(4);
        let pinned = |b: &Browser| b.tabs.iter().map(|x| x.pinned).collect::<Vec<_>>();
        b.pin_tabs(&[t[1].clone()], true);
        b.splits_tidy(5);
        assert_eq!(pinned(&b), [true, true, false, false]);
        b.pin_tabs(&[t[1].clone()], false);
        b.splits_tidy(6);
        assert_eq!(pinned(&b), [false; 4]);
        let groups = |b: &Browser| b.tabs.iter().filter(|x| x.group_id.is_some()).count();
        let g = b.create_group("g", "#fff", &[t[1].clone()]);
        b.splits_tidy(7);
        assert_eq!(groups(&b), 2);
        b.assign_group(&[t[1].clone()], None).unwrap();
        b.splits_tidy(8);
        assert_eq!(groups(&b), 0);
        b.assign_group(&[t[1].clone()], Some(&g)).unwrap();
        b.splits_tidy(9);
        assert_eq!(groups(&b), 2);
    }

    #[test]
    fn a_split_moves_as_one() {
        let (mut b, t) = four();
        let [a, c, d, e] = [&t[0], &t[1], &t[2], &t[3]].map(String::as_str);
        b.split_make(&t[0..2], Layout::Columns, 4).unwrap();
        b.splits_tidy(4);
        // The second tile is dragged right past the next tab.
        b.move_tab(c, 2, None).unwrap();
        b.splits_tidy(5);
        assert_eq!(order(&b), [d, a, c, e]);
        b.move_tab(c, 0, None).unwrap();
        assert_eq!(order(&b), [a, c, d, e]);
        // Let go among its own tiles: nothing moves.
        b.move_tab(a, 1, None).unwrap();
        assert_eq!(order(&b), [a, c, d, e]);
        // Another tab never lands between the tiles, and gets past them either way.
        b.move_tab(d, 1, None).unwrap();
        assert_eq!(order(&b), [d, a, c, e]);
        b.move_tab(d, 1, None).unwrap();
        assert_eq!(order(&b), [a, c, d, e]);
        // The block takes the order of the tiles.
        b.split_swap(a, c, 6).unwrap();
        b.move_tab(a, 99, None).unwrap();
        assert_eq!(order(&b), [d, e, c, a]);
        assert!(b.move_tab(a, 0, Some(Some("no".into()))).is_err());
        assert_eq!(order(&b), [d, e, c, a]);
    }

    #[test]
    fn the_keys_come_back_to_the_tile_used_last() {
        let (mut b, t) = four();
        b.split_make(&t[0..2], Layout::Columns, 4).unwrap();
        b.splits_tidy(5);
        for (tile, now) in [(1, 10), (0, 20), (1, 30)] {
            b.activate(&t[tile], now);
            b.splits_tidy(now + 1);
            b.set_loading(&t[tile], false);
            b.activate(&t[2], now + 3);
            b.splits_tidy(now + 5);
            assert_eq!(b.strip()[0], t[tile]);
        }
        // On a tie the first of them, as the interface has it.
        for x in &mut b.tabs {
            x.last_active_at = 1;
        }
        assert_eq!(b.strip()[0], t[0]);
    }

    #[test]
    fn a_locked_front_tab_gets_no_new_tabs() {
        let (mut b, _) = four();
        let space = crate::model::ProfileSpace::unreadable();
        let sid = b.create_profile("S", None, None, space, 1).unwrap();
        let front = b.active_tab_id.clone().unwrap();
        b.tabs
            .iter_mut()
            .find(|x| x.id == front)
            .unwrap()
            .session_id = sid;
        let n = b.tabs.len();
        b.lock_secret(4);
        assert!(b.split_pick(Layout::Grid, 6, 5).is_err());
        assert_eq!(b.tabs.len(), n);
        // Unlocked, but a visitor in the main tabs: new tabs there would not be of its profile.
        b.unlock_secret(6);
        assert!(b.split_pick(Layout::Grid, 6, 7).is_err());
        assert_eq!(b.tabs.len(), n);
    }

    #[test]
    fn splits_come_back_after_a_restart() {
        let (mut b, t) = four();
        b.split_make(&t[1..4], Layout::Main, 4).unwrap();
        b.splits_tidy(4);
        let st = b.state(Default::default());
        let mut n = Browser::from_state(st.clone());
        assert_eq!(n.splits, b.splits);
        n.splits_tidy(5);
        assert_eq!(n.on_screen().len(), 3);
        // A file that does not fit its tabs, or no sense at all.
        let mut bad = st;
        bad.tabs.retain(|x| x.id == t[0] || x.id == t[1]);
        bad.splits[0].workspace_id = "gone".into();
        assert!(Browser::from_state(bad).splits.is_empty());
    }

    #[test]
    fn the_secret_profile_is_never_beside_others() {
        let (mut b, t) = four();
        b.split_make(&t[0..2], Layout::Columns, 4).unwrap();
        // One of them becomes a tab of it, by whatever way.
        let space = crate::model::ProfileSpace::unreadable();
        let sid = b.create_profile("S", None, None, space, 1).unwrap();
        b.unlock_secret(5);
        b.tabs.iter_mut().find(|x| x.id == t[1]).unwrap().session_id = sid;
        b.splits_tidy(5);
        assert!(b.splits.is_empty());
        assert!(b.split_add(&t[1], &t[0], Side::Left, 6).is_err());
        assert!(b.split_make(&t[0..2], Layout::Rows, 6).is_err());
    }
}
