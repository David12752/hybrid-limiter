import React, { useCallback, useRef, useState } from 'react';
import { bridge } from '../bridge';

// Knob arc geometry: 270° range, starting at bottom-left (7-o'clock).
const START_DEG = 135;   // degrees, 0 = top, clockwise
const RANGE_DEG = 270;

function degToRad(d: number) { return (d - 90) * (Math.PI / 180); }

function arcPath(cx: number, cy: number, r: number, fromDeg: number, toDeg: number): string {
  const s = { x: cx + r * Math.cos(degToRad(fromDeg)), y: cy + r * Math.sin(degToRad(fromDeg)) };
  const e = { x: cx + r * Math.cos(degToRad(toDeg)),   y: cy + r * Math.sin(degToRad(toDeg)) };
  const large = toDeg - fromDeg > 180 ? 1 : 0;
  return `M ${s.x.toFixed(2)} ${s.y.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${e.x.toFixed(2)} ${e.y.toFixed(2)}`;
}

interface KnobProps {
  id: string;
  label: string;
  unit: string;
  normalized: number;         // 0..1 from Rust/state
  displayValue: string;       // already-formatted string, e.g. "-3.2 dBTP"
  onNorm: (v: number) => void; // called when user drags
  size?: number;              // svg size in px (default 56)
  accentColor?: string;
}

export function Knob({
  id, label, unit, normalized, displayValue, onNorm,
  size = 56, accentColor = 'var(--accent)',
}: KnobProps) {
  const cx = size / 2;
  const cy = size / 2;
  const trackR = size * 0.38;
  const innerR = size * 0.26;

  const endDeg = START_DEG + RANGE_DEG;
  const valueDeg = START_DEG + normalized * RANGE_DEG;

  const trackPath = arcPath(cx, cy, trackR, START_DEG, endDeg);
  const valuePath = arcPath(cx, cy, trackR, START_DEG, valueDeg);

  // Indicator-dot position
  const dotRad = degToRad(valueDeg);
  const dotX = cx + (innerR + 2) * Math.cos(dotRad);
  const dotY = cy + (innerR + 2) * Math.sin(dotRad);

  const dragging = useRef(false);
  const dragRef  = useRef({ startY: 0, startNorm: 0 });
  const [hovered, setHovered] = useState(false);

  const onMouseDown = useCallback((e: React.MouseEvent) => {
    e.preventDefault();
    dragging.current = true;
    dragRef.current = { startY: e.clientY, startNorm: normalized };
    bridge.beginParam(id);

    const onMove = (ev: MouseEvent) => {
      if (!dragging.current) return;
      const sensitivity = ev.shiftKey ? 800 : 200;
      const delta = (dragRef.current.startY - ev.clientY) / sensitivity;
      const next = Math.max(0, Math.min(1, dragRef.current.startNorm + delta));
      onNorm(next);
      bridge.setParam(id, next);
    };
    const onUp = () => {
      dragging.current = false;
      bridge.endParam(id);
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  }, [id, normalized, onNorm]);

  const onWheel = useCallback((e: React.WheelEvent) => {
    e.preventDefault();
    const step = e.shiftKey ? 0.002 : 0.01;
    const next = Math.max(0, Math.min(1, normalized - Math.sign(e.deltaY) * step));
    bridge.beginParam(id);
    bridge.setParam(id, next);
    bridge.endParam(id);
    onNorm(next);
  }, [id, normalized, onNorm]);

  const onDblClick = useCallback(() => {
    // Double-click: reset to center (0.5) as a sensible gesture.
    bridge.beginParam(id);
    bridge.setParam(id, 0.5);
    bridge.endParam(id);
    onNorm(0.5);
  }, [id, onNorm]);

  return (
    <div className="knob-cell">
      <div
        className="knob-wrap"
        style={{ width: size, height: size }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onMouseDown={onMouseDown}
        onWheel={onWheel}
        onDoubleClick={onDblClick}
      >
        <svg width={size} height={size} style={{ display: 'block', overflow: 'visible' }}>
          {/* Outer glow */}
          {hovered && <circle cx={cx} cy={cy} r={trackR + 5} fill="none" stroke={accentColor} strokeWidth={6} opacity={0.08} />}
          {/* Track background */}
          <path d={trackPath} fill="none" stroke="var(--bg-mid)" strokeWidth={3} strokeLinecap="round" />
          {/* Value arc */}
          {normalized > 0.001 && (
            <path d={valuePath} fill="none" stroke={accentColor} strokeWidth={3} strokeLinecap="round" />
          )}
          {/* Body */}
          <circle cx={cx} cy={cy} r={innerR} fill="var(--bg-light)" stroke="var(--border-subtle)" strokeWidth={1} />
          {/* Indicator dot */}
          <circle cx={dotX} cy={dotY} r={2.2} fill={accentColor} />
        </svg>

        {hovered && (
          <div className="knob-value">{displayValue} <span style={{ color: 'var(--text-dim)' }}>{unit}</span></div>
        )}
      </div>
      <div className="knob-label">{label}</div>
    </div>
  );
}
