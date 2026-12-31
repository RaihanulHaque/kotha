//! The microphone, through whichever recorder the system already has: no extra libraries, and it follows the user's own choice
//! of microphone. The sound stays in memory and is never written to disk.
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const RATE: usize = 16000;
const LONGEST: usize = RATE * 60 * 10;
const RECORDERS: [&[&str]; 3] = [
    &["parec", "--rate=16000", "--channels=1", "--format=s16le", "--latency-msec=30", "--raw"],
    &["arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"],
    &["pw-record", "--rate", "16000", "--channels", "1", "--format", "s16", "--raw", "-"],
];

pub struct Ears {
    child: Arc<Mutex<Option<Child>>>,
    stopping: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    sound: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
}

/// Hears the same sound as it comes in, for the live words.
pub struct Tap {
    sound: Arc<Mutex<Vec<f32>>>,
    stopping: Arc<AtomicBool>,
    heard: usize,
}

impl Tap {
    pub fn over(&self) -> bool {
        self.stopping.load(Relaxed)
    }

    /// What came in since the last time, or None once the recording is over.
    pub fn next(&mut self) -> Option<Vec<f32>> {
        while !self.over() {
            let new = self.sound.lock().unwrap().get(self.heard..).unwrap_or_default().to_vec();
            if !new.is_empty() {
                self.heard += new.len();
                return Some(new);
            }
            thread::sleep(Duration::from_millis(40));
        }
        None
    }
}

/// How loud a stretch of sound feels, 0 to 1: about -55 dB is silence, and -18 dB is a clear voice.
pub fn loudness(sound: &[f32]) -> f32 {
    let mean = sound.iter().map(|x| x * x).sum::<f32>() / sound.len().max(1) as f32;
    ((10.0 * (mean + 1e-9).log10() + 55.0) / 37.0).clamp(0.0, 1.0)
}

impl Ears {
    pub fn open() -> Ears {
        let (child, stopping, level) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let sound = Arc::new(Mutex::new(Vec::new()));
        let (c, s, l, all) = (child.clone(), stopping.clone(), level.clone(), sound.clone());
        let reader = thread::spawn(move || {
            let mut length = 0;
            for command in RECORDERS {
                let Ok(mut started) = Command::new(command[0]).args(&command[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { continue };
                let mut out = started.stdout.take().unwrap();
                *c.lock().unwrap() = Some(started);
                let (mut piece, mut left) = ([0u8; 1280], 0);
                while !s.load(Relaxed) && length < LONGEST {
                    let Ok(got) = out.read(&mut piece[left..]) else { break };
                    if got == 0 {
                        break;
                    }
                    let whole = (left + got) & !1;
                    let new: Vec<f32> = piece[..whole].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
                    length += new.len();
                    l.store(loudness(&new).to_bits(), Relaxed);
                    all.lock().unwrap().extend(new);
                    left = left + got - whole;
                    piece[0] = piece[whole.min(1279)];
                }
                if let Some(mut started) = c.lock().unwrap().take() {
                    let _ = started.kill();
                    let _ = started.wait();
                }
                // A recorder that starts and gives nothing is broken here: try the next one.
                if length > 0 || s.load(Relaxed) {
                    break;
                }
            }
        });
        Ears { child, stopping, reader: Some(reader), sound, level }
    }

    pub fn tap(&self) -> Tap {
        Tap { sound: self.sound.clone(), stopping: self.stopping.clone(), heard: 0 }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }

    /// Everything heard. Listens a moment longer first, because people press the key while finishing the last word.
    pub fn close(mut self) -> Vec<f32> {
        thread::sleep(Duration::from_millis(220));
        self.halt();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        std::mem::take(&mut *self.sound.lock().unwrap())
    }

    fn halt(&self) {
        self.stopping.store(true, Relaxed);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.halt();
    }
}
