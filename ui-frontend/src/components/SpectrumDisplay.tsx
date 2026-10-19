import React, { useEffect, useRef } from 'react';
import type { MeterData } from '../types';

interface SpectrumDisplayProps {
  width: number;
  height: number;
  lastMeter: MeterData | null;
}

// Frequency grid lines (Hz).
const FREQ_LINES = [50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000];
const DB_LINES = [-60, -48, -36, -24, -12, 0];

function freqToX(hz: number, width: number): number {
  const logMin = Math.log10(20);
  const logMax = Math.log10(22050);
  return ((Math.log10(hz) - logMin) / (logMax - logMin)) * width;
}

function dbToY(db: number, height: number): number {
  // Map −90..0 dBFS → height..0
  const dbMin = -90;
  const dbMax = 0;
  return ((dbMax - db) / (dbMax - dbMin)) * height;
}

function binToHz(bin: number, totalBins: number, sampleRate: number): number {
  return (bin / totalBins) * (sampleRate / 2);
}

export function SpectrumDisplay({ width, height, lastMeter }: SpectrumDisplayProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const animRef   = useRef<number>(0);
  const meterRef  = useRef<MeterData | null>(null);

  // Keep a ref to the latest meter data for the raf loop
  useEffect(() => {
    meterRef.current = lastMeter;
  }, [lastMeter]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d', { alpha: false })!;

    function draw() {
      const w = width;
      const h = height - 16; // leave 16px for freq labels at bottom

      // Background
      ctx.fillStyle = '#141416';
      ctx.fillRect(0, 0, w, height);

      // Grid lines — dB horizontal
      ctx.strokeStyle = '#2A2A30';
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 4]);
      for (const db of DB_LINES) {
        const y = dbToY(db, h);
        ctx.beginPath();
        ctx.moveTo(0, y);
        ctx.lineTo(w, y);
        ctx.stroke();
        if (db > -90) {
          ctx.fillStyle = '#555566';
          ctx.font = '8px monospace';
          ctx.textAlign = 'right';
          ctx.fillText(`${db}`, w - 2, y - 2);
        }
      }

      // Grid lines — frequency vertical
      for (const hz of FREQ_LINES) {
        const x = freqToX(hz, w);
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, h);
        ctx.stroke();
        const label = hz >= 1000 ? `${hz / 1000}k` : `${hz}`;
        ctx.fillStyle = '#555566';
        ctx.font = '8px system-ui';
        ctx.textAlign = 'center';
        ctx.fillText(label, x, height - 3);
      }
      ctx.setLineDash([]);

      const data = meterRef.current;
      if (!data || data.spectrum_pre.length === 0) {
        animRef.current = requestAnimationFrame(draw);
        return;
      }

      const bins = data.spectrum_pre.length;
      const sr = data.sample_rate || 44100;

      function spectrumPath(magnitudes: number[]): Path2D {
        const path = new Path2D();
        let started = false;
        for (let i = 1; i < bins; i++) {
          const hz = binToHz(i, bins, sr);
          if (hz < 20 || hz > 22050) continue;
          const x = freqToX(hz, w);
          const y = dbToY(magnitudes[i], h);
          if (!started) { path.moveTo(x, h); path.lineTo(x, y); started = true; }
          else path.lineTo(x, y);
        }
        path.lineTo(w, h);
        path.closePath();
        return path;
      }

      // Draw pre-limiting (darker, wider)
      const prePath = spectrumPath(data.spectrum_pre);
      ctx.fillStyle = 'rgba(74,158,255,0.18)';
      ctx.fill(prePath);

      // Draw pre-limiting line
      ctx.strokeStyle = 'rgba(74,158,255,0.45)';
      ctx.lineWidth = 1;
      ctx.stroke(prePath);

      // Draw post-limiting (brighter fill)
      const postPath = spectrumPath(data.spectrum_post);
      ctx.fillStyle = 'rgba(74,158,255,0.40)';
      ctx.fill(postPath);

      // Draw post-limiting line (bright top edge)
      ctx.strokeStyle = 'rgba(74,158,255,0.90)';
      ctx.lineWidth = 1.2;
      ctx.stroke(postPath);

      // GR indicator: small colored region at top showing gain reduction
      if (data.gr_l < -0.05) {
        const grAbs = Math.min(12, -data.gr_l);
        const grHeight = (grAbs / 12) * 6;
        ctx.fillStyle = grAbs > 6 ? 'rgba(255,50,50,0.7)' : grAbs > 2 ? 'rgba(255,165,0,0.7)' : 'rgba(0,200,100,0.7)';
        ctx.fillRect(2, 0, 4, grHeight);
      }

      animRef.current = requestAnimationFrame(draw);
    }

    animRef.current = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(animRef.current);
  }, [width, height]);

  return (
    <canvas
      ref={canvasRef}
      width={width}
      height={height}
      className="spectrum-canvas"
    />
  );
}
