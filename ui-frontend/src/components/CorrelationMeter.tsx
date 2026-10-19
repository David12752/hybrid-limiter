import React from 'react';

interface CorrelationMeterProps {
  correlation: number; // −1 to +1
  crestDb: number;
}

export function CorrelationMeter({ correlation, crestDb }: CorrelationMeterProps) {
  // Map correlation (−1…+1) to CSS fill:
  //   If positive: fill starts at center, extends to the right.
  //   If negative: fill starts at center, extends to the left.
  const fillWidth = Math.abs(correlation) * 50;
  const fillLeft  = correlation >= 0 ? 50 : 50 - fillWidth;
  const fillColor = correlation >= 0.7
    ? 'var(--gr-low)'
    : correlation >= 0
    ? 'var(--gr-mid)'
    : 'var(--gr-high)';

  return (
    <div className="corr-section">
      <div className="corr-label">CORR</div>
      <div className="corr-track">
        <div className="corr-center" />
        <div
          className="corr-fill"
          style={{
            left:       `${fillLeft}%`,
            width:      `${fillWidth}%`,
            background: fillColor,
          }}
        />
      </div>
      <div className="corr-value">{correlation.toFixed(2)}</div>
      <div className="corr-label" style={{ marginTop: 6 }}>CREST</div>
      <div className="corr-value">{crestDb.toFixed(1)} dB</div>
    </div>
  );
}
