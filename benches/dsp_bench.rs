//! Criterion benchmarks for the Hybrid Mastering Limiter DSP engine.
//!
//! Run with: `cargo bench`
//! HTML report: `target/criterion/report/index.html`
//!
//! # Phase 0 benchmarks
//! Skeleton only — benchmarks will produce baseline numbers once DSP is
//! implemented in Phase 1.
//!
//! # Target performance
//! - Full chain at 48 kHz, stereo, 512-sample blocks: < 5 % CPU on a
//!   modern single core (i.e., < 5 ms wall time per second of audio).

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use hybrid_limiter::dsp::{
    character::{CharacterMode, CharacterStage},
    classifier::EventClassifier,
    detectors::{DetectorBank, ReleaseMode},
    lookahead::LookaheadBuffer,
    oversampler::{OversampleRatio, Oversampler},
    utils::db_to_linear,
};

// ─── Oversampler ──────────────────────────────────────────────────────────────

fn bench_oversampler_4x(c: &mut Criterion) {
    let block_size = 512_usize;
    let mut osr = Oversampler::new(32, block_size);
    osr.set_ratio(OversampleRatio::X4);

    let input  = vec![0.1_f32; block_size];
    let mut up = vec![0.0_f32; block_size * 4];
    let mut dn = vec![0.0_f32; block_size];

    c.bench_function("oversampler_4x_roundtrip", |b| {
        b.iter(|| {
            osr.upsample(black_box(&input), &mut up);
            osr.downsample(black_box(&up), &mut dn);
        });
    });
}

fn bench_oversampler_8x(c: &mut Criterion) {
    let block_size = 512_usize;
    let mut osr = Oversampler::new(32, block_size);
    osr.set_ratio(OversampleRatio::X8);

    let input  = vec![0.1_f32; block_size];
    let mut up = vec![0.0_f32; block_size * 8];
    let mut dn = vec![0.0_f32; block_size];

    c.bench_function("oversampler_8x_roundtrip", |b| {
        b.iter(|| {
            osr.upsample(black_box(&input), &mut up);
            osr.downsample(black_box(&up), &mut dn);
        });
    });
}

// ─── Lookahead ───────────────────────────────────────────────────────────────

fn bench_lookahead(c: &mut Criterion) {
    let mut buf = LookaheadBuffer::new();
    buf.set_lookahead_samples(256); // ~5.8 ms at 44.1 kHz

    c.bench_function("lookahead_process_block_512", |b| {
        b.iter(|| {
            for i in 0..512_usize {
                let x = (i as f32) * 0.001;
                black_box(buf.process(x, x));
            }
        });
    });
}

// ─── Detector bank ───────────────────────────────────────────────────────────

fn bench_detector_multistage(c: &mut Criterion) {
    let mut bank = DetectorBank::new(44100.0);
    bank.set_mode(ReleaseMode::MultiStage, 100.0);
    let threshold = db_to_linear(-1.0);

    c.bench_function("detector_multistage_512_samples", |b| {
        b.iter(|| {
            for i in 0..512_usize {
                let amp = (i as f32 / 512.0) * 0.9;
                black_box(bank.process(amp, threshold));
            }
        });
    });
}

// ─── Character stage ─────────────────────────────────────────────────────────

fn bench_character_transparent(c: &mut Criterion) {
    let mut cs = CharacterStage::new();
    cs.mode = CharacterMode::Transparent;

    c.bench_function("character_transparent_512_samples", |b| {
        b.iter(|| {
            for i in 0..512_usize {
                let x = (i as f32 / 512.0) * 0.9;
                black_box(cs.process_sample(x, 0, 0.8));
            }
        });
    });
}

fn bench_character_tape(c: &mut Criterion) {
    let mut cs = CharacterStage::new();
    cs.mode = CharacterMode::Tape;

    c.bench_function("character_tape_512_samples", |b| {
        b.iter(|| {
            for i in 0..512_usize {
                let x = (i as f32 / 512.0) * 0.9;
                black_box(cs.process_sample(x, 0, 0.8));
            }
        });
    });
}

// ─── Event classifier ────────────────────────────────────────────────────────

fn bench_classifier(c: &mut Criterion) {
    let mut clf = EventClassifier::new(44100.0);

    c.bench_function("classifier_512_samples", |b| {
        b.iter(|| {
            for i in 0..512_usize {
                let x = (i as f32 / 512.0) * 0.5;
                black_box(clf.process(x));
            }
        });
    });
}

// ─── Registration ────────────────────────────────────────────────────────────

criterion_group!(
    benches,
    bench_oversampler_4x,
    bench_oversampler_8x,
    bench_lookahead,
    bench_detector_multistage,
    bench_character_transparent,
    bench_character_tape,
    bench_classifier,
);
criterion_main!(benches);
