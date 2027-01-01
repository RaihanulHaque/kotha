//! Writes the live words into plain memory. Bengali letters join and change places, so a shaping library decides which glyphs to use.
use ab_glyph::{Font as _, FontRef, GlyphId, PxScale, ScaleFont as _};
use rustybuzz::{Face, UnicodeBuffer};

struct Letters {
    shapes: Face<'static>,
    outlines: FontRef<'static>,
}

pub struct Ink {
    fonts: Vec<Letters>,
}

struct Piece {
    font: usize,
    glyph: u16,
    x: f32,
    y: f32,
}

/// One word, laid out from its own left edge.
struct Block {
    pieces: Vec<Piece>,
    width: f32,
}

/// Fonts in the order we want them, each with a letter it must have.
#[cfg(not(target_os = "macos"))]
const WISHES: [(&str, char); 5] = [("Noto Sans:lang=en", 'a'), ("sans-serif:lang=en", 'a'), ("Noto Sans Bengali:lang=bn", 'ক'), ("sans-serif:lang=bn", 'ক'), (":lang=bn", 'ক')];
/// Every Mac has these. The first font in each file is the regular one.
#[cfg(target_os = "macos")]
const WISHES: [(&str, char); 4] = [("/System/Library/Fonts/HelveticaNeue.ttc", 'a'), ("/System/Library/Fonts/Helvetica.ttc", 'a'), ("/System/Library/Fonts/KohinoorBangla.ttc", 'ক'), ("/System/Library/Fonts/Supplemental/Bangla Sangam MN.ttc", 'ক')];

/// The file of a font, and its place in that file.
#[cfg(not(target_os = "macos"))]
fn find(wish: &str) -> Option<(String, u32)> {
    let found = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", wish]).output().ok()?;
    let found = String::from_utf8_lossy(&found.stdout).into_owned();
    let (file, index) = found.split_once('\n')?;
    // The low half is the font's place in its file; the rest names a variation.
    Some((file.to_string(), index.trim().parse::<u32>().unwrap_or(0) & 0xffff))
}

#[cfg(target_os = "macos")]
fn find(wish: &str) -> Option<(String, u32)> {
    Some((wish.to_string(), 0))
}

impl Ink {
    /// The desktop's own fonts: one for English and one for Bengali.
    pub fn load() -> Ink {
        let mut fonts: Vec<Letters> = Vec::new();
        for (wish, sample) in WISHES {
            if fonts.iter().any(|f| f.shapes.glyph_index(sample).is_some()) {
                continue;
            }
            let Some((file, index)) = find(wish) else { continue };
            let Ok(data) = std::fs::read(file) else { continue };
            // Kept for as long as the program runs.
            let data: &'static [u8] = data.leak();
            if let (Some(shapes), Ok(outlines)) = (Face::from_slice(data, index), FontRef::try_from_slice_and_index(data, index)) {
                if shapes.glyph_index(sample).is_some() {
                    fonts.push(Letters { shapes, outlines });
                }
            }
        }
        Ink { fonts }
    }

    fn block(&self, word: &str, size: f32) -> Block {
        let mut block = Block { pieces: vec![], width: 0.0 };
        // Stretches that one font can write. Signs that both have stay with the letters before them.
        let mut runs: Vec<(usize, String)> = vec![];
        for c in word.chars() {
            let has = |f: usize| self.fonts[f].shapes.glyph_index(c).is_some();
            let joiner = c == '\u{200c}' || c == '\u{200d}';
            match runs.last_mut() {
                Some((font, text)) if joiner || has(*font) => text.push(c),
                _ => match (0..self.fonts.len()).find(|f| has(*f)) {
                    Some(font) => runs.push((font, c.to_string())),
                    None => continue,
                },
            }
        }
        for (font, text) in runs {
            let shapes = &self.fonts[font].shapes;
            let unit = size / shapes.units_per_em() as f32;
            let mut letters = UnicodeBuffer::new();
            letters.push_str(&text);
            let shaped = rustybuzz::shape(shapes, &[], letters);
            for (info, at) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                block.pieces.push(Piece { font, glyph: info.glyph_id as u16, x: block.width + at.x_offset as f32 * unit, y: at.y_offset as f32 * unit });
                block.width += at.x_advance as f32 * unit;
            }
        }
        block
    }

    /// Writes the last lines that fit into `page` (`width` by `height`, 0 to 1 for each pixel). The words in `guess` are fainter.
    pub fn write(&self, sure: &str, guess: &str, size: f32, page: &mut [f32], width: usize, height: usize) {
        page.fill(0.0);
        if self.fonts.is_empty() {
            return;
        }
        let (space, line) = (size * 0.27, size * 1.55);
        let mut lines: Vec<Vec<(f32, Block, f32)>> = vec![vec![]];
        let mut x = 0.0;
        for (word, strength) in sure.split_whitespace().map(|w| (w, 1.0)).chain(guess.split_whitespace().map(|w| (w, 0.72))) {
            let block = self.block(word, size);
            if x > 0.0 && x + block.width > width as f32 {
                lines.push(vec![]);
                x = 0.0;
            }
            let next = x + block.width + space;
            lines.last_mut().unwrap().push((x, block, strength));
            x = next;
        }
        let fit = ((height as f32 / line) as usize).max(1);
        let shown = &lines[lines.len().saturating_sub(fit)..];
        for (row, words) in shown.iter().enumerate() {
            let base = height as f32 - (shown.len() - row) as f32 * line + size * 1.12;
            for (left, block, strength) in words {
                for p in &block.pieces {
                    let font = &self.fonts[p.font];
                    // ab_glyph counts the height from the top to the bottom of a line, not the size of a letter.
                    let scale = PxScale::from(size * font.outlines.height_unscaled() / font.shapes.units_per_em() as f32);
                    let glyph = GlyphId(p.glyph).with_scale_and_position(scale, ab_glyph::point(left + p.x, base - p.y));
                    let Some(outline) = font.outlines.as_scaled(scale).outline_glyph(glyph) else { continue };
                    let corner = outline.px_bounds().min;
                    outline.draw(|dx, dy, cover| {
                        let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
                        if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                            let spot = &mut page[py as usize * width + px as usize];
                            *spot = spot.max(cover.min(1.0) * strength);
                        }
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_both_scripts_and_keeps_the_newest_words() {
        let ink = Ink::load();
        if ink.fonts.len() < 2 {
            eprintln!("skipped: no Bengali and English fonts here");
            return;
        }
        let (width, height) = (300, 80);
        let page = |sure: &str, guess: &str| {
            let mut page = vec![0.0; width * height];
            ink.write(sure, guess, 17.0, &mut page, width, height);
            page
        };
        assert!(page("", "").iter().all(|p| *p == 0.0));
        for text in ["কালকে", "meeting", "Stark-এর"] {
            assert!(page(text, "").iter().sum::<f32>() > 50.0, "{text}");
        }
        // The vowel sign goes before its letter, so the two together are narrower than the sign on its dotted circle plus the letter.
        assert!(ink.block("কি", 17.0).width < ink.block("ক", 17.0).width + ink.block("ি", 17.0).width);
        // Old lines leave, the last ones stay. Each word fills a line, so that the lines break alike with every font.
        let long = "meetingmeetingmeeting ".repeat(40);
        assert_eq!(page(&format!("{long}শেষ কথা"), ""), page(&format!("{long}{long}শেষ কথা"), ""));
        assert_ne!(page(&format!("{long}শেষ কথা"), ""), page(&format!("{long}শেষ গান"), ""));
    }
}
