//! From sound to text: the speech model, then a light tidy-up and the user's own word list.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tinyasr::{Event, Models, Options, Session, Transcription, Word};

/// The careful text needs at least this share of the fast one's words. Chosen on 81 mixed and 98 Bengali clips.
const ENOUGH: f32 = 0.8;
const FILLERS: [&str; 9] = ["um", "umm", "uh", "uhh", "hmm", "hmmm", "উম", "উমম", "হুমম"];

pub struct Listener {
    models: Models,
    /// One recognition at a time: the live one steps aside for the final one.
    busy: Mutex<()>,
}

impl Listener {
    pub fn load(folder: &Path) -> Result<Self, String> {
        let open = |name: &str| folder.join(name).to_str().map(String::from).ok_or("bad folder name");
        let mut models = Models::load_file(&open("bn.tzf")?, &open("silero_vad.onnx")?).map_err(|e| format!("speech model in {}: {e}", folder.display()))?;
        models.set_threads(std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4)));
        Ok(Listener { models, busy: Mutex::new(()) })
    }

    /// Two passes. The careful one spells English words better but now and then loses a whole sentence, so it is used
    /// unless it is much shorter than the fast one.
    pub fn hear(&self, sound: &[f32]) -> Result<String, String> {
        let _mine = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let fast = self.pass(sound, 1)?;
        let careful = self.pass(sound, 4)?;
        let count = |s: &str| s.split_whitespace().count() as f32;
        Ok(if count(&careful) >= ENOUGH * count(&fast) { careful } else { fast })
    }

    /// Recognizes while the sound is still coming in.
    pub fn live(&self) -> Result<Live<'_>, String> {
        Ok(Live { session: Session::new(&self.models, "bn", Options { beam: 1, ..Options::default() })?, busy: &self.busy, sure: String::new(), guess: String::new() })
    }

    fn pass(&self, sound: &[f32], beam: usize) -> Result<String, String> {
        let mut t = Transcription::new(&self.models, "bn", beam)?;
        t.push(sound);
        t.finish();
        let mut text = String::new();
        join(&mut text, t.flatten());
        Ok(text)
    }
}

fn join(text: &mut String, words: impl IntoIterator<Item = Word>) {
    for word in words {
        if !word.join && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
}

pub struct Live<'a> {
    session: Session<'a>,
    busy: &'a Mutex<()>,
    /// Finished sentences, which stay as they are.
    pub sure: String,
    /// The newest words, which may still change.
    pub guess: String,
}

impl Live<'_> {
    /// Takes the next stretch of sound. True if the words changed.
    pub fn push(&mut self, sound: &[f32]) -> bool {
        let _mine = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for event in self.session.push(sound) {
            match event {
                Event::Commit(words) => join(&mut self.sure, words),
                Event::Replace(words) => {
                    self.sure.clear();
                    join(&mut self.sure, words);
                }
                Event::Partial { open, tail } => {
                    self.guess.clear();
                    join(&mut self.guess, open.into_iter().chain(tail));
                }
                Event::Eou { .. } => continue,
            }
            changed = true;
        }
        changed
    }
}

/// Where the models are: beside the program while developing, or where the package puts them.
pub fn model_folder() -> Option<PathBuf> {
    let mut places = vec![];
    if let Some(p) = std::env::var_os("KOTHA_MODELS") {
        places.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        // The `kotha` command may be a link to the real place.
        let exe = exe.canonicalize().unwrap_or(exe);
        places.extend(exe.ancestors().skip(1).take(4).map(|p| p.join("models")));
        // Inside Kotha.app.
        places.extend(exe.ancestors().nth(2).map(|p| p.join("Resources/models")));
    }
    places.push("/usr/share/kotha/models".into());
    places.into_iter().find(|p| p.join("bn.tzf").is_file())
}

/// The user's corrections: one per line, `what it writes = what I mean`.
pub fn corrections(text: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| {
        let (from, to) = l.split_once('=')?;
        let (from, to) = (from.trim(), to.trim());
        (!from.is_empty()).then(|| (from.to_string(), to.to_string()))
    }).collect();
    // Longest first, so that "Tony Star" wins over "Tony".
    all.sort_by_key(|(from, _)| std::cmp::Reverse(from.chars().count()));
    all
}

fn letter(c: char) -> bool {
    c.is_alphanumeric() || ('\u{980}'..='\u{9ff}').contains(&c) || c == '\u{200c}' || c == '\u{200d}'
}

/// Drops "umm", squeezes the spaces, and applies the corrections. A correction must start at the start of a word. An English one
/// must also end there; a Bengali one may be followed by an ending, so that ডোনিস্টার also fixes ডোনিস্টারের.
pub fn tidy(text: &str, corrections: &[(String, String)]) -> String {
    let kept: Vec<&str> = text.split_whitespace().filter(|w| {
        let bare = w.trim_matches(|c: char| !letter(c)).to_lowercase();
        !FILLERS.contains(&bare.as_str())
    }).collect();
    // The model sometimes ends a sentence twice.
    let text = kept.join(" ").replace("।.", "।").replace("।।", "।");
    let mut out = String::new();
    let mut rest = text.as_str();
    let mut before = ' ';
    'next: while let Some(c) = rest.chars().next() {
        if !letter(before) {
            for (from, to) in corrections {
                let Some(head) = rest.get(..from.len()) else { continue };
                if head.to_lowercase() != from.to_lowercase() {
                    continue;
                }
                let after = rest[from.len()..].chars().next().unwrap_or(' ');
                if letter(after) && from.is_ascii() {
                    continue;
                }
                out.push_str(to);
                // An English name needs a hyphen before a Bengali ending: Tony Stark-এর.
                rest = &rest[from.len()..];
                if letter(after) && to.ends_with(|c: char| c.is_ascii_alphanumeric()) {
                    out.push('-');
                    if let Some(vowel) = standalone(after) {
                        out.push(vowel);
                        rest = &rest[after.len_utf8()..];
                    }
                }
                before = to.chars().last().unwrap_or(' ');
                continue 'next;
            }
        }
        out.push(c);
        before = c;
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// For typing mode. Never Enter or Tab: those could send a form.
pub fn harmless(text: &str) -> String {
    text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect()
}

/// A Bengali vowel sign cannot stand after a hyphen, so it becomes the full letter.
fn standalone(sign: char) -> Option<char> {
    Some(match sign {
        'া' => 'আ', 'ি' => 'ই', 'ী' => 'ঈ', 'ু' => 'উ', 'ূ' => 'ঊ', 'ে' => 'এ', 'ৈ' => 'ঐ', 'ো' => 'ও', 'ৌ' => 'ঔ',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrections_respect_words_and_endings() {
        let list = corrections("# mine\nডোনিস্টার = Tony Stark\nstar = Stark\n\nঋণের খরচ=dinner-এ খরচ\n");
        assert_eq!(tidy("মিটিংটা হচ্ছে। ডোনিস্টারের সাথে", &list), "মিটিংটা হচ্ছে। Tony Stark-এর সাথে");
        assert_eq!(tidy("50 টাকা ঋণের খরচ করতে", &list), "50 টাকা dinner-এ খরচ করতে");
        assert_eq!(tidy("Star starting restar", &list), "Stark starting restar");
    }

    #[test]
    fn never_presses_enter() {
        assert_eq!(harmless("এক\nদুই\tthree\u{1b}\r"), "এক দুই three ");
    }

    #[test]
    fn fillers_go_but_words_stay() {
        assert_eq!(tidy("umm আমি  উম, কালকে Hmm. আসব", &[]), "আমি কালকে আসব");
        assert_eq!(tidy("উমর umbrella", &[]), "উমর umbrella");
        assert_eq!(tidy("", &[]), "");
        assert_eq!(tidy("হয়েছে।.", &[]), "হয়েছে।");
    }
}
