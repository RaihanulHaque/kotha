//! Draws the intro video, frame by frame, as raw RGB on standard output: `film FROM-TO` (frames) or `film 1.5,3,7` (seconds).
#![allow(dead_code)]
#[path = "../../src/ink.rs"] mod ink;
#[path = "../../src/sand.rs"] mod sand;
use ab_glyph::{Font as _, FontRef, GlyphId, PxScale, ScaleFont as _};
use sand::{Mood, Sand};
use std::io::Write;

const W: usize = 1920;
const H: usize = 1080;
const FPS: f32 = 60.0;
/// One bar of the music; every scene starts on a bar or half a bar.
const BAR: f32 = 2.857;
const LONG: f32 = 16.0 * BAR;
const NAME: f32 = BAR;
const ASK: f32 = 3.0 * BAR;
const DEMO: f32 = 5.0 * BAR;
const PRIVATE: f32 = 9.0 * BAR;
const FAST: f32 = 10.5 * BAR;
const WHERE: f32 = 12.0 * BAR;
const END: f32 = 13.5 * BAR;
const PRESS: f32 = DEMO + 1.75;
const SPEAK: f32 = PRESS + 0.45;
const AGAIN: f32 = SPEAK + 5.25;
const LAND: f32 = AGAIN + 0.55;
/// With KOTHA_CUT=short the sand makes the name within a second or two, the question comes after three, and the rest runs faster too.
/// The moment of the film at a moment of the video, and how fast it runs there. The same numbers are in music.rs.
const INTRO: f32 = 2.95;
fn film(short: bool, at: f32) -> (f32, f32) { if !short { (at, 1.0) } else if at < INTRO { (ASK - (INTRO - at) * 2.4, 2.4) } else { (ASK + (at - INTRO) * 1.4, 1.4) } }
/// What Kotha really wrote while hearing a recording, with the seconds at which it did.
const LIVE: [(f32, &str); 12] = [(1.1, "গত রাত"), (1.4, "গতকাল কেন"), (1.7, "গতকালকে আয়"), (2.0, "গতকালকে আয়াতটি স্টেশন"), (2.4, "গতকালকে I have to spend up"),
    (2.7, "গতকালকে I had to spends"), (3.2, "গতকালকে I have to spend 50"), (3.5, "গতকালকে I have to spend 500 টাকা"), (3.8, "গতকালকে I have to spend 5000 টাকা"),
    (4.2, "গতকালকে I had to spend 5000 টাকা অন মেট্রো"), (4.5, "গতকালকে I had to spend 500 টাকা অন মেট্রো রেড"), (4.8, "গতকালকে I had to spend 500 টাকা অন মেট্রো রেল")];
const LANDED: &str = "গতকালকে I had to spend 500 টাকা অন মেট্রো রেল কার্ড।";

type C = [f32; 3];
const WHITE: C = [0.96, 0.96, 0.99];
const SOFT: C = [0.62, 0.66, 0.78];
const GOLD: C = [1.0, 0.80, 0.48];
const PALE: C = [1.0, 0.94, 0.82];

struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; (self.0 >> 8) as f32 / 16777216.0 }
    fn bell(&mut self) -> f32 { (self.roll() + self.roll() + self.roll() + self.roll() - 2.0) * 1.7 }
}
fn ease(x: f32) -> f32 { let x = x.clamp(0.0, 1.0); x * x * x * (x * (x * 6.0 - 15.0) + 10.0) }
fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }

// ---- Lettering

struct Type { faces: Vec<(rustybuzz::Face<'static>, FontRef<'static>)> }
struct Word { mask: Vec<f32>, w: usize, h: usize }
impl Type {
    fn load(files: &[&str]) -> Type {
        Type { faces: files.iter().map(|f| { let d: &'static [u8] = std::fs::read(f).unwrap_or_else(|e| panic!("{f}: {e}")).leak(); (rustybuzz::Face::from_slice(d, 0).unwrap(), FontRef::try_from_slice(d).unwrap()) }).collect() }
    }
    /// Text with `track` extra space between letters (as a share of the size). Bengali letters must touch, so they get none.
    fn set(&self, text: &str, size: f32, track: f32) -> Word {
        let mut runs: Vec<(usize, String)> = vec![];
        for c in text.chars() {
            let has = |f: usize| self.faces[f].0.glyph_index(c).is_some();
            match runs.last_mut() { Some((f, s)) if has(*f) => s.push(c), _ => if let Some(f) = (0..self.faces.len()).find(|f| has(*f)) { runs.push((f, c.to_string())) } }
        }
        let (mut x, mut all) = (size * 0.2, vec![]);
        for (f, s) in runs {
            let face = &self.faces[f].0; let unit = size / face.units_per_em() as f32;
            let mut b = rustybuzz::UnicodeBuffer::new(); b.push_str(&s); let out = rustybuzz::shape(face, &[], b);
            for (g, p) in out.glyph_infos().iter().zip(out.glyph_positions()) { all.push((f, g.glyph_id as u16, x + p.x_offset as f32 * unit, p.y_offset as f32 * unit)); x += p.x_advance as f32 * unit + if f == 0 { track * size } else { 0.0 } }
        }
        let (w, h) = ((x + size * 0.2 - track * size) as usize, (size * 1.8) as usize); let mut mask = vec![0.0f32; w * h];
        for (f, g, gx, gy) in all {
            let (face, font) = &self.faces[f]; let scale = PxScale::from(size * font.height_unscaled() / face.units_per_em() as f32);
            if let Some(o) = font.as_scaled(scale).outline_glyph(GlyphId(g).with_scale_and_position(scale, ab_glyph::point(gx, size * 1.2 - gy))) {
                let at = o.px_bounds().min; o.draw(|dx, dy, v| { let (px, py) = (at.x as i32 + dx as i32, at.y as i32 + dy as i32); if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h { let m = &mut mask[py as usize * w + px as usize]; *m = m.max(v.min(1.0)) } });
            }
        }
        Word { mask, w, h }
    }
}

/// The picture on a Mac's key, a microphone, in front of its name.
fn microphone(name: &Word) -> Word {
    const ROOM: usize = 34; let (w, h) = (name.w + ROOM, name.h); let (cx, cy) = (19.0, h as f32 * 0.49 - 3.0); let mut mask = vec![0.0f32; w * h];
    for y in 0..h { for x in 0..w {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5); let head = slab(px, py, cx - 5.0, cy - 12.0, 10.0, 19.0, 5.0); let stem = slab(px, py, cx - 1.1, cy + 11.0, 2.2, 6.0, 0.5).min(slab(px, py, cx - 6.0, cy + 15.5, 12.0, 2.2, 1.0));
        let cup = if py > cy + 1.0 { (((px - cx).powi(2) + (py - cy - 1.0).powi(2)).sqrt() - 10.0).abs() - 1.1 } else { 9.0 };
        mask[y * w + x] = if x >= ROOM { name.mask[y * name.w + x - ROOM] } else { 0.0f32 }.max((0.5 - head.min(stem).min(cup)).clamp(0.0, 1.0));
    } }
    Word { mask, w, h }
}

// ---- Shapes that the sand takes

fn spots(w: usize, h: usize, inside: impl Fn(f32, f32) -> bool, centre: (f32, f32), count: usize, dice: &mut Dice) -> Vec<(f32, f32)> {
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && inside(x as f32 + 0.5, y as f32 + 0.5);
    let (mut all, mut edge) = (vec![], vec![]);
    for y in 0..h as i32 { for x in 0..w as i32 { if on(x, y) { all.push((x, y)); if !(on(x - 2, y) && on(x + 2, y) && on(x, y - 2) && on(x, y + 2)) { edge.push((x, y)) } } } }
    let (ox, oy) = (centre.0 - w as f32 / 2.0, centre.1 - h as f32 / 2.0);
    let mut out: Vec<(f32, f32)> = (0..count).map(|_| {
        // More sand on the outline keeps the shape crisp.
        let from = if dice.roll() < 0.42 { &edge } else { &all }; let p = from[(dice.roll() * from.len() as f32) as usize % from.len()]; (ox + p.0 as f32 + dice.roll(), oy + p.1 as f32 + dice.roll())
    }).collect();
    out.sort_by(|a, b| (a.0 + a.1 * 0.15).total_cmp(&(b.0 + b.1 * 0.15))); out
}
fn of_word(m: &Word, centre: (f32, f32), count: usize, dice: &mut Dice) -> Vec<(f32, f32)> { spots(m.w, m.h, |x, y| m.mask[y as usize * m.w + x as usize] > 0.5, centre, count, dice) }
fn slab(x: f32, y: f32, x0: f32, y0: f32, w: f32, h: f32, r: f32) -> f32 {
    let (qx, qy) = ((x - x0 - w / 2.0).abs() - w / 2.0 + r, (y - y0 - h / 2.0).abs() - h / 2.0 + r); (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

// ---- The big sand

const GRAINS: usize = 30000;
struct Grain { x: f32, y: f32, vx: f32, vy: f32, along: f32, own: f32, aside: f32, size: f32, tone: C, dust: bool, near: f32 }
struct Desert { grains: Vec<Grain>, shapes: Vec<(f32, Vec<(f32, f32)>)>, light: Vec<C>, bright: f32,
    /// Where the ribbon really is, a little behind where it is heading: its height and width, and how fast they change.
    lag: [f32; 4] }

impl Desert {
    fn step(&mut self, t: f32, dt: f32) {
        let scene = |t: f32| if t < NAME * 0.62 { 0 } else if t < ASK { 1 } else if t < DEMO { 2 } else if t < PRIVATE - 0.5 { 3 } else if t < FAST - 0.35 { 4 } else if t < WHERE - 0.35 { 5 } else if t < END - 0.35 { 6 } else if t < LONG - 2.3 { 7 } else { 8 };
        let into = ease((t - DEMO + 0.1) / 1.5); let l = &mut self.lag;
        for (i, to) in [mix(400.0, 918.0, into), mix(1560.0, 816.0, into)].into_iter().enumerate() { l[i + 2] += ((to - l[i]) * 13.0 - l[i + 2] * 6.6) * dt; l[i] += l[i + 2] * dt }
        let lag = self.lag;
        let voice = 0.42 + 0.30 * (t * 1.25).sin() * (t * 0.7).cos() + 0.18 * (t * 3.1).sin();
        for (i, g) in self.grains.iter_mut().enumerate() {
            // The change of scene runs through the sand from left to right.
            let s = scene(t - 0.75 * g.along - 0.45 * g.own);
            let (nx, ny) = (g.x * 0.0042, g.y * 0.0042);
            let wind = ((ny * 2.1 + t * 0.35 + g.own * 1.5).sin() + (nx * 1.3 - t * 0.27).cos(), (nx * 1.9 - t * 0.31 + g.own * 1.7).sin() + (ny * 1.6 + t * 0.23).cos());
            if g.dust || s == 0 || s == 8 {
                let pull = if s == 8 { 60.0 * g.own + 20.0 } else { 16.0 + 14.0 * g.own };
                g.vx += (wind.0 * pull - g.vx * 0.9) * dt; g.vy += (wind.1 * pull - if s == 8 { 26.0 } else { 3.0 } - g.vy * 0.9) * dt;
            } else {
                let (x, y, k) = match s {
                    2 | 3 => {
                        g.along = (g.along + dt * (0.010 + 0.022 * g.own)).fract();
                        // It narrows and sinks into the app's own panel.
                        let (wide, base, tall) = (mix(1560.0, 816.0, into), mix(400.0, 918.0, into), mix(1.0, 0.25, into));
                        let bow = (g.along * std::f32::consts::PI).sin(); let strand = (g.own * 4.0).floor();
                        let wave = (g.along * 7.0 - t * 1.1 + strand * 1.7).sin() * 0.62 + (g.along * 12.5 + t * 1.7 + strand * 0.8).sin() * 0.38;
                        let x = 960.0 + (g.along - 0.5) * wide;
                        if (g.x - x).abs() > wide * 0.8 && g.along < 0.02 { (g.x, g.y, g.vx, g.vy) = (960.0 + (g.along - 0.5) * lag[1], lag[0], -0.5 * lag[3], lag[2]) }
                        (x, base + bow * tall * (wave * (24.0 + 120.0 * voice.max(0.0)) + g.aside * (9.0 + 20.0 * voice.max(0.0))), 13.0)
                    }
                    _ => { let list = &self.shapes[match s { 1 => 0, 4 => 1, 5 => 2, 6 => 3, _ => 4 }]; let p = list.1[i * list.1.len() / GRAINS]; (p.0 + wind.0 * 0.7, p.1 + wind.1 * 0.7, 15.0) }
                };
                let (dx, dy) = (x - g.x, y - g.y); let far = ((dx * dx + dy * dy).sqrt() / 260.0).min(1.0);
                // On long ways it swirls, close by it settles.
                g.vx += (dx * k - g.vx * 6.6 + (wind.0 * 240.0 - dy * 3.0) * far) * dt; g.vy += (dy * k - g.vy * 6.6 + (wind.1 * 240.0 + dx * 3.0) * far) * dt;
            }
            g.x += g.vx * dt; g.y += g.vy * dt;
            if g.dust { if g.x < -40.0 { g.x += W as f32 + 80.0 } if g.x > W as f32 + 40.0 { g.x -= W as f32 + 80.0 } if g.y < -40.0 { g.y += H as f32 + 80.0 } if g.y > H as f32 + 40.0 { g.y -= H as f32 + 80.0 } }
        }
        self.bright = ease(t / 2.0) * (1.0 - ease((t - DEMO - 0.95) / 0.8) + ease((t - PRIVATE + 0.4) / 0.6)).min(1.0) * (1.0 - ease((t - LONG + 1.9) / 1.6));
    }

    fn draw(&mut self, t: f32) {
        self.light.iter_mut().for_each(|p| *p = [0.0; 3]);
        for g in &self.grains {
            let shimmer = 0.55 + 0.45 * (t * (0.8 + 2.4 * g.own) + g.own * 40.0).sin(); let glint = (t * (0.5 + g.own) + g.own * 977.0 + g.aside * 31.0).sin().max(0.0).powi(90) * 2.2;
            let (r, b) = if g.near > 0.0 { (3.0 + 17.0 * g.near, (0.034 + 0.016 * shimmer) / (0.8 + 1.4 * g.near)) } else { (g.size + glint * 0.35, 0.40 * shimmer + glint) };
            let b = if g.dust { if g.near > 0.0 { b * ease(t / 3.0) } else { b * 0.45 } } else { b * self.bright }; if b < 0.004 { continue }
            let reach = (r * 1.9).ceil() as i32; let (cx, cy) = (g.x, g.y);
            for y in (cy as i32 - reach).max(0)..=(cy as i32 + reach).min(H as i32 - 1) { for x in (cx as i32 - reach).max(0)..=(cx as i32 + reach).min(W as i32 - 1) {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy); let f = 1.0 - (dx * dx + dy * dy) / (r * r * 3.2);
                if f > 0.0 { let add = if g.near > 0.0 { ease(f * 1.6) } else { f * f } * b; let p = &mut self.light[y as usize * W + x as usize]; for c in 0..3 { p[c] += g.tone[c] * add } }
            } }
        }
    }
}

// ---- The picture

struct Film { px: Vec<C> }
impl Film {
    fn dot(&mut self, x: i32, y: i32, c: C, a: f32) { if a > 0.0 && x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H { let p = &mut self.px[y as usize * W + x as usize]; let a = a.min(1.0); for i in 0..3 { p[i] += (c[i] - p[i]) * a } } }
    /// `open` uncovers the text from left to right, from 0 to 1; `a` is how strong it is.
    fn text(&mut self, m: &Word, x: f32, y: f32, from: C, to: C, open: f32, a: f32) {
        if open <= 0.0 || a <= 0.0 { return }
        for r in 0..m.h { for k in 0..m.w { let v = m.mask[r * m.w + k]; if v > 0.0 {
            let along = k as f32 / m.w as f32; let o = ease((open * 1.45 - along) / 0.45); let c = [0, 1, 2].map(|i| mix(from[i], to[i], along)); self.dot(x as i32 + k as i32, (y + 14.0 * (1.0 - o)) as i32 + r as i32, c, v * o * a)
        } } }
    }
    fn mid(&mut self, m: &Word, y: f32, from: C, to: C, t: f32, a: f32, b: f32) { self.text(m, (W as f32 - m.w as f32) / 2.0, y, from, to, (t - a) / 1.15, 1.0 - ease((t - b + 0.45) / 0.45)) }
    fn slab(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: C, a: f32, soft: f32) {
        if a <= 0.0 { return }
        for py in (y - soft) as i32 - 1..(y + h + soft) as i32 + 1 { for px in (x - soft) as i32 - 1..(x + w + soft) as i32 + 1 { let d = slab(px as f32 + 0.5, py as f32 + 0.5, x, y, w, h, r); let v = if soft > 1.0 { (1.0 - d.max(0.0) / soft).max(0.0).powi(2) } else { (0.5 - d).clamp(0.0, 1.0) }; self.dot(px, py, c, v * a) } }
    }
    /// A fine line of light around it, brighter at the top.
    fn rim(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: C, a: f32) {
        if a <= 0.0 { return }
        for py in y as i32 - 2..(y + h) as i32 + 2 { let up = 1.0 - 0.75 * ((py as f32 - y) / h).clamp(0.0, 1.0); for px in x as i32 - 2..(x + w) as i32 + 2 { let d = slab(px as f32 + 0.5, py as f32 + 0.5, x, y, w, h, r); self.dot(px, py, c, (1.0 - (d + 0.7).abs()).max(0.0) * a * up) } }
    }
    fn key(&mut self, m: &Word, x: f32, y: f32, w: f32, down: f32, a: f32) {
        let y = y + 5.0 * down; self.slab(x, y + 8.0 - 5.0 * down, w, 70.0, 16.0, [0.02, 0.022, 0.035], a, 0.0); self.slab(x, y, w, 68.0, 16.0, [0, 1, 2].map(|i| mix([0.135, 0.15, 0.20][i], [0.34, 0.27, 0.17][i], down)), a, 0.0);
        self.rim(x, y, w, 68.0, 16.0, [0, 1, 2].map(|i| mix([0.75, 0.8, 0.95][i], GOLD[i], down)), a * (0.35 + 0.55 * down)); let c = [0, 1, 2].map(|i| mix(WHITE[i], PALE[i], down));
        self.text(m, x + (w - m.w as f32) / 2.0, y + 34.0 - m.h as f32 * 0.49, c, c, 9.0, a);
    }
}
fn blur(px: &mut [C], w: usize, h: usize, r: usize) {
    let mut line = vec![[0.0f32; 3]; w.max(h)]; let k = 1.0 / (2 * r + 1) as f32;
    for (many, long, step, next) in [(h, w, 1, w), (w, h, w, 1)] { for m in 0..many { let at = |i: usize| m * next + i * step; for i in 0..long { line[i] = px[at(i)] } let mut s = [0.0f32; 3];
        for i in 0..=r.min(long - 1) { for c in 0..3 { s[c] += line[i][c] } }
        for i in 0..long { px[at(i)] = s.map(|v| v * k); if i + r + 1 < long { for c in 0..3 { s[c] += line[i + r + 1][c] } } if i >= r { for c in 0..3 { s[c] -= line[i - r][c] } } } } }
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let short = std::env::var("KOTHA_CUT").is_ok_and(|c| c == "short"); let total = (if short { INTRO + (LONG - ASK) / 1.4 } else { LONG } * FPS) as usize;
    if arg == "length" { println!("{total}"); return }
    let wanted: Vec<usize> = if let Some((a, b)) = arg.split_once('-') { (a.parse().unwrap()..b.parse::<usize>().unwrap().min(total)).collect() } else { arg.split(',').map(|s| (s.parse::<f32>().unwrap() * FPS) as usize).collect() };
    // The fonts where Ubuntu has them, or all of them in one folder named by KOTHA_FONTS.
    let font = |name: &str| match std::env::var("KOTHA_FONTS") { Ok(folder) => format!("{folder}/{name}.ttf"), _ => format!("/usr/share/fonts/truetype/{}/{name}.ttf", if name.starts_with("Lato") { "lato" } else { "noto" }) };
    let load = |names: &[&str]| Type::load(&names.iter().map(|n| font(n)).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>());
    let light = load(&["Lato-Light", "NotoSansBengali-Regular"]); let regular = load(&["Lato-Regular", "NotoSansBengali-Regular"]); let bold = load(&["NotoSansBengali-Bold"]); let heavy = load(&["Lato-Semibold"]);
    let mono = if std::path::Path::new(&font("NotoSansMono-Regular")).exists() { load(&["NotoSansMono-Regular"]) } else { Type::load(&["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]) };
    let mut dice = Dice(0x5eed_ba11);
    let shapes = {
        let big = bold.set("কথা", 430.0, 0.0); let small = bold.set("কথা", 300.0, 0.0); let half = heavy.set("0.5 s", 330.0, 0.0);
        let lock = |x: f32, y: f32| { let body = slab(x, y, 20.0, 160.0, 260.0, 200.0, 34.0); let ring = { let d = slab(x, y, 65.0, 20.0, 170.0, 300.0, 85.0); d < 0.0 && d > -30.0 && y < 170.0 }; let hole = ((x - 150.0).powi(2) + (y - 243.0).powi(2)).sqrt() < 25.0 || slab(x, y, 140.0, 250.0, 20.0, 60.0, 8.0) < 0.0; (body < 0.0 && !hole) || ring };
        let lines = |x: f32, y: f32| slab(x, y, 10.0, 30.0, 430.0, 34.0, 17.0) < 0.0 || slab(x, y, 10.0, 120.0, 540.0, 34.0, 17.0) < 0.0 || slab(x, y, 10.0, 210.0, 250.0, 34.0, 17.0) < 0.0 || slab(x, y, 300.0, 180.0, 12.0, 94.0, 4.0) < 0.0;
        vec![(NAME, of_word(&big, (960.0, 380.0), GRAINS, &mut dice)), (PRIVATE, spots(300, 370, lock, (960.0, 360.0), GRAINS, &mut dice)), (FAST, of_word(&half, (960.0, 340.0), GRAINS, &mut dice)), (WHERE, spots(560, 300, lines, (960.0, 370.0), GRAINS, &mut dice)), (END, of_word(&small, (960.0, 330.0), GRAINS, &mut dice))]
    };
    let tones: [C; 5] = [[0.92, 0.92, 0.96], [0.72, 0.76, 0.88], [1.0, 1.0, 1.0], [0.80, 0.86, 1.0], [1.0, 0.80, 0.48]];
    let grains = (0..GRAINS).map(|i| { let own = dice.roll(); let dust = dice.roll() < 0.035; let near = if dust && dice.roll() < 0.045 { 0.15 + 1.35 * dice.roll().powi(2) } else { 0.0 };
        Grain { x: dice.roll() * W as f32, y: dice.roll() * H as f32, vx: 0.0, vy: 0.0, along: i as f32 / GRAINS as f32, own, aside: dice.bell(), size: 0.72 + 0.95 * dice.roll().powi(4), tone: tones[(dice.roll() * 4.999) as usize], dust, near } }).collect();
    let mut desert = Desert { grains, shapes, light: vec![[0.0; 3]; W * H], bright: 0.0, lag: [400.0, 1560.0, 0.0, 0.0] };
    let app = ink::Ink::load(); let mut panel = Sand::new(2.0); let mut said = 0;

    let name = light.set("KOTHA", 92.0, 0.42); let tag = light.set("Voice typing for Linux and macOS", 40.0, 0.06);
    let ask = light.set("No Bengali keyboard?", 92.0, 0.0); let just = light.set("Just speak.", 112.0, 0.0); let both = light.set("বাংলা আর English, একসাথে", 50.0, 0.0);
    let keys = [(regular.set("Super", 27.0, 0.02), 128.0), (regular.set("Alt", 27.0, 0.02), 104.0), (regular.set("Space", 27.0, 0.02), 230.0), (microphone(&regular.set("F5", 27.0, 0.02)), 132.0)];
    let or = light.set("or", 30.0, 0.02); let systems = [regular.set("Linux", 21.0, 0.04), regular.set("Mac", 21.0, 0.04)];
    let speak = light.set("Speak. The words appear as you talk.", 46.0, 0.01); let lands = light.set("It lands where you were typing.", 46.0, 0.01);
    let notes = regular.set("Notes", 22.0, 0.04); let body = regular.set(LANDED, 43.0, 0.0);
    let facts = [(PRIVATE, FAST, light.set("Private", 88.0, 0.0), light.set("Your voice never leaves your computer.", 42.0, 0.01)), (FAST, WHERE, light.set("Fast", 88.0, 0.0), light.set("About half a second to write 11 seconds of speech.", 42.0, 0.01)), (WHERE, END, light.set("Works where you type", 88.0, 0.0), light.set("Chrome, Firefox, VS Code, LibreOffice, terminals.", 42.0, 0.01))];
    let say = light.set("Say it. It's written.", 78.0, 0.0); let command = mono.set("github.com/RaihanulHaque/kotha", 27.0, 0.0); let version = if short { light.set("Voice typing for Linux and macOS", 38.0, 0.06) } else { light.set("TESTED ON UBUNTU 26.04 AND MACOS 27.3", 21.0, 0.16) };

    let (sw, sh) = (W / 4, H / 4); let mut out = std::io::stdout().lock(); let last = wanted.iter().max().copied().unwrap_or(0);
    // What came before the cut, so that the sand is where it would be.
    for f in 0..(film(short, 0.0).0 * FPS) as usize { desert.step(f as f32 / FPS, 1.0 / FPS) }
    for f in 0..=last {
        let (t, speed) = film(short, f as f32 / FPS); let dt = speed / FPS;
        for half in [0.5, 0.0] { desert.step(t - dt * half, dt / 2.0) }
        if t >= PRESS {
            panel.set(if t < AGAIN { Mood::Listening } else if t < LAND { Mood::Thinking } else { Mood::Done });
            let u = t - SPEAK; let voice = if u > 0.0 && u < 5.0 { (0.62 + 0.38 * (u * 11.0).sin() * (u * 4.3 + 1.0).sin()) * ease(u * 4.0) * ease((5.0 - u) * 4.0) } else { 0.0 }; panel.step(dt, voice.clamp(0.0, 1.0));
            while said < LIVE.len() && u >= LIVE[said].0 { panel.write(&app, "", LIVE[said].1); said += 1 }
            if said == LIVE.len() && t >= LAND { panel.write(&app, LANDED, ""); said += 1 }
        }
        if !wanted.contains(&f) { continue }
        // Night, with two slow clouds of colour.
        let mut low = vec![[0.0f32; 3]; (sw + 1) * (sh + 1)]; let warm = ease((t - ASK) / 3.0) * (1.0 - ease((t - DEMO) / 2.0)) + ease((t - END) / 2.0) * 0.8;
        for y in 0..=sh { for x in 0..=sw { let (u, v) = (x as f32 / sw as f32 - 0.5, (y as f32 / sh as f32 - 0.5) * 0.5625);
            let cloud = |cx: f32, cy: f32, r: f32| (-((u - cx).powi(2) + (v - cy).powi(2)) / (r * r)).exp(); let a = cloud(-0.16 + 0.10 * (t * 0.13).sin(), -0.07 + 0.04 * (t * 0.17).cos(), 0.34); let b = cloud(0.24 + 0.08 * (t * 0.11).cos(), 0.12 + 0.05 * (t * 0.15).sin(), 0.27); let c = cloud(0.0, 0.10, 0.22) * warm; let edge = 1.0 - 1.15 * (u * u + v * v * 1.6);
            low[y * (sw + 1) + x] = [(0.012 + 0.034 * a + 0.040 * b + 0.030 * c) * edge, (0.015 + 0.044 * a + 0.026 * b + 0.019 * c) * edge, (0.030 + 0.092 * a + 0.074 * b + 0.010 * c) * edge] } }
        let mut m = Film { px: (0..W * H).map(|i| { let (x, y) = (i % W, i / W); let (qx, qy) = (x / 4, y / 4); let (fx, fy) = ((x % 4) as f32 / 4.0, (y % 4) as f32 / 4.0); let p = |a: usize, b: usize| low[(qy + b) * (sw + 1) + qx + a]; let (p0, p1, p2, p3) = (p(0, 0), p(1, 0), p(0, 1), p(1, 1)); [0, 1, 2].map(|c| mix(mix(p0[c], p1[c], fx), mix(p2[c], p3[c], fx), fy)) }).collect() };

        // The sand, with its glow.
        desert.draw(t);
        let mut glow = vec![[0.0f32; 3]; sw * sh]; for y in 0..H { for x in 0..W { let (l, g) = (desert.light[y * W + x], &mut glow[y / 4 * sw + x / 4]); for c in 0..3 { g[c] += l[c].min(2.0) / 16.0 } } }
        let mut wide = glow.clone(); for _ in 0..2 { blur(&mut glow, sw, sh, 3) } for _ in 0..3 { blur(&mut wide, sw, sh, 20) }
        for y in 0..H { for x in 0..W { let (l, g, w) = (desert.light[y * W + x], glow[y / 4 * sw + x / 4], wide[y / 4 * sw + x / 4]); let p = &mut m.px[y * W + x]; for c in 0..3 { let v = l[c] * 1.25 + g[c] * 0.42 + w[c] * [0.55, 0.62, 0.85][c]; if v > 0.0 { p[c] += (1.0 - p[c]) * (1.0 - (-v).exp()) } } } }

        m.mid(&name, 640.0, WHITE, WHITE, t, NAME + 1.5, ASK); m.mid(&tag, 800.0, SOFT, SOFT, t, NAME + 2.1, ASK);
        m.mid(&ask, 690.0, WHITE, WHITE, t, ASK + 0.6, ASK + BAR); m.mid(&just, 660.0, GOLD, PALE, t, ASK + BAR + 0.05, DEMO + 0.15); m.mid(&both, 860.0, SOFT, WHITE, t, ASK + BAR + 0.7, DEMO + 0.15);

        let on = ease((t - DEMO - 0.35) / 1.0) * (1.0 - ease((t - PRIVATE + 0.55) / 0.5));
        if on > 0.0 {
            let y = 200.0 + 40.0 * (1.0 - ease((t - DEMO - 0.35) / 1.2));
            m.slab(370.0, y + 26.0, 1180.0, 420.0, 26.0, [0.0; 3], 0.55 * on, 70.0); m.slab(370.0, y, 1180.0, 420.0, 24.0, [0.070, 0.078, 0.112], 0.96 * on, 0.0);
            m.slab(394.0, y + 62.0, 1132.0, 1.0, 0.0, [0.5, 0.55, 0.7], 0.20 * on, 0.0); m.rim(370.0, y, 1180.0, 420.0, 24.0, [0.70, 0.76, 0.95], 0.42 * on);
            m.text(&notes, 960.0 - notes.w as f32 / 2.0, y + 31.0 - notes.h as f32 * 0.49, SOFT, SOFT, 9.0, on); for i in 0..3 { m.slab(1448.0 + 28.0 * i as f32, y + 25.0, 13.0, 13.0, 6.5, [0.27, 0.30, 0.40], on, 0.0) }
            let fresh = 1.0 - ease((t - LAND - 0.3) / 1.4); let ink = [0, 1, 2].map(|i| mix(WHITE[i], GOLD[i], fresh)); m.text(&body, 424.0, y + 104.0, ink, ink, (t - LAND) / 0.45, on);
            let caret = if t < LAND { 434.0 } else { 434.0 + (body.w as f32 - 6.0) * ease((t - LAND) / 0.45) }; let blink = if t > LAND - 0.1 && t < LAND + 0.7 { 1.0 } else { ease(((t * 1.6).fract() - 0.5).abs() * 6.0 - 0.8) }; m.slab(caret, y + 122.0, 3.0, 50.0, 1.5, GOLD, blink * on, 0.0);
        }
        // The keys, at each press; the captions in between.
        for (at, from, to) in [(PRESS, DEMO + 0.7, PRESS + 0.95), (AGAIN, AGAIN - 0.75, AGAIN + 0.65)] { let a = ease((t - from) / 0.5) * (1.0 - ease((t - to + 0.35) / 0.35)); if a > 0.0 {
            // Linux has three keys, a Mac has one; the last gap has the "or" in it.
            const GAPS: [f32; 4] = [18.0, 18.0, 110.0, 0.0]; let top = 58.0 + 10.0 * (1.0 - a);
            let left = 960.0 - (keys.iter().map(|k| k.1).sum::<f32>() + GAPS.iter().sum::<f32>()) / 2.0; let mut x = left;
            for (i, (word, w)) in keys.iter().enumerate() { let d = t - at + 0.14 - 0.06 * (i % 3) as f32; let down = ease(d / 0.10) * (1.0 - ease((d - 0.32) / 0.22)); m.key(word, x, top, *w, down, a); x += w + GAPS[i] }
            let linux = keys[..3].iter().map(|k| k.1).sum::<f32>() + 36.0; let mac = x - keys[3].1 / 2.0;
            m.text(&or, left + linux + (GAPS[2] - or.w as f32) / 2.0, top + 34.0 - or.h as f32 * 0.49, SOFT, SOFT, 9.0, a);
            for (name, middle) in systems.iter().zip([left + linux / 2.0, mac]) { m.text(name, middle - name.w as f32 / 2.0, top + 103.0 - name.h as f32 * 0.49, SOFT, SOFT, 9.0, a) } } }
        m.mid(&speak, 78.0, WHITE, WHITE, t, PRESS + 1.0, AGAIN - 0.65); m.mid(&lands, 78.0, WHITE, WHITE, t, AGAIN + 0.75, PRIVATE - 0.1);
        if t >= PRESS && !panel.gone() { let (pw, x0, y0) = (panel.width, (W - panel.width) / 2, 594usize); for (i, p) in panel.draw().to_vec().chunks_exact(4).enumerate() { if p[3] > 0 { let (x, y) = (x0 + i % pw, y0 + i / pw); if y < H { let q = &mut m.px[y * W + x]; let k = 1.0 - p[3] as f32 / 255.0; for c in 0..3 { q[c] = q[c] * k + p[2 - c] as f32 / 255.0 } } } } }

        for (a, b, big, small) in &facts { m.mid(big, 650.0, GOLD, PALE, t, a + 0.7, b + 0.05); m.mid(small, 810.0, WHITE, WHITE, t, a + 1.1, b + 0.05) }
        let bye = LONG - 0.9; m.mid(&say, 560.0, GOLD, PALE, t, END + 1.3, bye);
        let pill = ease((t - END - 2.0) / 0.8) * (1.0 - ease((t - bye + 0.45) / 0.45)); let pw = command.w as f32 + 76.0; m.slab(960.0 - pw / 2.0, 756.0, pw, 74.0, 37.0, [0.09, 0.10, 0.145], 0.9 * pill, 0.0); m.rim(960.0 - pw / 2.0, 756.0, pw, 74.0, 37.0, GOLD, 0.55 * pill); m.text(&command, 960.0 - command.w as f32 / 2.0, 793.0 - command.h as f32 * 0.49, WHITE, WHITE, 9.0, pill); m.mid(&version, 885.0, SOFT, SOFT, t, END + 2.5, bye);

        let whole = if short { 1.0 } else { ease(t / 0.9) } * ease((LONG - t) / 0.8); let mut grain = Dice(0x9e37_79b9 ^ (f as u32 + 1).wrapping_mul(2654435761));
        let raw: Vec<u8> = m.px.iter().flat_map(|p| { let n = (grain.roll() - 0.5) * 0.010 + 0.002; p.map(|v| ((v + n) * whole * 255.0) as u8) }).collect(); out.write_all(&raw).unwrap();
    }
}
