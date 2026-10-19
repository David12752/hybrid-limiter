# FabFilter Pro-L 2 — Render Settings

Place your rendered WAV files in this folder.
Filename format: `T1_sine.wav`, `T2_sweep.wav`, etc.

---

## Plugin Settings (Transparent / Most Neutral)

> **איך Pro-L 2 עובד**: אין "Threshold" נפרד.
> הלימיטינג קורה כשהסיגנל פוגע בתקרת ה-Output.
> הכפתור "Gain" דוחף את הסיגנל לתוך התקרה.
> לבדיקות שלנו — **אל תדחוף Gain**. תן לסיגנל להגיע לתקרה בכוחות עצמו.

| פרמטר | ערך | איפה בממשק |
|-------|-----|-------------|
| **GAIN** | **0.0 dB** | סליידר גדול שמאל (אל תגע) |
| **Output (Ceiling)** | **−0.3 dBTP** | פינה ימין תחתון — "Out: 0.0 dBTP" → שנה ל -0.3 |
| **Style** | **Transparent** | כפתור שמאל למטה — כרגע "Modern" → לחץ עד Transparent |
| **Lookahead** | **5.0 ms** | ידית ראשונה — גרור לקצה הימני |
| **True Peak Limiting** | **ON** | כבר דלוק ✅ (סרגל ירוק "TP" למטה) |
| **Oversampling** | **4×** | כפתור "Oversampling: Off" למטה → שנה ל 4x |
| **Attack** | Automatic (אל תגע) | |
| **Release** | Automatic (אל תגע) | |
| **CHANNEL LINKING — Transients** | **100%** | ידית שמאלית מתוך השתיים |
| **CHANNEL LINKING — Release** | **100%** | ידית ימנית מתוך השתיים |
| **Dither** | **Off** | כבר כבוי ✅ |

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
