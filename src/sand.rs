//! The sand: a few thousand grains that drift in a ribbon while you speak, gather in a ring while the text is being worked
//! out, and fall away when it is done. Draws into plain memory, so it can be looked at and tested without a screen.
use crate::ink::Ink;
use std::f32::consts::TAU;

pub const WIDTH: f32 = 460.0;
pub const HEIGHT: f32 = 132.0;
/// Room above the sand for three lines of live words. The glass grows into it when the first word comes.
pub const ABOVE: f32 = 98.0;
const MARGIN: f32 = 28.0;
const LETTERS: f32 = 17.0;
const GRAINS: usize = 4600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    /// Following the voice.
    Listening,
    /// Turning in a ring while the text is made.
    Thinking,
    /// Falling away: the text is on its way.
    Done,
    /// Falling away, in ember red: nothing was heard, or something broke.
    Sorry,
}

struct Grain {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    /// Where along the ribbon or the ring it belongs, 0 to 1.
    along: f32,
    /// How far from the middle of the ribbon it keeps, about -2 to 2.
    aside: f32,
    /// Its own rhythm, 0 to 1.
    own: f32,
    size: f32,
    colour: [f32; 3],
}

pub struct Sand {
    grains: Vec<Grain>,
    light: Vec<[f32; 3]>,
    pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
    scale: f32,
    time: f32,
    level: f32,
    mood: Mood,
    since: f32,
    /// How visible the whole thing is, 0 to 1.
    shown: f32,
    /// The live words, 0 to 1 for each pixel of their own page, and how far the glass has grown for them.
    page: Vec<f32>,
    page_size: (usize, usize),
    written: bool,
    open: f32,
}

struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16777216.0
    }
    fn bell(&mut self) -> f32 {
        (self.roll() + self.roll() + self.roll() + self.roll() - 2.0) * 1.7
    }
}

/// Moonlight: silver, with one grain in five in warm gold. Red, green, blue.
/// The desert gold it had before: [0.95, 0.70, 0.36], [0.98, 0.80, 0.50], [0.82, 0.50, 0.24], [1.0, 0.88, 0.64], [0.92, 0.58, 0.38], on glass [1.0, 0.98, 1.32].
const TONES: [[f32; 3]; 5] = [[0.92, 0.92, 0.96], [0.72, 0.74, 0.82], [1.0, 1.0, 1.0], [0.84, 0.86, 0.94], [0.98, 0.80, 0.50]];
/// The tint of the dark glass behind it.
const GLASS: [f32; 3] = [0.9, 1.0, 1.5];

impl Sand {
    pub fn new(scale: f32) -> Self {
        let (width, height) = ((WIDTH * scale) as usize, ((ABOVE + HEIGHT) * scale) as usize);
        let page_size = (((WIDTH - 2.0 * MARGIN) * scale) as usize, ((ABOVE - 16.0) * scale) as usize);
        let mut dice = Dice(0x5eed_ba11);
        let grains = (0..GRAINS).map(|_| {
            let along = dice.roll();
            Grain {
                x: along * WIDTH, y: HEIGHT * (0.75 + 0.3 * dice.roll()), vx: 0.0, vy: 0.0, along,
                aside: dice.bell(), own: dice.roll(), size: 0.50 + 0.55 * dice.roll().powi(3),
                colour: TONES[(dice.roll() * 4.999) as usize],
            }
        }).collect();
        Sand { grains, light: vec![[0.0; 3]; width * height], pixels: vec![0; width * height * 4], width, height, scale, time: 0.0, level: 0.0,
            mood: Mood::Listening, since: 0.0, shown: 0.0,
            page: vec![0.0; page_size.0 * page_size.1], page_size, written: false, open: 0.0 }
    }

    pub fn set(&mut self, mood: Mood) {
        if mood != self.mood {
            self.mood = mood;
            self.since = 0.0;
        }
    }

    /// Shows the words heard so far.
    pub fn write(&mut self, ink: &Ink, sure: &str, guess: &str) {
        ink.write(sure, guess, LETTERS * self.scale, &mut self.page, self.page_size.0, self.page_size.1);
        self.written = self.page.iter().any(|p| *p > 0.0);
    }

    /// The part of the picture above the glass, which is empty: clicks there belong to the window underneath.
    pub fn empty(&self) -> usize {
        if self.written { 0 } else { (ABOVE * self.scale) as usize }
    }

    /// True once it has faded away completely.
    pub fn gone(&self) -> bool {
        matches!(self.mood, Mood::Done | Mood::Sorry) && self.shown <= 0.0
    }

    /// Moves everything on by `dt` seconds. `voice` is how loud the speaker is, 0 to 1.
    pub fn step(&mut self, dt: f32, voice: f32) {
        let dt = dt.min(0.05);
        self.time += dt;
        self.since += dt;
        // Rises quickly with the voice and sinks slowly, like something with weight.
        let pull = if voice > self.level { 14.0 } else { 3.2 };
        self.level += (voice - self.level) * (pull * dt).min(1.0);
        let leaving = match self.mood {
            Mood::Done => self.since > 0.30,
            Mood::Sorry => self.since > 0.80,
            _ => false,
        };
        self.shown = (self.shown + if leaving { -dt / 0.55 } else { dt / 0.30 }).clamp(0.0, 1.0);
        self.open += (self.written as u8 as f32 - self.open) * (9.0 * dt).min(1.0);
        let (t, level, mood, since) = (self.time, self.level, self.mood, self.since);
        for g in &mut self.grains {
            // A slow, invisible wind, so that no two grains move alike.
            let wind = ((g.y * 0.045 + t * 0.7 + g.own * 2.0).sin() + (g.x * 0.021 - t * 0.5).cos()) * 9.0;
            let lift = ((g.x * 0.028 - t * 0.9 + g.own * 3.0).sin() + (g.y * 0.05 + t * 0.6).cos()) * 7.0;
            match mood {
                Mood::Listening => {
                    let was = g.along;
                    g.along = (g.along + dt * (0.018 + 0.030 * g.own + 0.05 * level)).fract();
                    let x = 26.0 + g.along * (WIDTH - 52.0);
                    if g.along < was {
                        (g.x, g.vx, g.vy) = (x, 0.0, 0.0);
                    }
                    let edge = (g.along * TAU / 2.0).sin();
                    let strand = (g.own * 3.0).floor();
                    let swell = 5.0 + 30.0 * level;
                    let wave = (g.along * 7.5 - t * 1.5 + strand * 1.9).sin() * 0.62 + (g.along * 13.0 + t * 2.3 + strand * 0.8).sin() * 0.38 * (0.35 + level);
                    let y = HEIGHT / 2.0 + edge * (wave * swell + g.aside * (2.6 + 5.5 * level));
                    pull_to(g, x, y, 26.0, 7.5, wind, lift * (0.6 + 2.2 * level), dt);
                }
                Mood::Thinking => {
                    let turn = g.along * TAU + t * (1.15 + 0.35 * g.own);
                    let radius = 31.0 + g.aside * 3.6 + 2.5 * (t * 2.2).sin();
                    let x = WIDTH / 2.0 + turn.cos() * radius * 1.12;
                    let y = HEIGHT / 2.0 + turn.sin() * radius;
                    pull_to(g, x, y, 34.0 * (since * 2.5).min(1.0) + 6.0, 8.0, wind * 0.5, lift * 0.5, dt);
                }
                Mood::Done | Mood::Sorry => {
                    g.vx += (wind * 5.0 + (g.y * 0.06 + g.own * 9.0 + t).sin() * 60.0 - g.vx * 1.6) * dt;
                    g.vy += (40.0 + 330.0 * g.own * g.own + lift * 6.0 - g.vy * 1.3) * dt * (since * 3.0).min(1.0);
                    g.x += g.vx * dt;
                    g.y += g.vy * dt;
                }
            }
        }
    }

    /// Paints the current moment: blue, green, red, alpha for each pixel, already multiplied by alpha, as X11 wants it.
    pub fn draw(&mut self) -> &[u8] {
        self.light.iter_mut().for_each(|p| *p = [0.0; 3]);
        let (w, h, s) = (self.width as i32, self.height as i32, self.scale);
        for g in &self.grains {
            let edge = match self.mood {
                Mood::Listening => ((g.x - 26.0) / (WIDTH - 52.0)).clamp(0.0, 1.0),
                _ => 0.5,
            };
            let edge = (edge * TAU / 2.0).sin().sqrt();
            let floor = ((HEIGHT - 8.0 - g.y) / 14.0).clamp(0.0, 1.0) * ((g.y - 6.0) / 10.0).clamp(0.0, 1.0);
            let shimmer = 0.58 + 0.42 * (self.time * (1.0 + 2.6 * g.own) + g.own * 40.0).sin();
            // Now and then a grain catches the light.
            let glint = (self.time * (0.5 + g.own) + g.own * 977.0 + g.aside * 31.0).sin().max(0.0).powi(90) * 1.5;
            let bright = (0.46 * shimmer + glint) * edge * floor * (0.85 + 0.5 * self.level);
            if bright < 0.004 {
                continue;
            }
            let colour = if self.mood == Mood::Sorry { [0.95, 0.42, 0.32] } else { g.colour };
            let (cx, cy, r) = (g.x * s, (g.y + ABOVE) * s, (g.size + glint * 0.25) * s);
            let reach = (r * 1.9).ceil() as i32;
            for y in (cy as i32 - reach).max(0)..=(cy as i32 + reach).min(h - 1) {
                for x in (cx as i32 - reach).max(0)..=(cx as i32 + reach).min(w - 1) {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    let f = 1.0 - (dx * dx + dy * dy) / (r * r * 3.2);
                    if f > 0.0 {
                        let add = f * f * bright;
                        let p = &mut self.light[(y * w + x) as usize];
                        for c in 0..3 {
                            p[c] += colour[c] * add;
                        }
                    }
                }
            }
        }
        let shown = self.shown * self.shown * (3.0 - 2.0 * self.shown);
        let above = ABOVE * (1.0 - self.open) * s;
        let (half_w, half_h, round) = (self.width as f32 / 2.0, (self.height as f32 - above) / 2.0, 34.0 * s);
        let (left, top) = ((MARGIN * s) as usize, (13.0 * s) as usize);
        let ink = ((self.open - 0.5) * 2.0).max(0.0);
        for (i, (p, out)) in self.light.iter().zip(self.pixels.chunks_exact_mut(4)).enumerate() {
            let (x, y) = ((i % self.width) as f32 + 0.5 - half_w, (i / self.width) as f32 + 0.5 - above - half_h);
            // Distance outside a rounded rectangle: a dark glass that keeps the sand readable on white pages.
            let (qx, qy) = (x.abs() - (half_w - 6.0 * s) + round, y.abs() - (half_h - 6.0 * s) + round);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - round;
            let glass = (0.5 - outside).clamp(0.0, 1.0);
            let halo = if outside > 0.0 { (1.0 - outside / (6.0 * s)).max(0.0).powi(2) * 0.22 } else { 0.0 };
            let rim = (1.0 - (outside + 0.8 * s).abs() / (0.9 * s)).max(0.0) * 0.10 * glass;
            let deep = 0.045 + 0.025 * (1.0 - (y / half_h).abs());
            let alpha = (0.86 * glass).max(halo);
            let (column, row) = ((i % self.width).wrapping_sub(left), (i / self.width).wrapping_sub(top));
            let letter = if column < self.page_size.0 && row < self.page_size.1 { self.page[row * self.page_size.0 + column] * ink * glass } else { 0.0 };
            for (c, tint) in [(2usize, GLASS[0]), (1, GLASS[1]), (0, GLASS[2])] {
                // Soft shoulder, so that crowded sand glows instead of turning flat white.
                let grains = 1.0 - (-p[2 - c] * 1.25).exp();
                let value = (deep * tint * glass + rim + grains * glass * (1.0 - deep)).min(1.0).min(alpha.max(grains * glass));
                // Soft white, like the brightest sand.
                let value = value + ([0.97, 0.95, 0.94][c] - value) * letter;
                out[c] = (value * shown * 255.0) as u8;
            }
            let brightest = out[0].max(out[1]).max(out[2]);
            out[3] = ((alpha * shown * 255.0) as u8).max(brightest);
        }
        &self.pixels
    }
}

fn pull_to(g: &mut Grain, x: f32, y: f32, spring: f32, drag: f32, wind: f32, lift: f32, dt: f32) {
    g.vx += ((x - g.x) * spring - g.vx * drag + wind) * dt;
    g.vy += ((y - g.y) * spring - g.vy * drag + lift) * dt;
    g.x += g.vx * dt;
    g.y += g.vy * dt;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(sand: &mut Sand, seconds: f32, voice: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            sand.step(1.0 / 60.0, voice);
        }
    }

    #[test]
    fn colours_never_exceed_alpha_and_it_leaves_completely() {
        let mut sand = Sand::new(1.0);
        run(&mut sand, 1.5, 0.8);
        assert!(sand.draw().chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        sand.set(Mood::Done);
        assert!(!sand.gone());
        run(&mut sand, 1.2, 0.0);
        assert!(sand.gone());
        assert!(sand.draw().iter().all(|b| *b == 0));
    }

    #[test]
    fn the_glass_grows_only_for_words() {
        let mut sand = Sand::new(1.0);
        run(&mut sand, 1.0, 0.5);
        let top = |sand: &mut Sand| { let w = sand.width; sand.draw()[..w * 40 * 4].iter().map(|b| *b as u32).sum::<u32>() };
        assert_eq!(top(&mut sand), 0);
        assert!(sand.empty() > 0);
        sand.page.fill(0.5);
        sand.written = true;
        run(&mut sand, 1.0, 0.5);
        assert!(top(&mut sand) > 0);
        assert_eq!(sand.empty(), 0);
        assert!(sand.draw().chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }

    #[test]
    fn a_louder_voice_spreads_the_sand() {
        let spread = |voice| {
            let mut sand = Sand::new(1.0);
            run(&mut sand, 3.0, voice);
            sand.grains.iter().map(|g| (g.y - HEIGHT / 2.0).abs()).sum::<f32>() / GRAINS as f32
        };
        assert!(spread(0.9) > 2.0 * spread(0.0));
    }
}
