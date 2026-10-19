// Metering snapshot sent from Rust every ~16 ms.
export interface MeterData {
  gr_l: number;          // gain reduction left (dB, ≤ 0)
  gr_r: number;          // gain reduction right (dB, ≤ 0)
  lufs_m: number;        // momentary loudness (LUFS)
  lufs_s: number;        // short-term (LUFS)
  lufs_i: number;        // integrated (LUFS)
  lra: number;           // loudness range (LU)
  true_peak_dbtp: number;// true peak (dBTP)
  correlation: number;   // stereo correlation (−1 … +1)
  crest_db: number;      // crest factor (dB)
  spectrum_pre: number[];  // 256 bins, dBFS, pre-limiting
  spectrum_post: number[]; // 256 bins, dBFS, post-limiting
  sample_rate: number;
}

// All parameter values (normalized 0..1).
export interface ParamState {
  // floats
  input_gain: number;
  threshold: number;
  ceiling: number;
  lookahead_ms: number;
  release_ms: number;
  character_amount: number;
  transient_link: number;
  release_link: number;
  // booleans (0 or 1)
  dc_removal: number;
  // enums (index, normalized)
  release_mode: number;
  character_mode: number;
  character_routing: number;
  style: number;
  oversampling: number;
  stereo_mode: number;
  dither_mode: number;
  routing_mode: number;
}

// IPC messages sent from JS → Rust via window.ipc.postMessage(json).
export type OutMessage =
  | { type: 'init' }
  | { type: 'begin_param'; id: string }
  | { type: 'set_param';   id: string; normalized: number }
  | { type: 'end_param';   id: string }
  | { type: 'resize';      scale: number }
  | { type: 'req_meters' };
