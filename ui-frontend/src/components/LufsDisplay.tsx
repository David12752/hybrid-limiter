import React from 'react';

interface LufsDisplayProps {
  lufsM: number;
  lufsS: number;
  lufsI: number;
  lra: number;
}

// Typical integrated loudness range: -60 to 0 LUFS.
const LUFS_MIN = -60;
const LUFS_MAX = 0;

function lufsBar(val: number): number {
  return Math.max(0, Math.min(100, ((val - LUFS_MIN) / (LUFS_MAX - LUFS_MIN)) * 100));
}

function fmt(v: number): string {
  if (!isFinite(v) || v < -59.9) return '−∞';
  return v.toFixed(1);
}

export function LufsDisplay({ lufsM, lufsS, lufsI, lra }: LufsDisplayProps) {
  return (
    <div className="lufs-section">
      {/* Top row: LUFS-M (large) + LUFS-I (large) */}
      <div className="lufs-row" style={{ justifyContent: 'space-around' }}>
        <div className="lufs-cell">
          <div className="lufs-label">M</div>
          <div className="lufs-value-large">{fmt(lufsM)}</div>
          <div className="lufs-unit">LUFS</div>
          <div className="lufs-bar-track">
            <div className="lufs-bar-fill" style={{ width: `${lufsBar(lufsM)}%` }} />
          </div>
        </div>
        <div className="lufs-cell">
          <div className="lufs-label">S</div>
          <div className="lufs-value-large">{fmt(lufsS)}</div>
          <div className="lufs-unit">LUFS</div>
          <div className="lufs-bar-track">
            <div className="lufs-bar-fill" style={{ width: `${lufsBar(lufsS)}%`, background: 'var(--gr-low)' }} />
          </div>
        </div>
        <div className="lufs-cell">
          <div className="lufs-label">I</div>
          <div className="lufs-value-large" style={{ color: 'var(--accent)' }}>{fmt(lufsI)}</div>
          <div className="lufs-unit">LUFS</div>
          <div className="lufs-bar-track">
            <div className="lufs-bar-fill" style={{ width: `${lufsBar(lufsI)}%`, background: 'var(--accent)' }} />
          </div>
        </div>
        <div className="lufs-cell">
          <div className="lufs-label">LRA</div>
          <div className="lufs-value-small">{lra.toFixed(1)}</div>
          <div className="lufs-unit">LU</div>
          <div className="lufs-bar-track">
            <div className="lufs-bar-fill" style={{ width: `${Math.min(100, lra / 20 * 100)}%`, background: 'var(--gr-mid)' }} />
          </div>
        </div>
      </div>
    </div>
  );
}
