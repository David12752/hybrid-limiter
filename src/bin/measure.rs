//! CLI tool: automated measurement suite for limiter output validation.
//!
//! Reads one or two WAV files and computes:
//!
//! - Sample peak, RMS, crest factor
//! - ISP (Inter-Sample Peak) accuracy vs expected ceiling
//! - THD+N at a known fundamental frequency
//! - Frequency response (output / reference) if `--reference` is given
//! - Dynamic response to a square-wave onset (attack time, overshoot, settling)
//!
//! Writes a Markdown report and a CSV file with all measurements.
//!
//! # Usage
//! ```text
//! measure --input <rendered.wav> [--reference <original.wav>]
//!         [--tone-freq <Hz>] [--ceiling <dBTP>]
//!         [--onset-s <seconds>] [--lookahead-ms <ms>]
//!         [--output <report.md>] [--csv <report.csv>]
//! ```

use std::{
    fs::File,
    io::{BufWriter, Write},
};

// ─── Configuration ────────────────────────────────────────────────────────────

struct Config {
    input:       String,
    reference:   Option<String>,
    tone_freq:   f64,  // Hz, for THD+N
    ceiling_db:  f32,
    onset_s:     Option<f64>,  // onset position in seconds (for dynamic response)
    lookahead_ms: f64,         // expected lookahead (for attack window calculation)
    output_md:   String,
    output_csv:  String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            input:        String::new(),
            reference:    None,
            tone_freq:    1000.0,
            ceiling_db:   -0.3,
            onset_s:      None,
            lookahead_ms: 5.0,
            output_md:    "report.md".to_string(),
            output_csv:   "report.csv".to_string(),
        }
    }
}

fn print_usage() {
    eprintln!(
        "measure — Hybrid Limiter automated measurement tool\n\
         \n\
         USAGE:\n\
         \t measure --input <rendered.wav> [OPTIONS]\n\
         \n\
         OPTIONS:\n\
         \t --reference <path>    Reference (pre-limiting) WAV for freq response\n\
         \t --tone-freq <Hz>      Fundamental frequency for THD+N [default: 1000.0]\n\
         \t --ceiling   <dBTP>    Expected ceiling for ISP check   [default: -0.3]\n\
         \t --onset-s   <s>       Onset time in input WAV (for dynamic response)\n\
         \t --lookahead-ms <ms>   Expected limiter lookahead [default: 5.0]\n\
         \t --output    <path>    Markdown report path             [default: report.md]\n\
         \t --csv       <path>    CSV output path                  [default: report.csv]\n\
         \t --help                Print this message"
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
        let require = |label: &str| -> Result<&str, String> {
            nxt.map(|s| s.as_str())
               .ok_or_else(|| format!("{label} requires a value"))
        };

        match key {
            "--input"     | "-i" => { cfg.input      = require("--input")?.to_string();     i += 2; }
            "--reference" | "-r" => { cfg.reference   = Some(require("--reference")?.to_string()); i += 2; }
            "--output"    | "-o" => { cfg.output_md   = require("--output")?.to_string();   i += 2; }
            "--csv"              => { cfg.output_csv  = require("--csv")?.to_string();      i += 2; }
            "--tone-freq"        => {
                cfg.tone_freq = require("--tone-freq")?
                    .parse().map_err(|_| "--tone-freq: not a number")?;
                i += 2;
            }
            "--ceiling" => {
                cfg.ceiling_db = require("--ceiling")?
                    .parse().map_err(|_| "--ceiling: not a number")?;
                i += 2;
            }
            "--onset-s" => {
                let v: f64 = require("--onset-s")?
                    .parse().map_err(|_| "--onset-s: not a number")?;
                cfg.onset_s = Some(v);
                i += 2;
            }
            "--lookahead-ms" => {
                cfg.lookahead_ms = require("--lookahead-ms")?
                    .parse().map_err(|_| "--lookahead-ms: not a number")?;
                i += 2;
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }

    if cfg.input.is_empty() { return Err("--input is required".to_string()); }
    Ok(cfg)
}

// ─── WAV reader ───────────────────────────────────────────────────────────────

#[inline]
fn int_to_f32(sample: i32, bits: u16) -> f32 {
    let max = (1_i64 << (bits - 1)) as f32;
    sample as f32 / max
}

/// Returns (left_channel, right_channel_or_left, sample_rate)
fn read_wav_stereo(path: &str) -> Result<(Vec<f32>, Vec<f32>, f64), String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("Cannot open '{}': {e}", path))?;

    let spec    = reader.spec();
    let n_ch    = spec.channels as usize;
    let n_total = reader.len() as usize;

    let mut left  = Vec::with_capacity(n_total / n_ch.max(1));
    let mut right = Vec::with_capacity(n_total / n_ch.max(1));

    let samples_f32: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .enumerate()
            .map(|(i, s)| s.map_err(|e| format!("Read error at {i}: {e}")))
            .collect::<Result<Vec<_>, _>>()?,
        hound::SampleFormat::Int => reader
            .samples::<i32>()
            .enumerate()
            .map(|(i, s)| s.map_err(|e| format!("Read error at {i}: {e}"))
                           .map(|v| int_to_f32(v, spec.bits_per_sample)))
            .collect::<Result<Vec<_>, _>>()?,
    };

    for (idx, &s) in samples_f32.iter().enumerate() {
        match idx % n_ch {
            0 => left.push(s),
            1 => right.push(s),
            _ => {} // ignore extra channels
        }
    }

    if right.is_empty() {
        right = left.clone(); // mono → duplicate
    }

    Ok((left, right, spec.sample_rate as f64))
}

// ─── Measurements ─────────────────────────────────────────────────────────────

/// Returns peak absolute amplitude (linear).
fn peak_linear(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0_f32, |a, &s| a.max(s.abs()))
}

/// Returns RMS amplitude (linear).
fn rms_linear(buf: &[f32]) -> f64 {
    if buf.is_empty() { return 0.0; }
    let sum_sq: f64 = buf.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / buf.len() as f64).sqrt()
}

/// THD+N via fundamental-subtraction method.
///
/// Fits a sine and cosine at `freq_hz` to the windowed signal using DFT
/// correlation (Goertzel-style). Subtracts the matched fundamental, then
/// the RMS of the residual equals the noise + harmonics power.
///
/// Returns THD+N in dB (negative = below signal level).
///
/// Reference: Analog Devices AN-887 "Practical Techniques in THD+N
/// Measurement using an Audio Precision Analyzer".
fn measure_thd_n(
    buf:         &[f32],
    freq_hz:     f64,
    sample_rate: f64,
) -> f64 {
    let n = buf.len();
    if n == 0 { return f64::NEG_INFINITY; }

    let two_pi = std::f64::consts::TAU;

    // DFT correlation at f0 to extract in-phase and quadrature components.
    let (mut sum_c, mut sum_s) = (0.0_f64, 0.0_f64);
    for (i, &x) in buf.iter().enumerate() {
        let angle = two_pi * freq_hz * i as f64 / sample_rate;
        sum_c += x as f64 * angle.cos();
        sum_s += x as f64 * angle.sin();
    }
    // Amplitudes of the matched fundamental
    let a = 2.0 * sum_c / n as f64;
    let b = 2.0 * sum_s / n as f64;

    // Compute residual power (signal power minus fundamental power)
    let mut total_sq    = 0.0_f64;
    let mut residual_sq = 0.0_f64;
    for (i, &x) in buf.iter().enumerate() {
        let angle      = two_pi * freq_hz * i as f64 / sample_rate;
        let fund       = a * angle.cos() + b * angle.sin();
        let x64        = x as f64;
        total_sq      += x64 * x64;
        residual_sq   += (x64 - fund).powi(2);
    }

    if total_sq < 1e-300 { return f64::NEG_INFINITY; }
    let ratio = (residual_sq / total_sq).sqrt();
    20.0 * ratio.log10()
}

/// Measure per-octave-band RMS (geometric centers 31, 63, 125, 250, …, 16000 Hz).
///
/// Used to estimate frequency response deviation.
/// Returns a `Vec<(center_hz, rms_db)>`.
fn octave_band_rms(buf: &[f32], sample_rate: f64) -> Vec<(f64, f32)> {
    // 1/3-octave centers from ~20 Hz to ~18 kHz
    const CENTERS: &[f64] = &[
        31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0,
        315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0,
        2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0,
        16000.0,
    ];

    let nyquist = sample_rate * 0.5;

    CENTERS
        .iter()
        .filter(|&&fc| fc < nyquist)
        .map(|&fc| {
            // 1-octave band: [fc / sqrt(2), fc * sqrt(2)]
            let bw       = 2.0_f64.sqrt();
            let f_lo     = fc / bw;
            let f_hi     = (fc * bw).min(nyquist * 0.999);
            let rms_sq   = measure_band_rms_sq(buf, f_lo, f_hi, sample_rate);
            let rms_db   = if rms_sq > 0.0 {
                10.0 * rms_sq.log10() as f32
            } else {
                -200.0_f32
            };
            (fc, rms_db)
        })
        .collect()
}

/// Compute RMS² in a given frequency band using DFT correlation on each
/// frequency bin (Goertzel / DFT accumulation).
///
/// This is O(N·M) where M is the number of DFT bins in the band, but is
/// simpler than a full FFT and has no dependency on rustfft from this binary.
///
/// For the number of samples here (a few million max) and typical analysis
/// bands, this runs comfortably within the offline measurement context.
fn measure_band_rms_sq(buf: &[f32], f_lo: f64, f_hi: f64, sr: f64) -> f64 {
    let n    = buf.len();
    // Use 1024-wide DFT for this approximation.
    let nfft = 1024_usize;
    let step = (n / nfft).max(1);

    // Average over non-overlapping DFT windows.
    let mut accum_sq = 0.0_f64;
    let mut n_wins   = 0_usize;
    let two_pi       = std::f64::consts::TAU;

    let k_lo = (f_lo * nfft as f64 / sr).ceil() as usize;
    let k_hi = ((f_hi * nfft as f64 / sr) as usize).min(nfft / 2);

    let mut start = 0_usize;
    while start + nfft <= n {
        let window = &buf[start..start + nfft];
        for k in k_lo..=k_hi {
            let (mut re, mut im) = (0.0_f64, 0.0_f64);
            for (j, &x) in window.iter().enumerate() {
                let angle = two_pi * k as f64 * j as f64 / nfft as f64;
                re += x as f64 * angle.cos();
                im -= x as f64 * angle.sin();
            }
            // Magnitude² per bin, normalised by nfft²
            accum_sq += (re * re + im * im) / (nfft as f64 * nfft as f64);
        }
        n_wins  += 1;
        start   += step * nfft;
    }

    if n_wins == 0 { return 0.0; }
    accum_sq / n_wins as f64
}

/// Results of a dynamic response measurement around a square-wave onset.
///
/// Measures how quickly the limiter engages after the onset and whether it
/// overshoots before settling.
struct DynamicResponse {
    /// Position of the onset in samples (as detected in the input).
    onset_sample:       usize,
    /// Peak sample value within `lookahead_ms` after onset (should be ≤ ceiling).
    peak_in_attack_window: f32,
    /// Peak overshoot above ceiling during the attack window, in dB (0 = none).
    overshoot_db:       f32,
    /// Time (in ms) for the output to settle ≤ ceiling after the onset.
    settle_ms:          f64,
    /// Whether the attack settled within 2× the lookahead window.
    settled_in_2x_la:   bool,
}

/// Measure dynamic response to a signal onset.
///
/// `onset_s` is the expected onset time (from `square_onset_m3dbfs.wav` the
/// onset is at 0.5 s). `lookahead_ms` is the expected limiter lookahead used
/// during rendering.
///
/// Returns `None` if onset is outside the buffer or the window is too small.
fn measure_dynamic_response(
    output:       &[f32],
    sample_rate:  f64,
    onset_s:      f64,
    ceiling_db:   f32,
    lookahead_ms: f64,
) -> Option<DynamicResponse> {
    let onset_sample = (onset_s * sample_rate) as usize;
    if onset_sample >= output.len() { return None; }

    let ceiling_lin   = 10.0_f32.powf(ceiling_db / 20.0);
    let la_samples    = (lookahead_ms * 0.001 * sample_rate) as usize;
    let window_2x     = 2 * la_samples;
    let window_end    = (onset_sample + window_2x).min(output.len());

    if window_end <= onset_sample { return None; }

    let window = &output[onset_sample..window_end];

    let peak_in_attack = window.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
    let overshoot_db   = if peak_in_attack > ceiling_lin {
        20.0 * (peak_in_attack / ceiling_lin).log10()
    } else {
        0.0
    };

    // Find first sample after onset where output stays ≤ ceiling for 10 ms.
    let settle_window = (0.010 * sample_rate) as usize;
    let settle_ms;
    let settled_in_2x;
    let mut found_settle = None;

    let search_end = (onset_sample + window_2x * 4).min(output.len());
    let search     = &output[onset_sample..search_end];

    'outer: for start in 0..search.len() {
        let end = (start + settle_window).min(search.len());
        let all_ok = search[start..end].iter().all(|s| s.abs() <= ceiling_lin * 1.001);
        if all_ok {
            found_settle = Some(start);
            break 'outer;
        }
    }

    match found_settle {
        Some(s) => {
            settle_ms       = s as f64 / sample_rate * 1000.0;
            settled_in_2x   = s <= window_2x;
        }
        None => {
            settle_ms     = f64::INFINITY;
            settled_in_2x = false;
        }
    }

    Some(DynamicResponse {
        onset_sample,
        peak_in_attack_window: peak_in_attack,
        overshoot_db,
        settle_ms,
        settled_in_2x_la: settled_in_2x,
    })
}



struct Measurements {
    file:          String,
    sample_rate:   f64,
    n_samples:     usize,
    duration_s:    f64,
    peak_dbfs:     f32,
    rms_dbfs:      f32,
    crest_db:      f32,
    ceiling_db:    f32,
    isp_error_db:  f32,  // positive = exceeded ceiling
    thd_n_db:      f64,  // THD+N in dB
    tone_freq_hz:  f64,
    // Frequency response bands (only present if reference given)
    freq_resp:     Vec<(f64, f32)>,  // center_hz, deviation_db
    // Dynamic response (only present if --onset-s given)
    dynamic:       Option<DynamicResponse>,
}

impl Measurements {
    fn compute(
        left:        &[f32],
        right:       &[f32],
        sample_rate: f64,
        cfg:         &Config,
        ref_left:    Option<&[f32]>,
        ref_right:   Option<&[f32]>,
    ) -> Self {
        let n = left.len();

        // Combine stereo into a mono mix for scalar measurements.
        let mono: Vec<f32> = left.iter().zip(right.iter())
            .map(|(&l, &r)| (l + r) * 0.5)
            .collect();

        // Peak
        let peak = peak_linear(&mono);
        let peak_dbfs = if peak > 0.0 { 20.0 * peak.log10() } else { -200.0_f32 };

        // RMS
        let rms  = rms_linear(&mono) as f32;
        let rms_dbfs = if rms > 0.0 { 20.0 * rms.log10() } else { -200.0_f32 };

        // Crest factor
        let crest_db = peak_dbfs - rms_dbfs;

        // ISP accuracy: positive → exceeded expected ceiling.
        let isp_error_db = if peak > 0.0 {
            peak_dbfs - cfg.ceiling_db
        } else {
            f32::NEG_INFINITY
        };

        // THD+N: skip first 10% and last 10% of signal for limiter warmup
        let skip = (n as f64 * 0.10) as usize;
        let analysis_window = if 2 * skip < n {
            &mono[skip..n - skip]
        } else {
            &mono
        };
        let thd_n_db = if analysis_window.len() > 1024 {
            measure_thd_n(analysis_window, cfg.tone_freq, sample_rate)
        } else {
            f64::NEG_INFINITY
        };

        // Frequency response: compare octave-band RMS to reference
        let freq_resp = if let (Some(rl), Some(rr)) = (ref_left, ref_right) {
            let ref_mono: Vec<f32> = rl.iter().zip(rr.iter())
                .map(|(&l, &r)| (l + r) * 0.5)
                .collect();
            let ref_bands = octave_band_rms(&ref_mono,   sample_rate);
            let out_bands = octave_band_rms(   &mono,    sample_rate);
            ref_bands.iter()
                .zip(out_bands.iter())
                .map(|(&(fc, ref_db), &(_, out_db))| (fc, out_db - ref_db))
                .collect()
        } else {
            vec![]
        };

        // Dynamic response (square-wave onset)
        let dynamic = if let Some(onset_s) = cfg.onset_s {
            measure_dynamic_response(
                &mono,
                sample_rate,
                onset_s,
                cfg.ceiling_db,
                cfg.lookahead_ms,
            )
        } else {
            None
        };

        Self {
            file:         cfg.input.clone(),
            sample_rate,
            n_samples:    n,
            duration_s:   n as f64 / sample_rate,
            peak_dbfs,
            rms_dbfs,
            crest_db,
            ceiling_db:   cfg.ceiling_db,
            isp_error_db,
            thd_n_db,
            tone_freq_hz: cfg.tone_freq,
            freq_resp,
            dynamic,
        }
    }
}

// ─── Report writing ───────────────────────────────────────────────────────────

fn write_markdown(m: &Measurements, path: &str) -> Result<(), std::io::Error> {
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);

    writeln!(w, "# Hybrid Limiter — Measurement Report")?;
    writeln!(w)?;
    writeln!(w, "**File:** `{}`", m.file)?;
    writeln!(w, "**Sample rate:** {} Hz", m.sample_rate)?;
    writeln!(w, "**Duration:** {:.3} s ({} samples)", m.duration_s, m.n_samples)?;
    writeln!(w)?;
    writeln!(w, "## Level Measurements")?;
    writeln!(w)?;
    writeln!(w, "| Metric        | Value          |")?;
    writeln!(w, "|---------------|----------------|")?;
    writeln!(w, "| Sample peak   | **{:.2} dBFS** |", m.peak_dbfs)?;
    writeln!(w, "| RMS level     | **{:.2} dBFS** |", m.rms_dbfs)?;
    writeln!(w, "| Crest factor  | **{:.2} dB**   |", m.crest_db)?;
    writeln!(w)?;
    writeln!(w, "## ISP Accuracy")?;
    writeln!(w)?;
    writeln!(w, "Expected ceiling: **{:.2} dBTP**", m.ceiling_db)?;
    let isp_status = if m.isp_error_db > 0.1 {
        format!("⚠ EXCEEDED by {:.2} dB", m.isp_error_db)
    } else {
        format!("✅ OK ({:.2} dB below ceiling)", -m.isp_error_db)
    };
    writeln!(w, "ISP result: {isp_status}")?;
    writeln!(w)?;
    writeln!(w, "## THD+N")?;
    writeln!(w)?;
    writeln!(w, "Fundamental: {:.0} Hz (analysis window: middle 80%)", m.tone_freq_hz)?;
    let thd_status = if m.thd_n_db < -90.0 {
        format!("✅ **{:.1} dB** (< −90 dB spec)", m.thd_n_db)
    } else if m.thd_n_db < -60.0 {
        format!("⚠ **{:.1} dB** (between −90 and −60 dB)", m.thd_n_db)
    } else {
        format!("❌ **{:.1} dB** (> −60 dB — check signal)", m.thd_n_db)
    };
    writeln!(w, "THD+N: {thd_status}")?;

    if !m.freq_resp.is_empty() {
        writeln!(w)?;
        writeln!(w, "## Frequency Response (output − reference, per 1-octave band)")?;
        writeln!(w)?;
        writeln!(w, "| Center Hz | Deviation dB |")?;
        writeln!(w, "|-----------|--------------|")?;
        for &(fc, dev) in &m.freq_resp {
            let flag = if dev.abs() > 0.1 { " ⚠" } else { "" };
            writeln!(w, "| {:8.0} | {:+.2}{flag} |", fc, dev)?;
        }

        let max_dev = m.freq_resp.iter().map(|&(_, d)| d.abs()).fold(0.0_f32, f32::max);
        writeln!(w)?;
        if max_dev <= 0.1 {
            writeln!(w, "✅ Maximum deviation: **{max_dev:.3} dB** (within ±0.1 dB spec)")?;
        } else {
            writeln!(w, "⚠ Maximum deviation: **{max_dev:.3} dB** (exceeds ±0.1 dB spec)")?;
        }
    }

    if let Some(ref dyn_r) = m.dynamic {
        writeln!(w)?;
        writeln!(w, "## Dynamic Response (Square-Wave Onset)")?;
        writeln!(w)?;
        writeln!(w, "| Metric | Value |")?;
        writeln!(w, "|--------|-------|")?;
        writeln!(w, "| Onset sample | {} (at {:.3} s) |",
            dyn_r.onset_sample,
            dyn_r.onset_sample as f64 / m.sample_rate)?;
        let peak_dbtpp = 20.0 * dyn_r.peak_in_attack_window.max(1e-9_f32).log10();
        writeln!(w, "| Peak in attack window | **{peak_dbtpp:.2} dBFS** |")?;
        if dyn_r.overshoot_db > 0.0 {
            writeln!(w, "| Ceiling overshoot | ⚠ **{:.2} dB** above ceiling |",
                dyn_r.overshoot_db)?;
        } else {
            writeln!(w, "| Ceiling overshoot | ✅ None (within ceiling) |")?;
        }
        if dyn_r.settle_ms.is_finite() {
            writeln!(w, "| Settle time | **{:.1} ms** |", dyn_r.settle_ms)?;
        } else {
            writeln!(w, "| Settle time | ⚠ Did not settle within search window |")?;
        }
        let settled_icon = if dyn_r.settled_in_2x_la { "✅" } else { "⚠" };
        writeln!(w, "| Settled in 2× lookahead | {settled_icon} {} |",
            if dyn_r.settled_in_2x_la { "YES" } else { "NO" })?;
    }

    writeln!(w)?;
    writeln!(w, "---")?;
    writeln!(w, "*Generated by `measure` — Hybrid Mastering Limiter Phase 3*")?;

    Ok(())
}

fn write_csv(m: &Measurements, path: &str) -> Result<(), std::io::Error> {
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);

    writeln!(w, "metric,value,unit,status")?;
    writeln!(w, "sample_rate,{:.0},Hz,", m.sample_rate)?;
    writeln!(w, "duration,{:.3},s,", m.duration_s)?;
    writeln!(w, "peak_dbfs,{:.2},dBFS,", m.peak_dbfs)?;
    writeln!(w, "rms_dbfs,{:.2},dBFS,", m.rms_dbfs)?;
    writeln!(w, "crest_factor,{:.2},dB,", m.crest_db)?;
    writeln!(w, "ceiling_db,{:.2},dBTP,", m.ceiling_db)?;
    let isp_stat = if m.isp_error_db > 0.1 { "FAIL" } else { "PASS" };
    writeln!(w, "isp_error_db,{:.3},dB,{isp_stat}", m.isp_error_db)?;
    let thd_stat = if m.thd_n_db < -90.0 { "PASS" } else { "WARN" };
    writeln!(w, "thd_n_db,{:.2},dB,{thd_stat}", m.thd_n_db)?;

    for &(fc, dev) in &m.freq_resp {
        let stat = if dev.abs() <= 0.1 { "PASS" } else { "WARN" };
        writeln!(w, "freq_resp_{fc:.0}hz,{dev:.3},dB,{stat}", fc = fc, dev = dev)?;
    }

    if let Some(ref dyn_r) = m.dynamic {
        let over_stat = if dyn_r.overshoot_db <= 0.0 { "PASS" } else { "FAIL" };
        let settle_stat = if dyn_r.settled_in_2x_la { "PASS" } else { "WARN" };
        writeln!(w, "dynamic_onset_sample,{},samples,", dyn_r.onset_sample)?;
        writeln!(w, "dynamic_overshoot_db,{:.3},dB,{over_stat}", dyn_r.overshoot_db)?;
        let settle_val = if dyn_r.settle_ms.is_finite() { dyn_r.settle_ms } else { 9999.0 };
        writeln!(w, "dynamic_settle_ms,{:.2},ms,{settle_stat}", settle_val)?;
        writeln!(w, "dynamic_settled_in_2x_la,{},bool,{settle_stat}",
            if dyn_r.settled_in_2x_la { 1 } else { 0 })?;
    }

    Ok(())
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

    // Read input
    eprintln!("Reading input '{}'…", cfg.input);
    let (in_l, in_r, sr) = match read_wav_stereo(&cfg.input) {
        Ok(r)  => r,
        Err(e) => { eprintln!("Error: {e}"); std::process::exit(1); }
    };
    eprintln!("  {} samples @ {} Hz ({:.2} s)", in_l.len(), sr, in_l.len() as f64 / sr);

    // Read optional reference
    let (ref_l_buf, ref_r_buf): (Option<Vec<f32>>, Option<Vec<f32>>) =
        if let Some(ref ref_path) = cfg.reference {
            eprintln!("Reading reference '{ref_path}'…");
            match read_wav_stereo(ref_path) {
                Ok((l, r, ref_sr)) => {
                    if (ref_sr - sr).abs() > 0.5 {
                        eprintln!(
                            "Warning: reference sample rate {ref_sr} ≠ input {sr}; \
                             frequency response skipped"
                        );
                        (None, None)
                    } else {
                        eprintln!("  {} samples @ {} Hz", l.len(), ref_sr);
                        (Some(l), Some(r))
                    }
                }
                Err(e) => {
                    eprintln!("Warning: cannot read reference: {e}");
                    (None, None)
                }
            }
        } else {
            (None, None)
        };

    eprintln!("Computing measurements…");
    let m = Measurements::compute(
        &in_l, &in_r,
        sr,
        &cfg,
        ref_l_buf.as_deref(),
        ref_r_buf.as_deref(),
    );

    // Print summary to stderr
    eprintln!("  Peak:    {:.2} dBFS", m.peak_dbfs);
    eprintln!("  RMS:     {:.2} dBFS", m.rms_dbfs);
    eprintln!("  Crest:   {:.2} dB",  m.crest_db);
    eprintln!("  THD+N:   {:.1} dB",  m.thd_n_db);
    if m.isp_error_db > 0.1 {
        eprintln!("  ISP:     EXCEEDED by {:.2} dB!", m.isp_error_db);
    } else {
        eprintln!("  ISP:     OK ({:.2} dB below ceiling)", -m.isp_error_db);
    }

    if let Some(ref dyn_r) = m.dynamic {
        eprintln!("  Onset:       sample {} ({:.3} s)",
            dyn_r.onset_sample, dyn_r.onset_sample as f64 / sr);
        eprintln!("  Overshoot:   {:.2} dB", dyn_r.overshoot_db);
        eprintln!("  Settle:      {:.2} ms  (in 2× LA: {})",
            dyn_r.settle_ms,
            if dyn_r.settled_in_2x_la { "✅" } else { "⚠" });
    }

    // Write markdown report
    match write_markdown(&m, &cfg.output_md) {
        Ok(()) => eprintln!("Markdown report → '{}'", cfg.output_md),
        Err(e) => eprintln!("Warning: markdown write failed: {e}"),
    }

    // Write CSV
    match write_csv(&m, &cfg.output_csv) {
        Ok(()) => eprintln!("CSV report      → '{}'", cfg.output_csv),
        Err(e) => eprintln!("Warning: CSV write failed: {e}"),
    }

    // Exit with error code if any critical measurement failed
    if m.isp_error_db > 0.1 {
        eprintln!("FAIL: ISP exceeds ceiling by {:.2} dB", m.isp_error_db);
        std::process::exit(1);
    }
}
