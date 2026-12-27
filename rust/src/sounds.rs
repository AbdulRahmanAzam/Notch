//! Short, quiet 8-bit blips made in memory, so there are no audio files to ship. Each is made the first time it plays.

use crate::sys::PlaySoundW;

/// Pitch and length in milliseconds; pitch 0 is silence.
const TUNES: [&[(u32, u32)]; 5] = [
    &[(660, 45), (880, 60)],
    &[(523, 60), (659, 60), (784, 60), (1047, 130)],
    &[(520, 60), (390, 90)],
    &[(390, 60), (520, 90)],
    &[(880, 110), (0, 60), (880, 110), (0, 60), (1175, 200)],
];

/// Kept for as long as the app runs, because Windows reads them while they play.
#[derive(Default)]
pub struct Sounds([Option<Vec<u8>>; 5]);

impl Sounds {
    pub fn add(&mut self, on: bool) { self.play(0, on) }
    pub fn done(&mut self, on: bool) { self.play(1, on) }
    pub fn pause(&mut self, on: bool) { self.play(2, on) }
    pub fn resume(&mut self, on: bool) { self.play(3, on) }
    pub fn time_up(&mut self, on: bool) { self.play(4, on) }

    fn play(&mut self, i: usize, on: bool) {
        if !on { return }
        let wav = self.0[i].get_or_insert_with(|| make(TUNES[i]));
        // From memory, without waiting, and no beep when there is no audio device. One that still plays goes first: cut
        // short, it leaves 3 KB behind inside Windows. Only the end of a task's time is worth that.
        unsafe { PlaySoundW(wav.as_ptr(), std::ptr::null_mut(), if i == 4 { 7 } else { 7 | 0x10 }) };
    }
}

fn make(notes: &[(u32, u32)]) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let mut data = vec![];
    for &(hz, ms) in notes {
        let n = RATE * ms / 1000;
        for i in 0..n {
            // A soft square wave with a quick fade at both ends, so notes do not click.
            let phase = (hz as f32 * i as f32 / RATE as f32).fract();
            let fade = (i.min(n - i) as f32 / 120.0).min(1.0) * (1.0 - 0.5 * i as f32 / n as f32);
            let v = if hz == 0 { 0.0 } else if phase < 0.5 { 1500.0 * fade } else { -1500.0 * fade };
            data.extend_from_slice(&(v as i16).to_le_bytes());
        }
    }
    let mut w = vec![];
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    for v in [16, 1 | 1 << 16, RATE, RATE * 2, 2 | 16 << 16] { w.extend_from_slice(&v.to_le_bytes()) }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    w
}
