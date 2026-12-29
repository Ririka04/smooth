//! Multi-island Bento Start Menu UI (PixelPerch design on Smooth's Glass & State).
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::applist::{self, Row};
use smooth_core::color::{rgb, Color};
use smooth_core::config::{Edge, StartAt};
use smooth_core::date::minutes;
use smooth_core::i18n::{capital, language_code, tr, weekday_short};
use smooth_core::start::Tile;
use smooth_core::start_bento::{
    self, grid_content, new_row, tile, COLS, HEAD_H, MAIN_END, PAD, RADIUS, TILE_H,
    RecentKind, StartPart, StartView,
};
use smooth_core::{rect, Rect};

const PLATE: f32 = 58.0;
const PLATE_ICON: f32 = 36.0;
const SMALL_PLATE: f32 = 32.0;
const RAIL_W: f32 = 34.0;
const PREVIEW_W: f32 = 236.0;
const RESULT_ROW: f32 = 48.0;
const RESULT_ROWS: usize = 7;
const LINE_H: f32 = 32.0;
const CARD_H: f32 = 210.0;
const RECENT_ROW: f32 = 46.0;
const FOLDER_DOCK_H: f32 = 52.0;
const APP_ROW: f32 = 48.0;
const LETTER_ROW: f32 = 34.0;
const APPS_COLS: usize = 3;

const FOLDERS: [(&str, &str); 4] = [
    ("Documents", "shell:Personal"),
    ("Downloads", "shell:Downloads"),
    ("Pictures", "shell:My Pictures"),
    ("Music", "shell:My Music"),
];

pub fn label_of(s: &'static str) -> &'static str {
    if language_code() == "vi" {
        match s {
            "Recently added" => return "Mới thêm gần đây",
            "Clear list" => return "Xóa hết",
            "What you open here is kept for next time" => return "Những gì bạn mở ở đây sẽ được lưu cho lần sau",
            "Start menu style" => return "Kiểu menu Start",
            "Bento" => return "Bento",
            "Classic" => return "Cổ điển",
            _ => {}
        }
    }
    tr(s)
}

pub fn bounds(st: &State, ctx: Ctx, anchor: Rect) -> Rect {
    let room = (ctx.w - 24.0, crate::layout::room(st, ctx) - 12.0);
    let (w, h) = start_bento::bento_size(room);
    if st.cfg.search.start_at == StartAt::Middle {
        let m = crate::layout::middle(ctx, (w, h));
        return rect(m.x, m.y.min(ctx.h - h - 12.0).max(12.0), w, h);
    }
    if st.cfg.search.start_at == StartAt::Button && st.cfg.bar.edge != Edge::Top {
        return crate::layout::above(st, ctx, anchor, (w, h), 10.0);
    }
    crate::layout::popover(st, ctx, anchor, (w, h))
}

fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    let s = &st.cfg.search;
    st.apps.iter().filter(|a| !s.hidden.contains(&a.id)).collect()
}

fn rows(st: &State) -> Vec<Row> {
    let apps: Vec<(&str, &str)> = listed(st).iter().map(|a| (a.name.as_str(), "")).collect();
    applist::rows(&apps, &st.open_folders)
}

pub fn letters(st: &State) -> Vec<(char, f32)> {
    let all = listed(st);
    let new_apps = new_apps_in(st, &all);
    let new_h = if new_apps.is_empty() { 0.0 } else { LETTER_ROW + new_apps.len().div_ceil(APPS_COLS) as f32 * APP_ROW };
    let mut exact = Vec::new();
    let mut cur_y = new_h;
    if new_h > 0.0 {
        exact.push(('★', 0.0));
    }
    let mut current_letter: Option<char> = None;
    let mut count = 0usize;
    for r in rows(st) {
        match r {
            Row::Letter(l) => {
                if current_letter.is_some() {
                    cur_y += count.div_ceil(APPS_COLS) as f32 * APP_ROW;
                }
                exact.push((l, cur_y));
                cur_y += LETTER_ROW;
                current_letter = Some(l);
                count = 0;
            }
            Row::App { .. } => count += 1,
            Row::Folder { .. } => {}
        }
    }
    exact
}

fn new_apps_in<'a>(st: &State, all: &[&'a smooth_platform::apps::App]) -> Vec<&'a smooth_platform::apps::App> {
    st.new_apps.iter().filter_map(|id| all.iter().find(|a| a.id == *id).copied()).collect()
}

fn contrast_ink(bg: Color) -> Color {
    if bg.contrast(rgb(0x101014)) >= bg.contrast(Color::WHITE) {
        rgb(0x101014)
    } else {
        Color::WHITE
    }
}

/// Tinted glass icon plate inspired by PixelPerch, adapting cleanly to Smooth's Dark & Light themes.
fn draw_plate(ui: &Ui, r: Rect, radius: f32, shade: Option<Color>, boosted: bool) {
    if !ui.p.sees(r.inset(-6.0, -6.0)) {
        return;
    }
    if ui.c.edge.is_some() {
        ui.plate(r, radius, ui.c.card);
        return;
    }
    let base = shade.unwrap_or(ui.c.text);
    if boosted {
        ui.p.glow(r.cx(), r.cy(), r.w * 0.95, base.alpha(if ui.c.dark { 0.34 } else { 0.22 }));
    }
    let (top, bottom, sheen, rim) = match (ui.c.dark, shade.is_some()) {
        (true, true) => (base.alpha(0.38), base.alpha(0.13), 0.09, base.alpha(0.32)),
        (true, false) => (base.alpha(0.16), base.alpha(0.06), 0.07, base.alpha(0.22)),
        (false, true) => (base.alpha(0.24), base.alpha(0.08), 0.35, base.alpha(0.28)),
        (false, false) => (base.alpha(0.09), base.alpha(0.03), 0.30, base.alpha(0.14)),
    };
    ui.p.fill_gradient(r, radius, &[(0.0, top), (1.0, bottom)], false);
    ui.p.fill(rect(r.x, r.y, r.w, r.h * 0.52), radius, Color::WHITE.alpha(sheen));
    ui.p.stroke(r, radius, 1.0, rim);
}

pub fn tile_icon(spot: Rect) -> Rect {
    rect(spot.cx() - PLATE / 2.0, spot.y + 6.0, PLATE, PLATE)
}

fn miniature(r: Rect, count: usize, i: usize) -> Rect {
    let size = if count <= 2 { 20.0 } else { 17.0 };
    let x = match (count, i) {
        (1, _) | (3, 2) => 0.0,
        (_, 0 | 2) => -10.5,
        _ => 10.5,
    };
    let y = if count <= 2 {
        0.0
    } else if i < 2 {
        -10.5
    } else {
        10.5
    };
    r.center(size, size).offset(x, y)
}

fn draw_app_plate(ui: &Ui, r: Rect, radius: f32, id: &str, icon_size: f32, boosted: bool) {
    let shade = ui.st.icon_shade(id);
    draw_plate(ui, r, radius, shade, boosted);
    ui.picture(&IconRef::App(id.into()), r.center(icon_size, icon_size));
}

pub fn paint_tile(ui: &Ui, r: Rect, tile: &Tile, group: Option<&str>) {
    let q = r.inset(4.0, 2.0);
    let plate = tile_icon(q);
    let plate_r = 0.31 * PLATE;
    let pins = ui.st.cfg.bar.start_pins.as_ref();
    let label = |name: &str| {
        ui.center(name, rect(r.x + 4.0, plate.bottom() + 4.0, r.w - 8.0, 18.0), 12.0, 400, ui.c.text);
    };
    match (tile, group) {
        (Tile::App(id), None) => {
            draw_app_plate(ui, plate, plate_r, id, PLATE_ICON, false);
            label(&ui.st.app_name(id));
        }
        (Tile::App(id), Some(held)) => {
            draw_plate(ui, plate, plate_r, ui.st.icon_shade(id), false);
            for (i, app_id) in [id.as_str(), held].into_iter().enumerate() {
                ui.picture(&IconRef::App(app_id.into()), miniature(plate, 2, i));
            }
            let base = tr("New folder");
            let name = pins.map_or_else(|| base.to_owned(), |p| p.folder_name(base));
            label(&name);
        }
        (Tile::Folder(id), _) => {
            let Some(f) = pins.and_then(|p| p.folder(*id)) else { return };
            let first_shade = f.apps.first().and_then(|a| ui.st.icon_shade(a));
            draw_plate(ui, plate, plate_r, first_shade, false);
            let preview: Vec<&str> = f.apps.iter().map(String::as_str).chain(group).take(4).collect();
            for (i, app_id) in preview.iter().enumerate() {
                ui.picture(&IconRef::App((*app_id).into()), miniature(plate, preview.len(), i));
            }
            label(&f.name);
        }
    }
    if group.is_some() {
        ui.p.stroke(q.inset(1.0, 1.0), 16.0, 2.0, ui.c.accent);
    }
}

pub fn drag_icon(ui: &Ui, tile: &Tile) {
    let r = ui.p.area().center(PLATE, PLATE);
    let plate_r = 0.31 * PLATE;
    match tile {
        Tile::App(id) => draw_app_plate(ui, r, plate_r, id, PLATE_ICON, false),
        Tile::Folder(id) => {
            if let Some(f) = ui.st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) {
                draw_plate(ui, r, plate_r, f.apps.first().and_then(|a| ui.st.icon_shade(a)), false);
                let preview: Vec<&str> = f.apps.iter().map(String::as_str).take(4).collect();
                for (i, app_id) in preview.iter().enumerate() {
                    ui.picture(&IconRef::App((*app_id).into()), miniature(r, preview.len(), i));
                }
            }
        }
    }
}

pub fn draw(ui: &mut Ui, part: StartPart) {
    match part {
        StartPart::Hero => draw_hero(ui),
        StartPart::Now => draw_now(ui),
        StartPart::Recent => draw_recent(ui),
        StartPart::Main => draw_main(ui),
        StartPart::Account => draw_account(ui),
        StartPart::Field => draw_field(ui),
        StartPart::Settings => draw_round_button(ui, g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
        StartPart::Power => draw_round_button(ui, g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
    }
}

fn draw_hero(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let rad = RADIUS * st.cfg.look.corners / 100.0;
    if let Some(b) = st.hero_wall.get(&ui.ctx.monitor) {
        ui.p.image(b, a, rad, 1.0);
        ui.p.fill_gradient_dir(
            a,
            rad,
            &[(0.0, Color::BLACK.alpha(0.72)), (1.0, Color::BLACK.alpha(0.06))],
            (a.x, a.bottom()),
            (a.x + a.w * 0.72, a.y),
        );
    } else {
        ui.p.fill(a, rad, c.solid);
        ui.p.fill_gradient(a, rad, &[(0.0, c.accent.alpha(0.55)), (1.0, c.accent.alpha(0.12))], false);
    }
    ui.p.stroke(a, rad, 1.0, Color::WHITE.alpha(0.18));

    let hour = minutes(st.now) / 60;
    let hello_key = match hour {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    };
    let raw_name = Some(st.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&st.user);
    let first = raw_name.split_whitespace().next().unwrap_or(raw_name);
    let greeting = if first.is_empty() { tr(hello_key).to_string() } else { format!("{}, {first}", tr(hello_key)) };

    let x = a.x + 22.0;
    let w = a.w - 44.0;
    ui.text(&greeting, rect(x, a.y + 16.0, w, 22.0), 14.0, 600, Color::WHITE.alpha(0.90));
    ui.text(&st.clock(minutes(st.now)), rect(x - 2.0, a.y + 38.0, w, 68.0), 54.0, 300, Color::WHITE);
    ui.text(&capital(&st.long_date(st.today())), rect(x, a.bottom() - 40.0, w, 22.0), 13.0, 400, Color::WHITE.alpha(0.85));
}

fn draw_now(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let rad = RADIUS * st.cfg.look.corners / 100.0;
    let Some(t) = &st.track else {
        draw_mini_calendar(ui, a);
        return;
    };
    let own = st.cover.as_ref().and_then(|x| x.2).unwrap_or(c.accent);
    if let Some((_, bmp, _)) = &st.cover {
        ui.p.image(bmp, a, rad, 1.0);
    } else {
        ui.p.fill(a, rad, c.solid);
        ui.p.fill_gradient(a, rad, &[(0.0, own.alpha(0.62)), (1.0, own.alpha(0.14))], false);
        ui.p.icon('\u{E8D6}', rect(a.x, a.y, a.w, a.h * 0.6), 34.0, Color::WHITE.alpha(0.56));
    }
    ui.p.fill_gradient_dir(
        a,
        rad,
        &[(0.0, Color::BLACK.alpha(0.85)), (1.0, Color::BLACK.alpha(0.05))],
        (a.x, a.bottom()),
        (a.x, a.y + a.h * 0.12),
    );
    ui.p.stroke(a, rad, 1.0, Color::WHITE.alpha(0.18));

    ui.spot(a, &t.title, rad, Act::Open(What::Player)).glow = None;
    let (x, w) = (a.x + 16.0, a.w - 32.0);
    ui.text(&t.title, rect(x, a.bottom() - 92.0, w, 22.0), 14.5, 600, Color::WHITE);
    ui.text(&t.artist, rect(x, a.bottom() - 72.0, w, 18.0), 12.0, 400, Color::WHITE.alpha(0.78));

    let y = a.bottom() - 46.0;
    let play_glyph = if t.playing { g::PAUSE } else { g::PLAY };
    let btns = [
        (g::PREV, tr("Previous"), smooth_platform::media::Cmd::Prev, false),
        (play_glyph, if t.playing { tr("Pause") } else { tr("Play") }, smooth_platform::media::Cmd::Toggle, true),
        (g::NEXT, tr("Next"), smooth_platform::media::Cmd::Next, false),
    ];
    for (i, (gl, label, cmd, main)) in btns.into_iter().enumerate() {
        let b = ui.fixed(rect(x - 2.0 + i as f32 * 42.0, y, 34.0, 34.0), a);
        ui.p.circle(b.cx(), b.cy(), 17.0, if main { own } else { Color::WHITE.alpha(0.18) });
        ui.p.icon(gl, b, 13.0, if main { contrast_ink(own) } else { Color::WHITE });
        let s = ui.spot(b, label, 17.0, Act::Media(cmd));
        s.tip = Some(label.into());
    }
}

fn draw_mini_calendar(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let rad = RADIUS * st.cfg.look.corners / 100.0;
    ui.spot(a, tr("Calendar"), rad, Act::Open(What::Calendar)).glow = None;

    let left = rect(a.x + 18.0, a.y, 84.0, a.h);
    let wd = weekday_short(today.weekday()).to_uppercase();
    ui.text(&wd, rect(left.x, a.y + 22.0, 92.0, 18.0), 11.5, 600, c.accent);
    ui.text(&today.d.to_string(), rect(left.x - 2.0, a.y + 40.0, 92.0, 60.0), 50.0, 300, c.text);
    let month_name = smooth_core::i18n::month(today.m);
    ui.text(month_name, rect(left.x, a.bottom() - 46.0, left.w, 20.0), 13.0, 400, c.dim);

    const CELL: f32 = 19.0;
    let first_day = st.first_day();
    let (first, len) = st.month_of(today);
    let start = first.week_start(first_day);
    let offset = (first.days() - start.days()).max(0) as usize;
    let (gx, gy) = (a.right() - 14.0 - 7.0 * CELL, a.y + 14.0);
    for col in 0..7 {
        let wd_i = (first_day + col) % 7;
        let ch: String = weekday_short(wd_i).chars().take(1).collect();
        ui.p.text(&ch, rect(gx + col as f32 * CELL, gy, CELL, 16.0), Ui::style(10.0, 600, c.faint, Align::Center));
    }
    for d in 0..len as usize {
        let slot = offset + d;
        let day_num = d as u8 + 1;
        let cell = rect(gx + (slot % 7) as f32 * CELL, gy + 17.0 + (slot / 7) as f32 * 17.6, CELL, 17.6);
        let is_today = day_num == today.d;
        if is_today {
            ui.p.circle(cell.cx(), cell.cy(), 9.2, c.accent);
        }
        let col = if is_today { c.on_accent } else { c.text };
        let wt = if is_today { 700 } else { 400 };
        ui.p.text(&day_num.to_string(), cell, Ui::style(10.0, wt, col, Align::Center));
    }
}

fn header_pill_button(ui: &mut Ui, r: Rect, label: &str, glyph: char, back_arrow: bool, act: Act) {
    let c = ui.c;
    let w = ui.p.measure(label, 12.0, 600) + 38.0;
    let b = rect(r.right() - w - 14.0, r.y + 11.0, w, 26.0);
    ui.plate(b, 13.0, c.track);
    let (tx, gx) = if back_arrow { (b.x + 25.0, b.x + 8.0) } else { (b.x + 12.0, b.right() - 24.0) };
    ui.text(label, rect(tx, b.y, b.w - 34.0, b.h), 12.0, 600, c.text);
    ui.p.icon(glyph, rect(gx, b.y, 16.0, b.h), 9.0, c.text);
    ui.spot(b, label, 13.0, act);
}

fn draw_main(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    if searching(st) {
        draw_search_results(ui, a);
        return;
    }
    let head = rect(a.x, a.y, a.w, HEAD_H);
    match st.start_view {
        StartView::Home => {
            ui.text(tr("Pinned"), rect(a.x + 22.0, a.y + 6.0, a.w - 150.0, HEAD_H - 6.0), 14.0, 600, c.text);
            if st.cfg.search.all_apps && !listed(st).is_empty() {
                header_pill_button(ui, head, tr("All apps"), g::RIGHT, false, Act::StartView(StartView::Apps));
            }
            let body_r = rect(a.x + PAD, a.y + HEAD_H, a.w - 2.0 * PAD, (a.h - HEAD_H - MAIN_END).max(TILE_H));
            let pins_len = st.start_pins().tiles(None).map_or(0, |t| t.len());
            let mut total = grid_content(pins_len).max(TILE_H);
            if new_row(a, pins_len).is_some() && !new_apps_in(st, &listed(st)).is_empty() {
                total = total.max(body_r.h);
            }
            ui.out.body = Some((body_r, total));
        }
        StartView::Apps => {
            ui.text(tr("All apps"), rect(a.x + 22.0, a.y + 6.0, a.w - 150.0, HEAD_H - 6.0), 14.0, 600, c.text);
            header_pill_button(ui, head, tr("Back"), g::LEFT, true, Act::StartView(StartView::Home));

            let rail = rect(a.right() - RAIL_W - 6.0, a.y + HEAD_H, RAIL_W, (a.h - HEAD_H - MAIN_END).max(40.0));
            let list_r = rect(a.x + PAD, a.y + HEAD_H, a.w - 2.0 * PAD - RAIL_W, rail.h);
            let secs = letters(st);
            let n = secs.len();
            let step_h = if n > 0 { (rail.h / n as f32).min(20.0) } else { 20.0 };
            let start_y = rail.y + (rail.h - step_h * n as f32) / 2.0;
            for (i, (ch, _)) in secs.iter().enumerate() {
                let lr = rect(rail.x, start_y + i as f32 * step_h, rail.w, step_h);
                ui.center(&ch.to_string(), lr, 10.5, 700, c.dim);
                ui.spot(lr, &ch.to_string(), 8.0, Act::Letter(*ch));
            }
            let total = apps_total_height(st);
            ui.out.body = Some((list_r, total));
        }
    }
}

fn apps_total_height(st: &State) -> f32 {
    let all = listed(st);
    let mut h = 0.0;
    let new = new_apps_in(st, &all);
    if !new.is_empty() {
        h += LETTER_ROW + new.len().div_ceil(APPS_COLS) as f32 * APP_ROW;
    }
    let mut count = 0usize;
    let mut has_letter = false;
    for r in rows(st) {
        match r {
            Row::Letter(_) => {
                if has_letter {
                    h += count.div_ceil(APPS_COLS) as f32 * APP_ROW;
                }
                h += LETTER_ROW;
                has_letter = true;
                count = 0;
            }
            Row::App { .. } => count += 1,
            Row::Folder { .. } => {}
        }
    }
    if has_letter {
        h += count.div_ceil(APPS_COLS) as f32 * APP_ROW;
    }
    h
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    if searching(st) {
        return;
    }
    match st.start_view {
        StartView::Home => draw_pins_body(ui),
        StartView::Apps => draw_apps_body(ui),
    }
}

fn draw_pins_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let drag = st.pin_drag.as_ref().filter(|d| d.folder.is_none());
    let tiles = st.start_pins().tiles(None).unwrap_or_default();
    if tiles.is_empty() {
        ui.center(tr("Right-click an app to pin it here"), a.cut_top(TILE_H), 12.5, 400, c.dim);
    } else {
        for row in tiles.chunks(COLS) {
            for (i, r) in a.cut_top(TILE_H).columns(COLS, 0.0).into_iter().enumerate() {
                ui.out.pin_cells.push(r);
                let Some(t) = row.get(i) else { continue };
                if drag.is_some() {
                    continue;
                }
                let q = r.inset(4.0, 2.0);
                let act = Act::StartTile(t.clone());
                match t {
                    Tile::App(id) => {
                        ui.spot(q, &st.app_name(id), 16.0, act).alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
                    }
                    Tile::Folder(id) => {
                        let Some(f) = st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) else { continue };
                        let s = ui.spot(q, &f.name, 16.0, act);
                        s.alt = Act::Open(What::Menu(Menu::StartFolder(*id)));
                        s.detail = tr("Folder").into();
                        s.tip = Some(f.name.clone());
                    }
                }
                paint_tile(ui, r, t, None);
            }
        }
    }
    if let Some(d) = drag {
        if let Some(r) = ui.out.pin_cells.get(d.gap).filter(|_| d.target == smooth_core::start::Target::Insert) {
            ui.chosen(r.inset(5.0, 4.0), 16.0, 0.13);
        }
    }
    let all = listed(st);
    let new = new_apps_in(st, &all);
    let full_island = rect(0.0, 0.0, ui.p.area().w + 2.0 * PAD, ui.p.area().h + HEAD_H + MAIN_END);
    if !new.is_empty() && new_row(full_island, tiles.len()).is_some() {
        let mut r = a;
        let head = r.cut_top(start_bento::NEW_HEAD);
        ui.text(label_of("Recently added"), rect(head.x + 8.0, head.y, head.w - 16.0, head.h), 12.5, 600, c.dim);
        let row_r = r.cut_top(TILE_H);
        for (i, app) in new.into_iter().take(COLS).enumerate() {
            let cell = tile(row_r, i, COLS);
            let q = cell.inset(4.0, 2.0);
            ui.spot(q, &app.name, 16.0, Act::Launch(app.id.clone())).alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
            paint_tile(ui, cell, &Tile::App(app.id.clone()), None);
        }
    }
}

fn draw_apps_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let all = listed(st);
    let new = new_apps_in(st, &all);

    let draw_section = |ui: &mut Ui, a: &mut Rect, title: &str, apps_slice: &[&smooth_platform::apps::App]| {
        let head = a.cut_top(LETTER_ROW);
        let w = ui.p.measure(title, 14.5, 700).ceil().max(16.0);
        ui.text(title, rect(head.x + 12.0, head.y, w + 4.0, head.h), 14.5, 700, c.accent);
        ui.p.fill(rect(head.x + 22.0 + w, head.cy(), (head.w - 34.0 - w).max(0.0), 1.0), 0.0, c.line);
        for chunk in apps_slice.chunks(APPS_COLS) {
            let row = a.cut_top(APP_ROW);
            for (app, mut cell) in chunk.iter().zip(row.columns(APPS_COLS, 6.0)) {
                cell = cell.inset(2.0, 2.0);
                ui.spot(cell, &app.name, 12.0, Act::Launch(app.id.clone())).alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
                let plate = rect(cell.x + 6.0, cell.cy() - 18.0, 36.0, 36.0);
                draw_app_plate(ui, plate, 11.0, &app.id, 22.0, false);
                ui.text(&app.name, rect(plate.right() + 10.0, cell.y, (cell.right() - plate.right() - 14.0).max(0.0), cell.h), 13.0, 400, c.text);
            }
        }
    };

    if !new.is_empty() {
        draw_section(ui, &mut a, label_of("Recently added"), &new);
    }

    let mut current: Option<char> = None;
    let mut group: Vec<&smooth_platform::apps::App> = Vec::new();
    for r in rows(st) {
        match r {
            Row::Letter(l) => {
                if let Some(prev) = current.take() {
                    let title = prev.to_string();
                    draw_section(ui, &mut a, &title, &group);
                    group.clear();
                }
                current = Some(l);
            }
            Row::App { at, .. } => group.push(all[at]),
            Row::Folder { .. } => {}
        }
    }
    if let Some(prev) = current {
        let title = prev.to_string();
        draw_section(ui, &mut a, &title, &group);
    }
}

fn draw_search_results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    a = a.inset(PAD, PAD);
    let mut foot = a.cut_bottom(22.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.plate(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(10.0);
    let mut side = a.cut_right(PREVIEW_W.min(a.w * 0.36));
    a.cut_right(PAD);

    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }

    for (i, h) in st.results.iter().take(RESULT_ROWS).enumerate() {
        let r = a.cut_top(RESULT_ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut row = q.inset(10.0, 0.0);
        let plate = row.cut_left(32.0).center(32.0, 32.0);
        let shade = match &h.icon {
            IconRef::App(id) => st.icon_shade(id),
            IconRef::File(p) => st.icon_shade(p),
            IconRef::Glyph(_) => Some(c.accent),
        };
        draw_plate(ui, plate, 10.0, shade, false);
        ui.picture(&h.icon, plate.center(20.0, 20.0));
        row.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, row.cut_right(w), 11.5, 400, c.faint);
        row.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, row, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(row.x, row.y + 4.0, row.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(row.x, row.y + 23.0, row.w, 17.0), 11.5, 400, c.dim);
        }
    }

    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let _ = CARD_H;
    let plate_area = side.cut_top(100.0);
    let plate = plate_area.center(92.0, 92.0);
    let shade = match &h.icon {
        IconRef::App(id) => st.icon_shade(id),
        IconRef::File(p) => st.icon_shade(p),
        IconRef::Glyph(_) => Some(c.accent),
    };
    draw_plate(ui, plate, 28.0, shade, true);
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), plate.center(64.0, 64.0)),
        icon => ui.picture(icon, plate.center(56.0, 56.0)),
    }
    side.cut_top(8.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE_H {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(30.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

fn draw_recent(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    ui.text(tr("Recent"), rect(a.x + 20.0, a.y + 6.0, a.w * 0.5, HEAD_H - 6.0), 14.0, 600, c.text);
    if !st.start_recent.is_empty() {
        let label = label_of("Clear list");
        let w = ui.p.measure(label, 11.5, 600) + 18.0;
        let b = rect(a.right() - w - 12.0, a.y + 10.0, w, 24.0);
        ui.center(label, b, 11.5, 600, c.dim);
        ui.spot(b, label, 12.0, Act::StartRecentClear);
    }

    let list = rect(a.x + 10.0, a.y + HEAD_H, a.w - 20.0, (a.h - HEAD_H - FOLDER_DOCK_H - 12.0).max(0.0));
    if st.start_recent.is_empty() {
        ui.para(label_of("What you open here is kept for next time"), list.inset(14.0, 18.0), 12.5, c.dim);
    } else {
        let max_rows = (list.h / RECENT_ROW).floor().max(0.0) as usize;
        for (i, entry) in st.start_recent.iter().take(max_rows).enumerate() {
            let row = rect(list.x, list.y + i as f32 * RECENT_ROW, list.w, RECENT_ROW - 2.0);
            let del = rect(row.right() - 28.0, row.cy() - 12.0, 24.0, 24.0);
            let main = rect(row.x, row.y, row.w - 30.0, row.h);
            let (icon_ref, sub, alt) = match &entry.kind {
                RecentKind::App(id) => (IconRef::App(id.clone()), tr("App").to_string(), Act::Open(What::Menu(Menu::StartApp(id.clone())))),
                RecentKind::File(path) => {
                    let parent = std::path::Path::new(path).parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tr("File").into());
                    (IconRef::File(path.clone()), parent, Act::Open(What::Menu(Menu::File(path.clone()))))
                }
            };
            ui.spot(main, &entry.name, 12.0, Act::StartRecent(i)).alt = alt;
            let plate = rect(row.x + 7.0, row.cy() - SMALL_PLATE / 2.0, SMALL_PLATE, SMALL_PLATE);
            let shade = match &entry.kind {
                RecentKind::App(id) => st.icon_shade(id),
                RecentKind::File(p) => st.icon_shade(p),
            };
            draw_plate(ui, plate, 10.0, shade, false);
            ui.picture(&icon_ref, plate.center(20.0, 20.0));
            let tx = plate.right() + 10.0;
            let tw = (del.x - tx - 4.0).max(0.0);
            ui.text(&entry.name, rect(tx, row.y + 4.0, tw, 20.0), 13.0, 400, c.text);
            ui.text(&sub, rect(tx, row.y + 23.0, tw, 16.0), 11.0, 400, c.dim);
            ui.p.icon(g::CLOSE, del, 9.5, c.faint);
            ui.spot(del, tr("Remove from the list"), 12.0, Act::StartRecentForget(i)).tip = Some(tr("Remove from the list").into());
        }
    }

    let dock = rect(a.x + 12.0, a.bottom() - FOLDER_DOCK_H - 6.0, a.w - 24.0, FOLDER_DOCK_H);
    ui.plate(dock, 18.0, c.card);
    let w = dock.w / FOLDERS.len() as f32;
    for (i, (label, path)) in FOLDERS.into_iter().enumerate() {
        let cell = rect(dock.x + i as f32 * w, dock.y, w, dock.h);
        ui.picture(&IconRef::File(path.into()), cell.center(26.0, 26.0));
        let s = ui.spot(cell.inset(4.0, 4.0), tr(label), 14.0, Act::Url(path.into()));
        s.tip = Some(tr(label).into());
    }
}

fn draw_account(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let pic = a.center(40.0, 40.0);
    let name = Some(st.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&st.user);
    match st.user_picture.as_ref().and_then(|p| st.icon(p)) {
        Some(b) => ui.p.image(&b, pic, 20.0, 1.0),
        None => {
            ui.p.fill(pic, 20.0, c.accent);
            let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
            ui.center(&initial, pic, 15.0, 600, c.on_accent);
        }
    }
    ui.p.stroke(pic, 20.0, 1.0, c.line);
    ui.spot(a, tr("Account settings"), a.h / 2.0, Act::Url("ms-settings:yourinfo".into())).tip = Some(tr("Account settings").into());
}

fn draw_field(ui: &mut Ui) {
    let r = ui.p.area();
    let mut a = r.inset(16.0, 0.0);
    ui.p.icon(g::SEARCH, a.cut_left(18.0), 15.0, ui.c.dim);
    a.cut_left(10.0);
    let placeholder = tr("Search apps, files and the web");
    let s = ui.spot(r, placeholder, r.h / 2.0, Act::Field(Field::Search));
    s.role = Role::Field;
    s.glow = None;
    ui.edit(a, Field::Search, placeholder, 15.0);
}

fn draw_round_button(ui: &mut Ui, glyph: char, label: &str, act: Act) {
    let a = ui.p.area();
    ui.p.icon(glyph, a, 16.0, ui.c.text);
    ui.spot(a, label, a.h / 2.0, act).tip = Some(label.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::{Config, StartStyle};
    use smooth_core::start_bento::START_W;

    #[test]
    fn bounds_keep_start_inside_screen_for_both_middle_and_button() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::default(), look);
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let anchor = rect(800.0, 1020.0, 48.0, 48.0);
        for at in [StartAt::Pill, StartAt::Middle, StartAt::Button] {
            st.cfg.search.start_at = at;
            let b = bounds(&st, ctx, anchor);
            assert!(b.x >= 0.0 && b.y >= 0.0 && b.right() <= ctx.w && b.bottom() <= ctx.h, "{at:?}: {b:?}");
            assert_eq!(b.w, START_W);
        }
        assert_eq!(st.cfg.search.start_style, StartStyle::Bento);
    }
}
