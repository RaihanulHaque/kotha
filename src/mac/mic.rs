//! The microphone on a Mac, through the system's Audio Queue. It follows the user's choice of microphone and gives us 16 kHz itself.
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::thread::sleep;
use std::time::Duration;

#[repr(C)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}

/// The beginning of Apple's AudioQueueBuffer. The system makes these, we only read them.
#[repr(C)]
struct Buffer {
    capacity: u32,
    data: *const f32,
    bytes: u32,
}

type Queue = *mut c_void;
type Callback = extern "C" fn(*mut c_void, Queue, *mut Buffer, *const c_void, u32, *const c_void);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewInput(format: *const Format, call: Callback, user: *mut c_void, run_loop: *const c_void, mode: *const c_void, flags: u32, queue: *mut Queue) -> i32;
    fn AudioQueueAllocateBuffer(queue: Queue, bytes: u32, buffer: *mut *mut Buffer) -> i32;
    fn AudioQueueEnqueueBuffer(queue: Queue, buffer: *mut Buffer, packets: u32, descriptions: *const c_void) -> i32;
    fn AudioQueueStart(queue: Queue, when: *const c_void) -> i32;
    fn AudioQueueDispose(queue: Queue, now: u8) -> i32;
}

/// Yes, no, or None while the user has not been asked.
pub fn allowed() -> Option<bool> {
    let sound = unsafe { AVMediaTypeAudio }?;
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(sound) } {
        AVAuthorizationStatus::Authorized => Some(true),
        AVAuthorizationStatus::NotDetermined => None,
        _ => Some(false),
    }
}

/// Shows the system's question, if the user has not answered it yet.
pub fn ask() {
    if let (None, Some(sound)) = (allowed(), unsafe { AVMediaTypeAudio }) {
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(sound, &RcBlock::new(|_: Bool| {})) };
    }
}

struct Keeper<F> {
    keep: F,
    length: AtomicUsize,
}

extern "C" fn came<F: Fn(&[f32]) -> usize>(user: *mut c_void, queue: Queue, buffer: *mut Buffer, _: *const c_void, _: u32, _: *const c_void) {
    // Both live until the queue is disposed of, which waits for us.
    let (keeper, full) = unsafe { (&*(user as *const Keeper<F>), &*buffer) };
    if full.bytes >= 4 {
        keeper.length.store((keeper.keep)(unsafe { std::slice::from_raw_parts(full.data, full.bytes as usize / 4) }), Relaxed);
    }
    unsafe { AudioQueueEnqueueBuffer(queue, buffer, 0, null()) };
}

/// Gives all sound to `keep` until it is told to stop, or `keep` has `longest` samples.
pub fn record<F: Fn(&[f32]) -> usize + Send + Sync>(stopping: &AtomicBool, longest: usize, keep: F) {
    // Without the permission the system would give us silence.
    if allowed() == Some(false) {
        return;
    }
    // Packed 32-bit floats.
    let format = Format { rate: crate::ears::RATE as f64, id: u32::from_be_bytes(*b"lpcm"), flags: 1 | 8, packet_bytes: 4, packet_frames: 1, frame_bytes: 4, channels: 1, bits: 32, reserved: 0 };
    let keeper = Keeper { keep, length: AtomicUsize::new(0) };
    let mut queue: Queue = null_mut();
    unsafe {
        if AudioQueueNewInput(&format, came::<F>, &raw const keeper as *mut c_void, null(), null(), 0, &mut queue) != 0 {
            return;
        }
        let mut good = true;
        for _ in 0..4 {
            let mut buffer = null_mut();
            // 40 ms each.
            good &= AudioQueueAllocateBuffer(queue, 2560, &mut buffer) == 0 && AudioQueueEnqueueBuffer(queue, buffer, 0, null()) == 0;
        }
        if good && AudioQueueStart(queue, null()) == 0 {
            while !stopping.load(Relaxed) && keeper.length.load(Relaxed) < longest {
                sleep(Duration::from_millis(10));
            }
        }
        // At once, and returns only when `came` will not be called again.
        AudioQueueDispose(queue, 1);
    }
}
