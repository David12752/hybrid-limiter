# Sonnox Oxford Limiter v2 — Render Settings

Place your rendered WAV files in this folder.
Filename format: `T1_sine.wav`, `T2_sweep.wav`, etc.

---

## Plugin Settings (Transparent / Most Neutral)

| פרמטר | ערך | הערה |
|-------|-----|------|
| **Input Trim** | **0.0 dB** | אל תוסיף gain |
| **Threshold** | **−1.0 dBFS** | |
| **Output** | **−0.3 dBFS** | Oxford לא עושה dBTP — שים −0.3 dBFS |
| **ISP Detection** | **ON** | ← זה ה-True Peak של Oxford (v2) |
| **Enhance** | **0.0** | כבה לגמרי — מוסיף דחיסה שלא רוצים |
| **Attack** | Auto / Fastest | Oxford לא חושף lookahead ידני |
| **Release** | Auto | |
| **Safe Mode** | **ON** | מונע ISP — שקול ל-True Peak |
| **Dither section** | **Bypass / Off** | |

> **הערה על Lookahead**: ל-Oxford אין שליטה ידנית ב-lookahead.
> ה-lookahead הפנימי הוא **~2 ms** (קבוע).  
> זה **שונה** מ-5ms שלנו — לכן הנתון שייראה ב-null test יכלול את ההפרש הזה.
> הסקריפט מטפל בזה אוטומטית עם cross-correlation alignment.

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
