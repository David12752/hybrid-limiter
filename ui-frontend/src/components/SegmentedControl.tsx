import React from 'react';
import { bridge } from '../bridge';

interface SegmentedControlProps {
  id: string;
  label: string;
  options: string[];
  /** Index of the currently selected option. */
  activeIndex: number;
  onIndex: (i: number) => void;
}

export function SegmentedControl({ id, label, options, activeIndex, onIndex }: SegmentedControlProps) {
  const total = options.length;

  function click(i: number) {
    const norm = total > 1 ? i / (total - 1) : 0;
    bridge.beginParam(id);
    bridge.setParam(id, norm);
    bridge.endParam(id);
    onIndex(i);
  }

  return (
    <div className="seg-wrap">
      <div className="seg-label">{label}</div>
      <div className="seg-control">
        {options.map((opt, i) => (
          <button
            key={opt}
            className={`seg-btn${i === activeIndex ? ' active' : ''}`}
            onClick={() => click(i)}
            title={opt}
          >
            {opt}
          </button>
        ))}
      </div>
    </div>
  );
}
