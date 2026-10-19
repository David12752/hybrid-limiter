//! CLI tool: render an audio file through the hybrid mastering limiter offline.
//!
//! Reads a WAV file from disk, processes it through the full DSP chain, and
//! writes the output as a 32-bit float WAV. An optional gain-reduction CSV
//! can be written for later analysis by `scripts/analyze_measurements.py`.
//!
//! # Usage
//! ```text
//! limiter_render --input in.wav --output out.wav [OPTIONS]
//!
//! Options:
//!   --input <path>           Input WAV (required)
//!   --output <path>          Output WAV (required)
//!   --threshold <dB>         Threshold in dBFS [default: -1.0]
//!   --ceiling <dBTP>         Output ceiling [default: -0.3]
//!   --style <name>           transparent|punchy|aggressive|safe [default: transparent]
//!   --lookahead <ms>         0.5 – 10.0 ms [default: 5.0]
//!   --release <ms>           Release time ms [default: 100.0]
//!   --character <mode>       off|transparent|analog|tape [default: off]
//!   --character-amount <f>   0.0 – 1.0 [default: 0.0]
//!   --dc-removal <on|off>    6 Hz DC-blocker HPF [default: off]
//!   --gr-csv <path>          Write gain-reduction trace CSV (optional)
//!   --help                   Print this message
//! ```

use hybrid_limiter::dsp::{
    character::{CharacterMode, CharacterRouting, CharacterStage},
    classifier::{EventClassification, EventClassifier},
    detectors::{DetectorBank, ReleaseMode},
    gain_computer::{GainComputer, GainStyle},
    lookahead::LookaheadBuffer,
    pre_emphasis::PreEmphasisFilter,
    stereo_link::StereoLinker,
    utils::db_to_linear,
};

use std::{
    fs::File,
    io::{BufWriter, Write},
};

// ─── Configuration ────────────────────────────────────────────────────────────

struct Config {
    input:            String,
    output:           String,
    threshold_db:     f32,
    ceiling_db:       f32,
    style:            GainStyle,
    lookahead_ms:     f32,
    release_ms:       f32,
    character_mode:   Option<CharacterMode>,
    character_amount: f32,
    dc_removal:       bool,
    gr_csv:           Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            input:            String::new(),
            output:           String::new(),
            threshold_db:     -1.0,
            ceiling_db:       -0.3,
            style:            GainStyle::Transparent,
            lookahead_ms:     5.0,
            release_ms:       100.0,
            character_mode:   None,
            character_amount: 0.0,
            // DC blocker is opt-in: modern audio rarely has DC offset, and the
            // 6 Hz one-pole HPF introduces measurable phase smear (≈ 0.7° at
            // 1 kHz, ≈ 17° at 20 Hz) that destroys null-test transparency.
            dc_removal:       false,
            gr_csv:           None,
        }
    }
}

// ─── Argument parsing ─────────────────────────────────────────────────────────

fn print_usage() {
    eprintln!(
        "limiter_render — Hybrid Mastering Limiter offline renderer\n\
         \n\
         USAGE:\n\
         \t limiter_render --input <in.wav> --output <out.wav> [OPTIONS]\n\
         \n\
         OPTIONS:\n\
         \t --threshold <dB>         Threshold dBFS           [default: -1.0]\n\
         \t --ceiling   <dBTP>       Output ceiling dBTP      [default: -0.3]\n\
         \t --style     <name>       transparent|punchy|aggressive|safe\n\
         \t --lookahead <ms>         Lookahead time ms        [default: 5.0]\n\
         \t --release   <ms>         Release time ms          [default: 100.0]\n\
         \t --character <mode>       off|transparent|analog|tape\n\
         \t --character-amount <f>   0.0 – 1.0               [default: 0.0]\n\
         \t --gr-csv <path>          Write GR trace CSV\n\
         \t --help                   Print this message"
    );
}

fn parse_args(args: &[String]) -> Result<Config, String> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        std::process::exit(0);
    }

    let mut cfg = Config::default();
    let mut i = 1_usize;

    while i < args.len() {
        let key = args[i].as_str();
        let nxt = args.get(i + 1);
        let require_next = |label: &str| -> Result<&str, String> {
            nxt.map(|s| s.as_str())
               .ok_or_else(|| format!("{label} requires a value"))
        };

        match key {
            "--input"  | "-i" => { cfg.input  = require_next("--input")?.to_string();  i += 2; }
            "--output" | "-o" => { cfg.output = require_next("--output")?.to_string(); i += 2; }
            "--threshold" => {
                cfg.threshold_db = require_next("--threshold")?
                    .parse().map_err(|_| "--threshold: not a number")?;
                i += 2;
            }
            "--ceiling" => {
                cfg.ceiling_db = require_next("--ceiling")?
                    .parse().map_err(|_| "--ceiling: not a number")?;
                i += 2;
            }
            "--style" => {
                cfg.style = match require_next("--style")? {
                    "transparent" => GainStyle::Transparent,
                    "punchy"      => GainStyle::Punchy,
                    "aggressive"  => GainStyle::Aggressive,
                    "safe"        => GainStyle::Safe,
                    other         => return Err(format!("--style: unknown '{other}'")),
                };
                i += 2;
            }
            "--lookahead" => {
                cfg.lookahead_ms = require_next("--lookahead")?
                    .parse().map_err(|_| "--lookahead: not a number")?;
                if !(0.5_f32..=10.0).contains(&cfg.lookahead_ms) {
                    return Err(format!(
                        "--lookahead must be 0.5–10.0 ms, got {}",
                        cfg.lookahead_ms
                    ));
                }
                i += 2;
            }
            "--release" => {
                cfg.release_ms = require_next("--release")?
                    .parse().map_err(|_| "--release: not a number")?;
                i += 2;
            }
            "--character" => {
                cfg.character_mode = match require_next("--character")? {
                    "off"         => None,
                    "transparent" => Some(CharacterMode::Transparent),
                    "analog"      => Some(CharacterMode::Analog),
                    "tape"        => Some(CharacterMode::Tape),
                    other         => return Err(format!("--character: unknown '{other}'")),
                };
                i += 2;
            }
            "--character-amount" => {
                cfg.character_amount = require_next("--character-amount")?
                    .parse().map_err(|_| "--character-amount: not a number")?;
                i += 2;
            }
            "--dc-removal" => {
                cfg.dc_removal = match require_next("--dc-removal")? {
                    "on"  | "true"  | "1" => true,
                    "off" | "false" | "0" => false,
                    other => return Err(format!("--dc-removal: expected on|off, got '{other}'")),
                };
                i += 2;
            }
            "--gr-csv" => {
                cfg.gr_csv = Some(require_next("--gr-csv")?.to_string());
                i += 2;
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }

    if cfg.input.is_empty()  { return Err("--input is required".to_string()); }
    if cfg.output.is_empty() { return Err("--output is required".to_string()); }
    Ok(cfg)
}

// ─── WAV I/O ──────────────────────────────────────────────────────────────────

/// Normalise an integer WAV sample to f32 in [-1, +1].
#[inline]
fn int_to_f32(sample: i32, bits: u16) -> f32 {
    let max = (1_i64 << (bits - 1)) as f32;
    sample as f32 / max
}

/// Read a WAV file and deinterleave into per-channel f32 buffers.
///
/// Supports: 16-bit int, 24-bit int, 32-bit int, 32-bit float.
fn read_wav(path: &str) -> Result<(Vec<Vec<f32>>, u32), String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("Cannot open '{}': {e}", path))?;

    let spec     = reader.spec();
    let n_ch     = spec.channels as usize;
    let n_frames = reader.len() as usize;

    let mut ch_data: Vec<Vec<f32>> = (0..n_ch)
        .map(|_| Vec::with_capacity(n_frames))
        .collect();

    match spec.sample_format {
        hound::SampleFormat::Float => {
            for (idx, s) in reader.samples::<f32>().enumerate() {
                let s = s.map_err(|e| format!("Read error at sample {idx}: {e}"))?;
                ch_data[idx % n_ch].push(s);
            }
        }
        hound::SampleFormat::Int => {
            for (idx, s) in reader.samples::<i32>().enumerate() {
                let s = s.map_err(|e| format!("Read error at sample {idx}: {e}"))?;
                ch_data[idx % n_ch].push(int_to_f32(s, spec.bits_per_sample));
            }
        }
    }

    Ok((ch_data, spec.sample_rate))
}

// ─── DSP - one-pole DC blocker (private, not in public lib API) ───────────────

struct DcBlocker {
    r:      f32,
    x_prev: f32,
    y_prev: f32,
}

impl DcBlocker {
    fn new(sample_rate: f32) -> Self {
        let r = (-2.0 * std::f32::consts::PI * 6.0 / sample_rate).exp();
        Self { r, x_prev: 0.0, y_prev: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.r * self.y_prev + x - self.x_prev;
        self.x_prev = x;
        self.y_prev = y;
        y
    }
}

// ─── Core DSP chain ───────────────────────────────────────────────────────────

/// Run the full limiter chain on stereo audio.
///
/// Returns `(out_l, out_r, gr_trace)` where `gr_trace[s]` is the average
/// gain multiplier at sample `s` (1.0 = no reduction, 0.5 = −6 dB).
#[allow(clippy::too_many_arguments)]
fn process_limiter(
    left:         &[f32],
    right:        &[f32],
    sample_rate:  f32,
    threshold:    f32,
    ceiling:      f32,
    style:        GainStyle,
    lookahead_ms: f32,
    release_ms:   f32,
    char_mode:    Option<CharacterMode>,
    char_amount:  f32,
    dc_removal:   bool,
) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let n = left.len().min(right.len());

    // Construct DSP modules
    let mut dc_l = if dc_removal { Some(DcBlocker::new(sample_rate)) } else { None };
    let mut dc_r = if dc_removal { Some(DcBlocker::new(sample_rate)) } else { None };

    let mut character = CharacterStage::new();
    character.routing = CharacterRouting::Serial;
    character.mode    = char_mode.unwrap_or(CharacterMode::Transparent);
    let eff_amount    = if char_mode.is_some() { char_amount } else { 0.0 };

    let mut lookahead = LookaheadBuffer::new();
    let la_samples    = LookaheadBuffer::ms_to_samples(lookahead_ms, sample_rate);
    lookahead.set_lookahead_samples(la_samples);

    let mut detectors = DetectorBank::new(sample_rate);
    detectors.set_mode(ReleaseMode::MultiStage, release_ms);

    let mut pre_l = PreEmphasisFilter::new_standard(sample_rate);
    let mut pre_r = PreEmphasisFilter::new_standard(sample_rate);
    let mut clf_l = EventClassifier::new(sample_rate);
    let mut clf_r = EventClassifier::new(sample_rate);

    let mut gc = GainComputer::new(sample_rate);
    gc.set_style(style);

    let linker = StereoLinker::new();

    let mut out_l = vec![0.0_f32; n];
    let mut out_r = vec![0.0_f32; n];
    let mut gains = vec![1.0_f32; n];

    for s in 0..n {
        // 1. DC removal (opt-in — the 6 Hz HPF introduces measurable phase
        //    smear in the audio band that hurts null-test transparency).
        let (xl, xr) = match (dc_l.as_mut(), dc_r.as_mut()) {
            (Some(l), Some(r)) => (l.process(left[s]), r.process(right[s])),
            _                  => (left[s], right[s]),
        };

        // 2. Character stage (ADAA waveshaping) — only when a mode was requested.
        //    Serial routing ignores `amount`; bypass entirely when disabled.
        let xl = if char_mode.is_some() { character.process_sample(xl, 0, eff_amount) } else { xl };
        let xr = if char_mode.is_some() { character.process_sample(xr, 1, eff_amount) } else { xr };

        // 3. Lookahead: delay audio + get window-peak for detector
        let (del_l, del_r, pk_l, pk_r) = lookahead.process(xl, xr);

        // 4. Pre-emphasis on detector path
        let det_l = pre_l.process(xl);
        let det_r = pre_r.process(xr);

        // 5. Event classification
        let class_l = clf_l.process(det_l.abs());
        let class_r = clf_r.process(det_r.abs());
        let clf = EventClassification {
            transient_prob:  (class_l.transient_prob  + class_r.transient_prob)  * 0.5,
            lf_dominance:    (class_l.lf_dominance    + class_r.lf_dominance)    * 0.5,
            spectral_stress: (class_l.spectral_stress + class_r.spectral_stress) * 0.5,
            sustained_prob:  (class_l.sustained_prob  + class_r.sustained_prob)  * 0.5,
            crest_factor_db: (class_l.crest_factor_db + class_r.crest_factor_db) * 0.5,
        };

        // 6. Detector bank → raw gain multiplier
        let peak     = pk_l.max(pk_r);
        let raw_gain = detectors.process(peak, threshold);

        // 7. Gain computer (style-specific curve)
        let styled = gc.process(raw_gain, &clf, threshold, ceiling);

        // 8. Stereo linker
        let (gain_l, gain_r) = linker.process(styled, styled, &clf);

        // 9. Apply gain + brickwall ceiling clip
        out_l[s] = (del_l * gain_l).clamp(-ceiling, ceiling);
        out_r[s] = (del_r * gain_r).clamp(-ceiling, ceiling);
        gains[s] = (gain_l + gain_r) * 0.5;
    }

    (out_l, out_r, gains)
}

// ─── Main ─────────────────────────────────────────────────────────────────────

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cfg = match parse_args(&args) {
        Ok(c)  => c,
        Err(e) => {
            eprintln!("Error: {e}");
            eprintln!("Run with --help for usage.");
            std::process::exit(1);
        }
    };

    // ── Read input WAV ────────────────────────────────────────────────────────
    eprintln!("Reading '{}'…", cfg.input);
    let (channels, sample_rate) = match read_wav(&cfg.input) {
        Ok(r)  => r,
        Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
    };

    let n_ch     = channels.len();
    let n_frames = channels[0].len();
    let dur_s    = n_frames as f64 / sample_rate as f64;

    eprintln!(
        "  {} ch, {} Hz, {} frames ({:.2} s)",
        n_ch, sample_rate, n_frames, dur_s
    );

    let left  = channels[0].clone();
    let right = if n_ch > 1 { channels[1].clone() } else { channels[0].clone() };

    // ── Process ───────────────────────────────────────────────────────────────
    let threshold = db_to_linear(cfg.threshold_db);
    let ceiling   = db_to_linear(cfg.ceiling_db);

    eprintln!(
        "Processing: threshold={:.1} dBFS  ceiling={:.1} dBTP  \
         style={:?}  lookahead={:.1} ms  release={:.1} ms",
        cfg.threshold_db, cfg.ceiling_db, cfg.style, cfg.lookahead_ms, cfg.release_ms
    );

    let (out_l, out_r, gains) = process_limiter(
        &left, &right,
        sample_rate as f32,
        threshold, ceiling,
        cfg.style,
        cfg.lookahead_ms,
        cfg.release_ms,
        cfg.character_mode,
        cfg.character_amount,
        cfg.dc_removal,
    );

    // ── Stats ─────────────────────────────────────────────────────────────────
    let min_gain  = gains.iter().cloned().fold(1.0_f32, f32::min);
    let max_gr_db = -20.0 * min_gain.max(1e-9_f32).log10();
    let peak_out  = out_l.iter().chain(out_r.iter()).fold(0.0_f32, |a, &s| a.max(s.abs()));
    let peak_db   = 20.0 * peak_out.max(1e-9_f32).log10();

    eprintln!("  Output peak:         {peak_db:.2} dBFS");
    eprintln!("  Max gain reduction:  {max_gr_db:.2} dB");

    // ── GR CSV ────────────────────────────────────────────────────────────────
    if let Some(ref csv_path) = cfg.gr_csv {
        let result = (|| -> Result<(), std::io::Error> {
            let file = File::create(csv_path)?;
            let mut w = BufWriter::new(file);
            writeln!(w, "sample,time_s,gain_linear,gain_db")?;
            for (i, &g) in gains.iter().enumerate().step_by(128) {
                let t    = i as f64 / sample_rate as f64;
                let g_db = 20.0 * g.max(1e-9_f32).log10();
                writeln!(w, "{i},{t:.6},{g:.6},{g_db:.4}")?;
            }
            Ok(())
        })();
        match result {
            Ok(())  => eprintln!("  GR CSV → '{csv_path}'"),
            Err(e)  => eprintln!("  Warning: GR CSV write failed: {e}"),
        }
    }

    // ── Write output WAV ──────────────────────────────────────────────────────
    let out_spec = hound::WavSpec {
        channels:        if n_ch > 1 { 2 } else { 1 },
        sample_rate,
        bits_per_sample: 32,
        sample_format:   hound::SampleFormat::Float,
    };

    let result = (|| -> Result<(), hound::Error> {
        let mut writer = hound::WavWriter::create(&cfg.output, out_spec)?;
        for i in 0..n_frames {
            writer.write_sample(out_l[i])?;
            if n_ch > 1 { writer.write_sample(out_r[i])?; }
        }
        writer.finalize()
    })();

    match result {
        Ok(())  => eprintln!("Output → '{}'.", cfg.output),
        Err(e)  => {
            eprintln!("Error writing '{}': {e}", cfg.output);
            std::process::exit(1);
        }
    }
}
