//! Pure layout geometry and recent-entry logic for the Bento Start Menu.
use serde::{Deserialize, Serialize};
use smooth_shapes::{rect, Rect};

pub const GAP: f32 = 12.0;
pub const BAR: f32 = 48.0;
pub const START_W: f32 = 780.0;
pub const HERO_H: f32 = 150.0;
pub const ASIDE_W: f32 = 262.0;
pub const PAD: f32 = 14.0;
pub const HEAD_H: f32 = 40.0;
pub const TILE_H: f32 = 94.0;
pub const COLS: usize = 5;
pub const LEAST_ROWS: usize = 2;
pub const MOST_ROWS: usize = 3;
pub const NEW_HEAD: f32 = 24.0;
pub const MAIN_END: f32 = 10.0;
pub const RADIUS: f32 = 26.0;
pub const CARD_RADIUS: f32 = 22.0;
pub const FROM_BUTTON: f32 = 0.3;
pub const LATER_MS_PER_DIP: f32 = 0.16;
pub const RECENT_LIMIT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartPart {
    Hero,
    Now,
    Recent,
    Main,
    Account,
    Field,
    Settings,
    Power,
}

impl StartPart {
    pub const ALL: [StartPart; 8] = [
        StartPart::Hero,
        StartPart::Now,
        StartPart::Recent,
        StartPart::Main,
        StartPart::Account,
        StartPart::Field,
        StartPart::Settings,
        StartPart::Power,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BentoBody {
    Home,
    One,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartView {
    #[default]
    Home,
    Apps,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BentoPlace {
    pub rect: Rect,
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecentKind {
    App(String),
    File(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub name: String,
    pub kind: RecentKind,
}

pub fn main_h(rows: usize) -> f32 {
    HEAD_H + rows as f32 * TILE_H + NEW_HEAD + MAIN_END
}

pub fn bento_size(room: (f32, f32)) -> (f32, f32) {
    let whole = HERO_H + GAP + main_h(MOST_ROWS) + GAP + BAR;
    let h = if whole <= room.1 { whole } else { (main_h(MOST_ROWS) + GAP + BAR).min(room.1) };
    (START_W.min(room.0), h)
}

pub fn split(bounds: Rect, bar_first: bool) -> (Rect, Rect) {
    let body_h = (bounds.h - BAR - GAP).max(0.0);
    let (body_y, bar_y) = if bar_first { (bounds.y + BAR + GAP, bounds.y) } else { (bounds.y, bounds.y + body_h + GAP) };
    (rect(bounds.x, body_y, bounds.w, body_h), rect(bounds.x, bar_y, bounds.w, BAR))
}

pub fn bento_layout(bounds: Rect, body: BentoBody, bar_first: bool) -> Vec<(StartPart, BentoPlace)> {
    let (area, bar_area) = split(bounds, bar_first);
    let mut out = Vec::with_capacity(8);
    if body == BentoBody::One {
        out.push((StartPart::Main, BentoPlace { rect: area, radius: RADIUS }));
    } else {
        let hero = area.h >= HERO_H + GAP + main_h(LEAST_ROWS) - 1.0;
        let low = if hero { rect(area.x, area.y + HERO_H + GAP, area.w, area.h - HERO_H - GAP) } else { area };
        let wide = area.w - ASIDE_W - GAP;
        let aside = area.x + wide + GAP;
        if hero {
            out.push((StartPart::Hero, BentoPlace { rect: rect(area.x, area.y, wide, HERO_H), radius: RADIUS }));
            out.push((StartPart::Now, BentoPlace { rect: rect(aside, area.y, ASIDE_W, HERO_H), radius: RADIUS }));
        }
        out.push((StartPart::Recent, BentoPlace { rect: rect(aside, low.y, ASIDE_W, low.h), radius: RADIUS }));
        out.push((StartPart::Main, BentoPlace { rect: rect(area.x, low.y, wide, low.h), radius: RADIUS }));
    }
    let pill_r = BAR / 2.0;
    let power = bar_area.x + bar_area.w - BAR;
    let settings = power - GAP - BAR;
    let field = bar_area.x + BAR + GAP;
    out.push((StartPart::Account, BentoPlace { rect: rect(bar_area.x, bar_area.y, BAR, BAR), radius: pill_r }));
    out.push((StartPart::Field, BentoPlace { rect: rect(field, bar_area.y, settings - GAP - field, BAR), radius: pill_r }));
    out.push((StartPart::Settings, BentoPlace { rect: rect(settings, bar_area.y, BAR, BAR), radius: pill_r }));
    out.push((StartPart::Power, BentoPlace { rect: rect(power, bar_area.y, BAR, BAR), radius: pill_r }));
    out
}

pub fn below_head(island: Rect) -> Rect {
    rect(island.x + PAD, island.y + HEAD_H, island.w - 2.0 * PAD, island.h - HEAD_H - MAIN_END)
}

pub fn grid(island: Rect) -> Rect {
    let r = below_head(island);
    rect(r.x, r.y, r.w, ((r.h + 0.5) / TILE_H).floor().max(1.0) * TILE_H)
}

pub fn new_row(island: Rect, pins: usize) -> Option<(Rect, Rect)> {
    let r = below_head(island);
    let y = r.y + pins.div_ceil(COLS).max(1) as f32 * TILE_H;
    let row = rect(r.x, y + NEW_HEAD, r.w, TILE_H);
    (row.bottom() <= r.bottom() + 0.5).then_some((rect(r.x, y, r.w, NEW_HEAD), row))
}

pub fn tile(grid: Rect, i: usize, cols: usize) -> Rect {
    let w = grid.w / cols as f32;
    rect(grid.x + (i % cols) as f32 * w, grid.y + (i / cols) as f32 * TILE_H, w, TILE_H)
}

pub fn grid_content(pins: usize) -> f32 {
    pins.div_ceil(COLS) as f32 * TILE_H
}

pub fn way_in(_part: StartPart, r: Rect, from: Option<(f32, f32)>) -> ((f32, f32), f32) {
    match from {
        Some(b) => {
            let way = (b.0 - r.cx(), b.1 - r.cy());
            ((way.0 * FROM_BUTTON, way.1 * FROM_BUTTON), way.0.hypot(way.1) * LATER_MS_PER_DIP)
        }
        None => ((0.0, -22.0), 0.0),
    }
}

pub fn record_recent(list: &mut Vec<RecentEntry>, entry: RecentEntry) {
    list.retain(|e| e.kind != entry.kind);
    list.insert(0, entry);
    list.truncate(RECENT_LIMIT);
}

pub fn remove_recent(list: &mut Vec<RecentEntry>, index: usize) {
    if index < list.len() {
        list.remove(index);
    }
}

pub fn clear_recent(list: &mut Vec<RecentEntry>) {
    list.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: (f32, f32) = (1500.0, 900.0);

    fn inside(r: Rect, outer: Rect) -> bool {
        r.x >= outer.x - 0.01 && r.y >= outer.y - 0.01 && r.right() <= outer.right() + 0.01 && r.bottom() <= outer.bottom() + 0.01
    }

    fn apart(all: &[(StartPart, BentoPlace)]) -> bool {
        let touch = |a: Rect, b: Rect| a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
        all.iter().enumerate().all(|(i, a)| all[i + 1..].iter().all(|b| !touch(a.1.rect, b.1.rect)))
    }

    #[test]
    fn bento_islands_stand_apart_and_inside_for_both_edges() {
        for bar_first in [false, true] {
            let (w, h) = bento_size(ROOM);
            let bounds = rect(0.0, 0.0, w, h);
            let all = bento_layout(bounds, BentoBody::Home, bar_first);
            assert_eq!(all.len(), 8);
            assert!(apart(&all), "{all:?}");
            assert!(all.iter().all(|(_, p)| inside(p.rect, bounds)));
            let field = all.iter().find(|(p, _)| *p == StartPart::Field).unwrap().1.rect;
            let main = all.iter().find(|(p, _)| *p == StartPart::Main).unwrap().1.rect;
            assert_eq!(field.y < main.y, bar_first);
            let one = bento_layout(bounds, BentoBody::One, bar_first);
            assert_eq!(one.len(), 5);
            assert!(apart(&one));
        }
    }

    #[test]
    fn small_screen_drops_hero_and_keeps_pins() {
        let room = (1366.0 / 1.5 - 24.0, 768.0 / 1.5 - 80.0);
        let (w, h) = bento_size(room);
        assert!(w <= room.0 + 0.01 && h <= room.1 + 0.01);
        let all = bento_layout(rect(0.0, 0.0, w, h), BentoBody::Home, false);
        assert!(all.iter().all(|(p, _)| *p != StartPart::Hero && *p != StartPart::Now));
        let main = all.iter().find(|(p, _)| *p == StartPart::Main).unwrap().1.rect;
        assert!(grid(main).h >= 2.0 * TILE_H);
    }

    #[test]
    fn new_row_fits_only_when_pins_leave_space() {
        let (w, h) = bento_size(ROOM);
        let all = bento_layout(rect(0.0, 0.0, w, h), BentoBody::Home, false);
        let main = all.iter().find(|(p, _)| *p == StartPart::Main).unwrap().1.rect;
        let (head, row) = new_row(main, 10).unwrap();
        assert_eq!(head.y, grid(main).y + 2.0 * TILE_H);
        assert!(row.bottom() <= main.bottom() + 0.5);
        assert!(new_row(main, 11).is_none());
    }

    #[test]
    fn recent_entries_promote_dedup_and_trim() {
        let mut list = Vec::new();
        for i in 0..25 {
            record_recent(&mut list, RecentEntry { name: format!("App {i}"), kind: RecentKind::App(format!("id.{i}")) });
        }
        assert_eq!(list.len(), RECENT_LIMIT);
        assert_eq!(list[0].name, "App 24");
        record_recent(&mut list, RecentEntry { name: "App 10".into(), kind: RecentKind::App("id.10".into()) });
        assert_eq!(list.len(), RECENT_LIMIT);
        assert_eq!(list[0].name, "App 10");
        remove_recent(&mut list, 0);
        assert_eq!(list[0].name, "App 24");
        remove_recent(&mut list, 999);
        clear_recent(&mut list);
        assert!(list.is_empty());
    }
}
