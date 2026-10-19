# render_corpus.ps1 — Batch-render all Phase 4 test corpus items with hybrid-limiter.
#
# Usage:
#   .\scripts\render_corpus.ps1 [-Release] [-Threshold <dB>] [-Ceiling <dBTP>]
#
# Outputs land in docs/reference_renders/hl/<id>.wav
#
# Adjust -Threshold and -Ceiling to match the competitor settings used in
# docs/comparison_protocol.md before running comparisons.

param(
    [switch]$Release,
    [float]$Threshold   = -1.0,
    [float]$Ceiling     = -0.3,
    [float]$LookaheadMs = 5.0,
    [string]$Style      = "transparent"
)

$ErrorActionPreference = "Stop"
$Root      = Split-Path $PSScriptRoot -Parent
$Binary    = if ($Release) { "$Root\target\release\limiter_render" } `
             else          { "$Root\target\debug\limiter_render"   }
$OutDir    = "$Root\docs\reference_renders\hl"
$CorpusDir = "$Root\tests\corpus"

if (-not (Test-Path $Binary)) {
    Write-Host "Building limiter_render$( if ($Release) { ' (release)' } )…"
    Push-Location $Root
    if ($Release) { cargo build --bin limiter_render --release }
    else          { cargo build --bin limiter_render }
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Test corpus entries: (test_id, input_filename)
$Corpus = @(
    @{ Id = "T1_sine";    File = "sine_1khz_m6dbfs.wav"      },
    @{ Id = "T2_sweep";   File = "sine_sweep_m6dbfs.wav"     },
    @{ Id = "T3_pink";    File = "pink_noise_m12dbfs.wav"    },
    @{ Id = "T4_onset";   File = "square_onset_m3dbfs.wav"   },
    @{ Id = "T9_bs1770";  File = "bs1770_tp_test_997hz.wav"  }
)

foreach ($item in $Corpus) {
    $Input  = "$CorpusDir\$($item.File)"
    $Output = "$OutDir\$($item.Id).wav"
    if (-not (Test-Path $Input)) {
        Write-Warning "Corpus file not found: $Input — run scripts\generate_test_corpus.py first"
        continue
    }
    Write-Host "Rendering $($item.Id) → hl\$($item.Id).wav"
    & $Binary `
        --input    $Input `
        --output   $Output `
        --threshold $Threshold `
        --ceiling   $Ceiling `
        --lookahead $LookaheadMs `
        --style    $Style
}

Write-Host ""
Write-Host "Done.  Renders are in: $OutDir"
Write-Host "Add competitor renders (T1_sine.wav, etc.) to:"
Write-Host "  docs\reference_renders\prol2\"
Write-Host "  docs\reference_renders\oxford\"
Write-Host "  docs\reference_renders\elephant\"
Write-Host "(See SETTINGS.md in each folder for exact plugin settings)"
Write-Host "Then run:  python scripts\run_null_tests.py"
