//! Composes the film's music and sounds, as raw 16-bit stereo at 48 kHz: `music OUT`.
use std::f64::consts::TAU;
const RATE: f64 = 48000.0;
const BAR: f64 = 2.857;
const LONG: f64 = 16.0 * BAR;
type S = Vec<[f64; 2]>;
/// As in film.rs: when a moment of the film comes in the video, and back. Notes come sooner after each other, but keep their pitch
/// and their own length.
const ASK: f64 = 3.0 * BAR;
const INTRO: f64 = 2.95;
fn short() -> bool { std::env::var("KOTHA_CUT").is_ok_and(|c| c == "short") }
fn video(at: f64) -> f64 { if !short() { at } else if at < ASK { INTRO - (ASK - at) / 2.4 } else { INTRO + (at - ASK) / 1.4 } }
fn film(at: f64) -> f64 { if !short() { at } else if at < INTRO { ASK - (INTRO - at) * 2.4 } else { ASK + (at - INTRO) * 1.4 } }
fn ease(x: f64) -> f64 { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }
fn hz(note: f64) -> f64 { 440.0 * 2f64.powf((note - 69.0) / 12.0) }
fn add(s: &mut S, at: f64, long: f64, mut f: impl FnMut(f64) -> [f64; 2]) { let from = (video(at) * RATE) as i64; for i in (-from).max(0)..(long * RATE) as i64 { if let Some(p) = s.get_mut((from + i) as usize) { let v = f(i as f64 / RATE); p[0] += v[0]; p[1] += v[1] } } }
struct Noise(u32);
impl Noise { fn next(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; self.0 as f64 / 2147483648.0 - 1.0 } }

fn key(s: &mut S, at: f64, note: f64, loud: f64, side: f64) {
    // A felt piano: few overtones, which die faster than the note itself.
    let h = hz(note); add(s, at, 4.0, |t| { let hit = (t * 260.0).min(1.0); let mut v = 0.0; for (n, g, d) in [(1.0, 1.0, 1.1), (2.002, 0.34, 2.2), (3.006, 0.13, 3.8), (4.012, 0.05, 6.0)] { v += g * (-t * d * (h / 330.0).powf(0.4)).exp() * (TAU * h * n * t).sin() } let v = v * hit * loud * ease((4.0 - t) / 0.5); [v * (1.0 - 0.45 * side), v * (1.0 + 0.45 * side)] })
}
fn whoosh(s: &mut S, peak: f64, loud: f64) {
    let mut n = Noise(77 + peak as u32); let (mut a, mut b) = ([0.0; 2], [0.0; 2]);
    add(s, film(video(peak) - 1.1).max(0.0), 2.2, |t| { let e = if t < 1.1 { (t / 1.1).powi(3) } else { (1.0 - (t - 1.1) / 1.1).powi(2) }; let cut = 1.0 - (-TAU * (260.0 + 2400.0 * e) / RATE).exp(); let mut o = [0.0; 2]; for c in 0..2 { let x = n.next(); a[c] += (x - a[c]) * cut; b[c] += (a[c] - b[c]) * cut; let pan = if c == 0 { 1.15 - t / 2.2 * 0.7 } else { 0.45 + t / 2.2 * 0.7 }; o[c] = b[c] * e * loud * pan } o })
}
fn boom(s: &mut S, at: f64, loud: f64) { let mut turn = 0.0; add(s, at, 3.0, |t| { turn += (38.0 + 34.0 * (-t * 9.0).exp()) / RATE; let v = (TAU * turn).sin() * (-t * 1.7).exp() * (t * 60.0).min(1.0) * loud * 0.55; [v, v] }) }

/// A hall: eight echoes that feed themselves, then four that smear.
fn hall(dry: &S) -> S {
    let mut out = vec![[0.0; 2]; dry.len()];
    for c in 0..2 {
        let mut combs: Vec<(Vec<f64>, usize, f64)> = [1687, 1601, 2053, 2251, 1901, 2399, 2141, 2503].iter().map(|n| (vec![0.0; n + c * 37], 0, 0.0)).collect(); let mut smear: Vec<(Vec<f64>, usize)> = [347, 113, 487, 241].iter().map(|n| (vec![0.0; n + c * 23], 0)).collect();
        for i in 0..dry.len() { let x = if i >= 1200 { dry[i - 1200][c] * 0.75 + dry[i - 1200][1 - c] * 0.25 } else { 0.0 }; let mut v = 0.0;
            for (line, at, low) in &mut combs { let y = line[*at]; *low += (y - *low) * 0.42; line[*at] = x + *low * 0.885; *at = (*at + 1) % line.len(); v += y }
            for (line, at) in &mut smear { let y = line[*at]; let w = v + y * 0.5; line[*at] = w; v = y - w * 0.5; *at = (*at + 1) % line.len() } out[i][c] = v * 0.125 }
    } out
}

fn main() {
    let real = video(LONG); let n = (real * RATE) as usize; let mut wet: S = vec![[0.0; 2]; n]; let mut dry: S = vec![[0.0; 2]; n];
    // Am9, Fmaj9, C, G: two bars each, twice round.
    let chords: [[f64; 5]; 8] = [[45.0, 57.0, 64.0, 67.0, 71.0], [41.0, 57.0, 60.0, 64.0, 67.0], [48.0, 55.0, 62.0, 64.0, 71.0], [43.0, 55.0, 59.0, 62.0, 69.0], [45.0, 57.0, 60.0, 64.0, 71.0], [41.0, 57.0, 60.0, 64.0, 69.0], [48.0, 55.0, 64.0, 67.0, 74.0], [45.0, 57.0, 64.0, 69.0, 71.0]];
    for (k, chord) in chords.iter().enumerate() { let at = k as f64 * 2.0 * BAR; let long = video(at + 2.0 * BAR) - video(at) + 2.4; let swell = if (5..13).contains(&(2 * k)) { 0.8 } else { 1.0 };
        for (v, note) in chord.iter().enumerate() { let h = hz(*note); let loud = if v == 0 { 0.105 } else { 0.036 } * swell;
            add(&mut wet, at, long, |t| { let e = ease(t / 2.0) * ease((long - t) / 2.4); let open = 0.5 + 0.5 * (t * 0.7 + v as f64 + k as f64).sin(); [-1.0, 1.0].map(|ear: f64| { let mut o = 0.0; for (det, g) in [(-0.0022, 0.5), (0.0019, 0.5)] { let p = TAU * h * (1.0 + det * (1.0 + 0.4 * ear)) * t + ear * 0.6; o += g * (p.sin() + 0.30 * (2.0 * p).sin() * open + 0.13 * (3.0 * p).sin() * open + 0.05 * (4.0 * p).sin() * open * open) } o * e * loud }) }) } }
    // The piano: a few lone notes at first, then a gentle run, thin while someone speaks, full for the reasons, and alone again.
    let beat = BAR / 4.0; let tops = [76.0, 79.0, 83.0, 76.0]; for (i, t) in tops.iter().enumerate() { key(&mut wet, BAR + 0.35 + i as f64 * 2.0 * beat, *t, 0.10, if i % 2 == 0 { -0.6 } else { 0.6 }) }
    let run = [1usize, 2, 3, 4, 3, 2, 4, 3];
    for step in 24..108 { let at = step as f64 * beat / 2.0 * 1.0; let bar = at / BAR; if bar < 3.0 || bar >= 13.4 { continue } let talk = (5.6..8.0).contains(&bar); if talk && step % 2 == 1 { continue }
        let chord = &chords[((bar / 2.0) as usize).min(7)]; let note = chord[run[step % 8]] + 12.0; let loud = if talk { 0.034 } else if bar >= 9.0 { 0.066 } else { 0.052 } * (1.0 + 0.22 * ((step % 4 == 0) as u8 as f64)); key(&mut wet, at, note, loud, if step % 2 == 0 { -0.5 } else { 0.5 }) }
    for (i, note) in [83.0, 79.0, 76.0, 71.0, 76.0].iter().enumerate() { key(&mut wet, 13.5 * BAR + 0.7 + i as f64 * 1.5 * beat, *note, 0.095 - 0.008 * i as f64, if i % 2 == 0 { 0.6 } else { -0.6 }) }
    // Sand moving, and the weight when a shape is made.
    for (at, loud) in [(BAR - 0.1, 0.34), (3.0 * BAR + 0.5, 0.20), (5.0 * BAR + 0.7, 0.20), (9.0 * BAR + 0.1, 0.26), (10.5 * BAR + 0.1, 0.18), (12.0 * BAR + 0.1, 0.18), (13.5 * BAR + 0.1, 0.26), (LONG - 1.6, 0.16)] { whoosh(&mut wet, at, loud) }
    for (at, loud) in [(BAR + 0.75, 0.42), (5.0 * BAR, 0.24), (9.0 * BAR + 0.55, 0.36), (10.5 * BAR + 0.55, 0.26), (12.0 * BAR + 0.55, 0.26), (13.5 * BAR + 0.55, 0.40)] { boom(&mut dry, at, loud) }
    // The keys: three soft clicks. And a small chime when the text lands.
    let press = 5.0 * BAR + 1.75; let again = press + 0.45 + 5.25;
    for at in [press, again] { for (i, h) in [1450.0, 1650.0, 980.0].iter().enumerate() { let mut z = Noise(5 + i as u32); add(&mut dry, at - 0.14 + 0.06 * i as f64, 0.08, |t| { let v = 0.085 * (-t * 150.0).exp() * ((TAU * h * t).sin() + 0.5 * (TAU * 210.0 * t).sin() + 0.35 * z.next()); [v, v] }) } }
    for (i, note) in [83.0, 88.0].iter().enumerate() { key(&mut wet, again + 0.55 + 0.11 * i as f64, *note, 0.085, 0.3 * i as f64) }
    let room = hall(&wet); let out: Vec<u8> = (0..n).flat_map(|i| { let t = i as f64 / RATE; let g = ease(t / if short() { 0.25 } else { 0.8 }) * ease((real - t) / 2.2); [0, 1].map(|c| (((dry[i][c] + wet[i][c] * 0.72 + room[i][c] * 0.62) * g * 1.55).tanh() * 29000.0) as i16) }).flat_map(i16::to_le_bytes).collect();
    std::fs::write(std::env::args().nth(1).expect("music OUT"), out).unwrap();
}
