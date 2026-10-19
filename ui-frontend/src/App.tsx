import React, { useState, useEffect, useCallback } from 'react';
import { bridge } from './bridge';
import type { MeterData, ParamState } from './types';
import { Knob } from './components/Knob';
import { SegmentedControl } from './components/SegmentedControl';
import { VBarMeter } from './components/VBarMeter';
import { LufsDisplay } from './components/LufsDisplay';
import { CorrelationMeter } from './components/CorrelationMeter';
import { SpectrumDisplay } from './components/SpectrumDisplay';

// ─── Param helpers ────────────────────────────────────────────────────────────

/** Map a normalized [0,1] to a float range and format for display. */
function normToLinear(n: number, min: number, max: number, decimals = 1): string {
  return (min + n * (max - min)).toFixed(decimals);
}
function normToLog(n: number, min: number, max: number, decimals = 0): string {
  const log = Math.log(max / min);
  return (min * Math.exp(n * log)).toFixed(decimals);
}

const STYLE_OPTIONS      = ['Transp.', 'Punchy', 'Aggressv', 'Safe'];
const CHAR_MODE_OPTIONS  = ['Transp.', 'Analog', 'Tape'];
const CHAR_ROUTE_OPTIONS = ['Serial', 'Parallel'];
const REL_MODE_OPTIONS   = ['Manual', 'Adaptive', 'Multi'];
const ROUTING_OPTIONS    = ['Normal', 'Delta', 'Unity', 'Bypass'];
const DITHER_OPTIONS     = ['Off', 'TPDF', 'NS9', 'Auto'];
const OVERSAMPLE_OPTIONS = ['Auto', '1×', '2×', '4×', '8×', '16×', '32×'];
const STEREO_OPTIONS     = ['L/R', 'M/S'];

function enumIndex(norm: number, count: number): number {
  return Math.round(norm * (count - 1));
}
function enumNorm(idx: number, count: number): number {
  return count > 1 ? idx / (count - 1) : 0;
}

// ─── Default state ────────────────────────────────────────────────────────────

const DEFAULT_PARAMS: ParamState = {
  input_gain: 0.333,       // 0 dB (range -12..24, 0 = 0.333)
  threshold: 0.983,        // -1 dBFS (range -60..0)
  ceiling: 0.975,          // -0.3 dBTP (range -12..0)
  lookahead_ms: 0.5,       // ~3 ms (skewed)
  release_ms: 0.5,         // ~100 ms (skewed)
  character_amount: 0.0,
  transient_link: 1.0,
  release_link: 0.5,
  dc_removal: 1.0,
  release_mode: enumNorm(2, 3),   // MultiStage
  character_mode: enumNorm(0, 3),
  character_routing: enumNorm(0, 2),
  style: enumNorm(0, 4),          // Transparent
  oversampling: enumNorm(0, 7),   // Auto
  stereo_mode: enumNorm(0, 2),    // L/R
  dither_mode: enumNorm(3, 4),    // Auto
  routing_mode: enumNorm(0, 4),   // Normal
};

const DEFAULT_METER: MeterData = {
  gr_l: 0, gr_r: 0,
  lufs_m: -70, lufs_s: -70, lufs_i: -70, lra: 0,
  true_peak_dbtp: -70, correlation: 1, crest_db: 0,
  spectrum_pre: [], spectrum_post: [],
  sample_rate: 44100,
};

// ─── App ─────────────────────────────────────────────────────────────────────

export default function App() {
  const [params, setParams] = useState<ParamState>(DEFAULT_PARAMS);
  const [meter,  setMeter]  = useState<MeterData>(DEFAULT_METER);
  const [size, setSize]     = useState<'S' | 'M' | 'L'>('M');

  // Subscribe to Rust → JS callbacks.
  useEffect(() => {
    const unMeter  = bridge.onMeter(setMeter);
    const unParams = bridge.onParams(setParams);
    bridge.requestInit();

    // Poll Rust for meter data every 16 ms (~60 fps).
    const timerId = setInterval(() => bridge.requestMeters(), 16);

    return () => {
      unMeter();
      unParams();
      clearInterval(timerId);
    };
  }, []);

  // Update a single param on local state (optimistic).
  const setNorm = useCallback((id: keyof ParamState, v: number) => {
    setParams(p => ({ ...p, [id]: v }));
  }, []);

  function handleResize(s: 'S' | 'M' | 'L') {
    setSize(s);
    const scale = s === 'S' ? 2 / 3 : s === 'M' ? 1.0 : 4 / 3;
    bridge.resize(scale);
  }

  // ── Derived display values ──────────────────────────────────────────────────
  const inputGainDb   = normToLinear(params.input_gain, -12, 24, 1);
  const thresholdDb   = normToLinear(params.threshold, -60, 0, 1);
  const ceilingDb     = normToLinear(params.ceiling, -12, 0, 1);
  const lookaheadMs   = normToLog(params.lookahead_ms, 0.5, 10, 2);
  const releaseMs     = normToLog(params.release_ms, 1, 2000, 0);
  const charAmount    = (params.character_amount * 100).toFixed(0);
  const tranLink      = (params.transient_link * 100).toFixed(0);
  const relLink       = (params.release_link * 100).toFixed(0);

  const styleIdx      = enumIndex(params.style, STYLE_OPTIONS.length);
  const charModeIdx   = enumIndex(params.character_mode, CHAR_MODE_OPTIONS.length);
  const charRouteIdx  = enumIndex(params.character_routing, CHAR_ROUTE_OPTIONS.length);
  const relModeIdx    = enumIndex(params.release_mode, REL_MODE_OPTIONS.length);
  const routingIdx    = enumIndex(params.routing_mode, ROUTING_OPTIONS.length);
  const stereoIdx     = enumIndex(params.stereo_mode, STEREO_OPTIONS.length);
  const osIdx         = enumIndex(params.oversampling, OVERSAMPLE_OPTIONS.length);
  const ditherIdx     = enumIndex(params.dither_mode, DITHER_OPTIONS.length);

  return (
    <div className="plugin-root">
      {/* ── Header ────────────────────────────────────────────────────────── */}
      <header className="header">
        <span className="header-name">HYBRID LIMITER</span>
        <div className="header-spacer" />
        <div className="header-modes">
          <SegmentedControl
            id="style"
            label=""
            options={STYLE_OPTIONS}
            activeIndex={styleIdx}
            onIndex={i => setNorm('style', enumNorm(i, STYLE_OPTIONS.length))}
          />
          <SegmentedControl
            id="character_mode"
            label=""
            options={CHAR_MODE_OPTIONS}
            activeIndex={charModeIdx}
            onIndex={i => setNorm('character_mode', enumNorm(i, CHAR_MODE_OPTIONS.length))}
          />
          <SegmentedControl
            id="routing_mode"
            label=""
            options={ROUTING_OPTIONS}
            activeIndex={routingIdx}
            onIndex={i => setNorm('routing_mode', enumNorm(i, ROUTING_OPTIONS.length))}
          />
        </div>
        <div className="size-buttons">
          {(['S', 'M', 'L'] as const).map(s => (
            <button
              key={s}
              className={`size-btn${size === s ? ' active' : ''}`}
              onClick={() => handleResize(s)}
            >
              {s}
            </button>
          ))}
        </div>
      </header>

      {/* ── Middle row: Spectrum + Controls ───────────────────────────────── */}
      <div className="main-row">
        {/* Spectrum */}
        <div className="spectrum-panel">
          <SpectrumDisplay width={560} height={244} lastMeter={meter} />
        </div>

        {/* Controls */}
        <div className="controls-panel">
          {/* Row 1: Threshold | Ceiling */}
          <div className="knob-row">
            <Knob id="threshold" label="THRESHOLD" unit="dBFS"
              normalized={params.threshold} displayValue={thresholdDb}
              onNorm={v => setNorm('threshold', v)} />
            <Knob id="ceiling" label="CEILING" unit="dBTP"
              normalized={params.ceiling} displayValue={ceilingDb}
              onNorm={v => setNorm('ceiling', v)}
              accentColor="var(--gr-low)" />
          </div>

          {/* Row 2: Input Gain | Release */}
          <div className="knob-row">
            <Knob id="input_gain" label="IN GAIN" unit="dB"
              normalized={params.input_gain} displayValue={inputGainDb}
              onNorm={v => setNorm('input_gain', v)} />
            <Knob id="release_ms" label="RELEASE" unit="ms"
              normalized={params.release_ms} displayValue={releaseMs}
              onNorm={v => setNorm('release_ms', v)} />
          </div>

          {/* Row 3: Lookahead | Character */}
          <div className="knob-row">
            <Knob id="lookahead_ms" label="LOOKAHEAD" unit="ms"
              normalized={params.lookahead_ms} displayValue={lookaheadMs}
              onNorm={v => setNorm('lookahead_ms', v)} />
            <Knob id="character_amount" label="CHARACTER" unit="%"
              normalized={params.character_amount} displayValue={charAmount}
              onNorm={v => setNorm('character_amount', v)}
              accentColor="var(--gr-mid)" />
          </div>

          {/* Row 4: Transient Link | Release Link */}
          <div className="knob-row">
            <Knob id="transient_link" label="T-LINK" unit="%"
              normalized={params.transient_link} displayValue={tranLink}
              onNorm={v => setNorm('transient_link', v)} />
            <Knob id="release_link" label="R-LINK" unit="%"
              normalized={params.release_link} displayValue={relLink}
              onNorm={v => setNorm('release_link', v)} />
          </div>

          {/* Row 5: Release Mode selector */}
          <div className="knob-row" style={{ marginTop: 2 }}>
            <SegmentedControl
              id="release_mode" label="RELEASE"
              options={REL_MODE_OPTIONS}
              activeIndex={relModeIdx}
              onIndex={i => setNorm('release_mode', enumNorm(i, REL_MODE_OPTIONS.length))}
            />
            <SegmentedControl
              id="stereo_mode" label="STEREO"
              options={STEREO_OPTIONS}
              activeIndex={stereoIdx}
              onIndex={i => setNorm('stereo_mode', enumNorm(i, STEREO_OPTIONS.length))}
            />
          </div>

          {/* Row 6: Oversampling + Character routing */}
          <div className="knob-row">
            <SegmentedControl
              id="oversampling" label="OVERSAMPLE"
              options={OVERSAMPLE_OPTIONS}
              activeIndex={osIdx}
              onIndex={i => setNorm('oversampling', enumNorm(i, OVERSAMPLE_OPTIONS.length))}
            />
          </div>

          {/* Row 7: Character routing + Dither mode */}
          <div className="knob-row">
            <SegmentedControl
              id="character_routing" label="CHAR ROUTE"
              options={CHAR_ROUTE_OPTIONS}
              activeIndex={charRouteIdx}
              onIndex={i => setNorm('character_routing', enumNorm(i, CHAR_ROUTE_OPTIONS.length))}
            />
            <SegmentedControl
              id="dither_mode" label="DITHER"
              options={DITHER_OPTIONS}
              activeIndex={ditherIdx}
              onIndex={i => setNorm('dither_mode', enumNorm(i, DITHER_OPTIONS.length))}
            />
          </div>
        </div>
      </div>

      {/* ── Meter bar ─────────────────────────────────────────────────────── */}
      <div className="meter-bar">
        {/* GR meters */}
        <VBarMeter mode="gr" labelL="GR L" labelR="GR R" valL={meter.gr_l} valR={meter.gr_r} />
        <div className="divider-v" />

        {/* LUFS */}
        <LufsDisplay
          lufsM={meter.lufs_m}
          lufsS={meter.lufs_s}
          lufsI={meter.lufs_i}
          lra={meter.lra}
        />
        <div className="divider-v" />

        {/* True peak */}
        <VBarMeter mode="tp" labelL="TP L" labelR="TP R" valL={meter.true_peak_dbtp} valR={meter.true_peak_dbtp} />
        <div className="divider-v" />

        {/* Correlation + crest factor */}
        <CorrelationMeter correlation={meter.correlation} crestDb={meter.crest_db} />
      </div>
    </div>
  );
}
