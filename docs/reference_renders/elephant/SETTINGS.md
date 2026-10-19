# Voxengo Elephant — Render Settings

Place your rendered WAV files in this folder.
Filename format: `T1_sine.wav`, `T2_sweep.wav`, etc.

---

## Plugin Settings (Transparent / Most Neutral)

| פרמטר | ערך | הערה |
|-------|-----|------|
| **Input Gain (InpGain)** | **0.0 dB** | |
| **Clip Level** | **−0.3 dBFS** | זה ה-ceiling של Elephant |
| **Threshold** | **−1.0 dBFS** | |
| **Limiting Mode** | **Limiting 1** | הכי ניטרלי — לא "Clipping" |
| **Lookahead** | **5.0 ms** | ← חשוב להתאמה |
| **Attack** | **5.0 ms** | שווה ל-lookahead |
| **Release** | **Auto** | |
| **Oversampling** | **4×** | True Peak accuracy |
| **ISP / True Peak** | **ON** | "Use ISP clipping" אם קיים |
| **Stereo Link** | **100%** | |
| **Dithering** | **Off / None** | ← כבה לגמרי |
| **Output Gain** | **0.0 dB** | |

> **הערה על Clip Level**: ב-Elephant הסף ה-output נקרא "Clip Level" ולא Ceiling.  
> שים **−0.3** (בלי dBTP — Elephant עובד עם dBFS אבל עם oversampling ה-ISP מכוסה).

> **הערה על Mode**: "Limiting 2" קצת פחות שקוף ויוצר יותר harmonic density.  
> לצרכי השוואה ניטרלית — השתמש ב-**Limiting 1**.

## Export Settings (DAW)

- Format: **WAV, 32-bit float**
- Sample rate: **44100 Hz** (same as source)
- No dither on export
- No normalisation

## Files to Render

| שם קובץ מקור | שמור בשם | נמצא ב |
|--------------|----------|---------|
| `sine_1khz_m6dbfs.wav` | `T1_sine.wav` | `tests/corpus/` |
| `sine_sweep_m6dbfs.wav` | `T2_sweep.wav` | `tests/corpus/` |
| `pink_noise_m12dbfs.wav` | `T3_pink.wav` | `tests/corpus/` |
| `square_onset_m3dbfs.wav` | `T4_onset.wav` | `tests/corpus/` |
| `bs1770_tp_test_997hz.wav` | `T9_bs1770.wav` | `tests/corpus/` |
