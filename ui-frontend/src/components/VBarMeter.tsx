import React, { useEffect, useRef, useCallback } from 'react';
import { bridge } from '../bridge';
import type { MeterData } from '../types';

/** Color interpolation between GR gradient stops. */
function grColor(ratio: number): string {
  // ratio = 0 → green, 0.4 → orange, 1 → red
  if (ratio < 0.4) {
    const t = ratio / 0.4;
    const r = Math.round(0 + t * 255);
    const g = Math.round(200 - t * (200 - 165));
    return `rgb(${r},${g},100)`;
  } else {
    const t = (ratio - 0.4) / 0.6;
    const r = 255;
    const g = Math.round(165 - t * 165);
    return `rgb(${r},${g},0)`;
  }
}

interface VBarMeterProps {
  /** 'gr': gain reduction (value is negative dB, range 0 to -30)
   *  'tp': true-peak (value is negative dBTP, range 0 to -12) */
  mode: 'gr' | 'tp';
  labelL: string;
  labelR: string;
  /** Channels shared from App state, updated via meter callback. */
  valL: number;
  valR: number;
}

const GR_RANGE_DB = 30;
const TP_RANGE_DB = 12;

export function VBarMeter({ mode, labelL, labelR, valL, valR }: VBarMeterProps) {
  const range = mode === 'gr' ? GR_RANGE_DB : TP_RANGE_DB;

  function barProps(val: number) {
    // val is negative dB (e.g., -3 means 3 dB reduction)
    const abs = Math.max(0, Math.min(range, -val));
    const pct = (abs / range) * 100;
    const ratio = abs / range;
    return { height: `${pct}%`, background: grColor(ratio) };
  }

  const fmtVal = (v: number) => v < -0.05 ? v.toFixed(1) : '0.0';

  return (
    <div className="vbar-group" style={{ alignItems: 'center' }}>
      <div className="vbar-pair">
        <div className="vbar-col">
          <div className="vbar-label">{labelL}</div>
          <div className="vbar-track">
            <div className="vbar-fill" style={barProps(valL)} />
          </div>
          <div className="vbar-value">{fmtVal(valL)}</div>
        </div>
        <div className="vbar-col">
          <div className="vbar-label">{labelR}</div>
          <div className="vbar-track">
            <div className="vbar-fill" style={barProps(valR)} />
          </div>
          <div className="vbar-value">{fmtVal(valR)}</div>
        </div>
      </div>
    </div>
  );
}
