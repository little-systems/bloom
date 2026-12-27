//! Turns the audio Windows is playing into the levels of the music visualizer.
//!
//! `services.rs` owns the loopback capture; this module only decodes what it
//! captured and measures it, so it can be tested without an audio device.

use std::sync::Arc;

use rustfft::{num_complex::Complex, Fft, FftPlanner};
use windows::Win32::Media::Audio::{WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};

pub const NUM_BANDS: usize = 5;
const FFT_SIZE: usize = 512;
/// The FFT bins each bar covers, from bass to treble.
const BAND_BINS: [(usize, usize); NUM_BANDS] = [(1, 2), (2, 6), (6, 18), (18, 60), (60, 200)];
/// Music carries less energy the higher the frequency.
const BAND_WEIGHTS: [f32; NUM_BANDS] = [1.2, 1.2, 1.5, 2.8, 5.0];
/// What a bar shows when its band is silent.
const RESTING_LEVEL: f32 = 0.18;
/// How much of a band's recent peak is kept after each block.
const PEAK_DECAY: f32 = 0.99;
/// Bars are relative to their band's recent peak, so they move the same however
/// low the player's volume is. A peak never counts as lower than this, about ten
/// times 16-bit dither noise, so silence is not amplified into full bars.
const PEAK_FLOOR: f32 = 0.01;

/// How much of a bar's level is kept after each block while it rises or falls.
/// The bars are drawn as they come, about every third block, so this is all the
/// easing they get: quick to jump on a beat, slower to come down.
const RISE_KEPT: f32 = 0.5;
const FALL_KEPT: f32 = 0.75;

/// How the samples of a stream are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    Float32,
    Int16,
    Int24,
    Int32,
}

impl SampleFormat {
    /// Reads the format `IAudioClient::GetMixFormat` returned. The bit depth
    /// alone is not enough: the usual shared mix is 32-bit float, which has the
    /// same size as 32-bit integers. `None` for a format we can't decode.
    ///
    /// # Safety
    /// `format` must point to a valid `WAVEFORMATEX`, followed by the rest of a
    /// `WAVEFORMATEXTENSIBLE` when its tag and `cbSize` say so.
    pub unsafe fn from_mix_format(format: *const WAVEFORMATEX) -> Option<Self> {
        let base = format.read_unaligned();
        let bits = base.wBitsPerSample;
        let extra =
            std::mem::size_of::<WAVEFORMATEXTENSIBLE>() - std::mem::size_of::<WAVEFORMATEX>();
        match u32::from(base.wFormatTag) {
            WAVE_FORMAT_IEEE_FLOAT => Self::float(bits),
            WAVE_FORMAT_PCM => Self::integer(bits),
            WAVE_FORMAT_EXTENSIBLE if usize::from(base.cbSize) >= extra => {
                let subformat = format
                    .cast::<WAVEFORMATEXTENSIBLE>()
                    .read_unaligned()
                    .SubFormat;
                if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                    Self::float(bits)
                } else if subformat == KSDATAFORMAT_SUBTYPE_PCM {
                    Self::integer(bits)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn float(bits: u16) -> Option<Self> {
        (bits == 32).then_some(Self::Float32)
    }

    fn integer(bits: u16) -> Option<Self> {
        match bits {
            16 => Some(Self::Int16),
            24 => Some(Self::Int24),
            32 => Some(Self::Int32),
            _ => None,
        }
    }

    pub fn bytes(self) -> usize {
        match self {
            Self::Int16 => 2,
            Self::Int24 => 3,
            Self::Float32 | Self::Int32 => 4,
        }
    }

    /// One sample as -1.0..=1.0. `sample` holds exactly `self.bytes()` bytes.
    fn decode(self, sample: &[u8]) -> f32 {
        match (self, sample) {
            (Self::Float32, &[a, b, c, d]) => {
                let value = f32::from_le_bytes([a, b, c, d]);
                // A single NaN would stick in the smoothed levels forever.
                if value.is_finite() {
                    value
                } else {
                    0.0
                }
            }
            (Self::Int16, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32_768.0,
            (Self::Int24, &[a, b, c]) => i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0,
            (Self::Int32, &[a, b, c, d]) => {
                i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0
            }
            _ => 0.0,
        }
    }
}

/// Measures a stream block by block and keeps the latest level of each bar.
pub struct SpectrumAnalyzer {
    format: SampleFormat,
    channels: usize,
    fft: Arc<dyn Fft<f32>>,
    scratch: Vec<Complex<f32>>,
    window: Vec<f32>,
    block: Vec<Complex<f32>>,
    peaks: [f32; NUM_BANDS],
    levels: [f32; NUM_BANDS],
    updated: bool,
}

impl SpectrumAnalyzer {
    pub fn new(format: SampleFormat, channels: usize) -> Self {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / FFT_SIZE as f32).cos()))
            .collect();
        Self {
            format,
            channels: channels.max(1),
            fft,
            scratch,
            window,
            block: Vec::with_capacity(FFT_SIZE),
            peaks: [PEAK_FLOOR; NUM_BANDS],
            levels: [RESTING_LEVEL; NUM_BANDS],
            updated: false,
        }
    }

    /// Forgets the audio from before a stop. The peaks stay: they are the
    /// reference for the volume.
    pub fn restart(&mut self) {
        self.block.clear();
        self.levels = [RESTING_LEVEL; NUM_BANDS];
        self.updated = false;
    }

    /// Adds captured frames, interleaved as they came from the device.
    pub fn push(&mut self, data: &[u8]) {
        let size = self.format.bytes();
        for frame in data.chunks_exact(size * self.channels) {
            let sum: f32 = frame
                .chunks_exact(size)
                .map(|s| self.format.decode(s))
                .sum();
            self.push_sample(sum / self.channels as f32);
        }
    }

    /// Adds frames the device flagged as silent, whose data must be ignored.
    pub fn push_silence(&mut self, frames: usize) {
        for _ in 0..frames {
            self.push_sample(0.0);
        }
    }

    /// The latest levels, or `None` if no block was completed since last time.
    /// A capture wake-up usually completes several blocks; only the last one
    /// can still be seen, so the caller sends it alone.
    pub fn take_levels(&mut self) -> Option<[f32; NUM_BANDS]> {
        std::mem::take(&mut self.updated).then_some(self.levels)
    }

    fn push_sample(&mut self, sample: f32) {
        let windowed = sample * self.window[self.block.len()];
        self.block.push(Complex::new(windowed, 0.0));
        if self.block.len() == FFT_SIZE {
            self.measure_block();
            self.block.clear();
        }
    }

    fn measure_block(&mut self) {
        self.fft
            .process_with_scratch(&mut self.block, &mut self.scratch);
        for (band, &(start, end)) in BAND_BINS.iter().enumerate() {
            let total: f32 = self.block[start..end].iter().map(|bin| bin.norm()).sum();
            let energy = total / (end - start) as f32 * BAND_WEIGHTS[band];
            self.peaks[band] = energy.max(self.peaks[band] * PEAK_DECAY);

            let target = (energy / self.peaks[band].max(PEAK_FLOOR)).powf(0.75);
            let previous = self.levels[band];
            let kept = if target > previous {
                RISE_KEPT
            } else {
                FALL_KEPT
            };
            self.levels[band] = (previous * kept + target * (1.0 - kept)).clamp(RESTING_LEVEL, 1.0);
        }
        self.updated = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn float_format(tag: u32, bits: u16) -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: tag as u16,
            nChannels: 2,
            wBitsPerSample: bits,
            ..Default::default()
        }
    }

    fn extensible(subformat: windows::core::GUID, bits: u16, extra: u16) -> WAVEFORMATEXTENSIBLE {
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                cbSize: extra,
                ..float_format(WAVE_FORMAT_EXTENSIBLE, bits)
            },
            SubFormat: subformat,
            ..Default::default()
        }
    }

    fn detect(format: &WAVEFORMATEXTENSIBLE) -> Option<SampleFormat> {
        unsafe { SampleFormat::from_mix_format((format as *const WAVEFORMATEXTENSIBLE).cast()) }
    }

    /// `frames` stereo float frames of a sine wave.
    fn sine(frequency: f32, amplitude: f32, frames: usize) -> Vec<u8> {
        (0..frames)
            .flat_map(|i| {
                let phase = std::f32::consts::TAU * frequency * i as f32 / RATE;
                let sample = (phase.sin() * amplitude).to_le_bytes();
                [sample, sample].concat()
            })
            .collect()
    }

    fn analyzer() -> SpectrumAnalyzer {
        SpectrumAnalyzer::new(SampleFormat::Float32, 2)
    }

    #[test]
    fn tells_float_from_integer_samples_of_the_same_size() {
        let float = extensible(KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, 32, 22);
        let integer = extensible(KSDATAFORMAT_SUBTYPE_PCM, 32, 22);
        assert_eq!(detect(&float), Some(SampleFormat::Float32));
        assert_eq!(detect(&integer), Some(SampleFormat::Int32));
        assert_eq!(
            detect(&extensible(KSDATAFORMAT_SUBTYPE_PCM, 24, 22)),
            Some(SampleFormat::Int24)
        );

        let plain = |tag, bits| {
            let format = float_format(tag, bits);
            unsafe { SampleFormat::from_mix_format(&format) }
        };
        assert_eq!(
            plain(WAVE_FORMAT_IEEE_FLOAT, 32),
            Some(SampleFormat::Float32)
        );
        assert_eq!(plain(WAVE_FORMAT_PCM, 16), Some(SampleFormat::Int16));
    }

    #[test]
    fn rejects_formats_it_cannot_decode() {
        let unknown = windows::core::GUID::from_u128(0x92);
        assert_eq!(detect(&extensible(unknown, 32, 22)), None);
        // Tagged extensible, but too short to hold a subformat.
        assert_eq!(
            detect(&extensible(KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, 32, 0)),
            None
        );
        assert_eq!(
            detect(&extensible(KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, 64, 22)),
            None
        );
        assert_eq!(detect(&extensible(KSDATAFORMAT_SUBTYPE_PCM, 8, 22)), None);
    }

    #[test]
    fn decodes_samples_to_their_real_amplitude() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        for value in [0.0f32, 0.001, 0.1, -0.1, 1.0, -1.0] {
            assert_eq!(SampleFormat::Float32.decode(&value.to_le_bytes()), value);
        }
        assert!(close(
            SampleFormat::Int16.decode(&(-16_384i16).to_le_bytes()),
            -0.5
        ));
        assert!(close(SampleFormat::Int24.decode(&[0, 0, 0x40]), 0.5));
        assert!(close(SampleFormat::Int24.decode(&[0, 0, 0xC0]), -0.5));
        assert!(close(
            SampleFormat::Int32.decode(&(1i32 << 30).to_le_bytes()),
            0.5
        ));
        assert_eq!(SampleFormat::Float32.decode(&f32::NAN.to_le_bytes()), 0.0);
    }

    #[test]
    fn bars_follow_the_volume() {
        // 281 Hz sits in the second bar.
        let mut analyzer = analyzer();
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE * 8));
        let loud = analyzer.take_levels().unwrap()[1];
        analyzer.push(&sine(281.25, 0.05, FFT_SIZE * 8));
        let quiet = analyzer.take_levels().unwrap()[1];
        assert!(loud > 0.95, "loud: {loud}");
        assert!(quiet < 0.3, "quiet: {quiet}");
    }

    #[test]
    fn a_low_player_volume_does_not_flatten_the_bars() {
        // Treble carries the least energy, so it is the first to vanish.
        let levels_at = |volume: f32| {
            let mut analyzer = analyzer();
            analyzer.push(&sine(10_000.0, 0.1 * volume, FFT_SIZE * 8));
            analyzer.push(&sine(10_000.0, 0.05 * volume, FFT_SIZE * 4));
            analyzer.take_levels().unwrap()[4]
        };
        let (full, low) = (levels_at(1.0), levels_at(0.05));
        assert!(full > 0.5, "full: {full}");
        assert!((full - low).abs() < 0.02, "full: {full}, low: {low}");
    }

    #[test]
    fn dither_noise_is_not_amplified() {
        // One 16-bit step of noise, from a small deterministic generator.
        let mut state = 1u32;
        let noise: Vec<u8> = (0..FFT_SIZE * 16)
            .flat_map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let sample = ((state >> 31) as f32 - 0.5) / 32_768.0;
                [sample.to_le_bytes(), sample.to_le_bytes()].concat()
            })
            .collect();
        let mut analyzer = analyzer();
        analyzer.push(&noise);
        let levels = analyzer.take_levels().unwrap();
        assert!(levels.iter().all(|level| *level < 0.3), "{levels:?}");
    }

    #[test]
    fn each_bar_reacts_to_its_own_frequencies() {
        for (band, frequency) in [94.0, 281.0, 1_000.0, 3_500.0, 10_000.0].iter().enumerate() {
            let mut analyzer = analyzer();
            // Peaks as if music had been playing, lower towards the treble, so what
            // leaks into a neighbouring band is not a full bar.
            for (i, (start, _)) in BAND_BINS.iter().enumerate() {
                analyzer.peaks[i] = 40.0 / *start as f32;
            }
            analyzer.push(&sine(*frequency, 0.5, FFT_SIZE * 4));
            let levels = analyzer.take_levels().unwrap();
            let highest = (0..NUM_BANDS)
                .max_by(|a, b| levels[*a].total_cmp(&levels[*b]))
                .unwrap();
            assert_eq!(highest, band, "{frequency} Hz: {levels:?}");
        }
    }

    #[test]
    fn silence_rests_the_bars() {
        let mut analyzer = analyzer();
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE * 4));
        analyzer.push_silence(FFT_SIZE * 8);
        assert_eq!(analyzer.take_levels(), Some([RESTING_LEVEL; NUM_BANDS]));
    }

    #[test]
    fn a_restart_does_not_resume_on_old_audio() {
        let mut analyzer = analyzer();
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE * 4 + 100));
        analyzer.restart();
        assert_eq!(analyzer.take_levels(), None);
        analyzer.push_silence(FFT_SIZE);
        assert_eq!(analyzer.take_levels(), Some([RESTING_LEVEL; NUM_BANDS]));
    }

    #[test]
    fn reports_once_per_wake_up_however_many_blocks_arrived() {
        let mut analyzer = analyzer();
        assert_eq!(analyzer.take_levels(), None);
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE * 3));
        assert!(analyzer.take_levels().is_some());
        assert_eq!(analyzer.take_levels(), None);
        // A block split across two captures still counts as one.
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE - 1));
        assert_eq!(analyzer.take_levels(), None);
        analyzer.push(&sine(281.25, 0.5, 1));
        assert!(analyzer.take_levels().is_some());
    }

    #[test]
    fn invalid_samples_do_not_freeze_the_bars() {
        let mut analyzer = analyzer();
        let broken: Vec<u8> = [f32::NAN, f32::INFINITY]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        analyzer.push(&broken.repeat(FFT_SIZE));
        analyzer.push(&sine(281.25, 0.5, FFT_SIZE * 4));
        let levels = analyzer.take_levels().unwrap();
        assert!(levels.iter().all(|level| level.is_finite()));
        assert!(levels[1] > 0.9);
    }
}
