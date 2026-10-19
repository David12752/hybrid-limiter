//! Dual-stage stereo linker.
//!
//! Implements the FabFilter Pro-L 2-style dual linking scheme:
//! - `transient_link` — how tightly to link gain reduction during transients.
//!   High values preserve the centre-image stability on kick/snare hits.
//! - `release_link`   — how tightly to link during release tails.
//!   Lower values allow each channel its own natural decay.
//!
//! # Linking formula
//!
//! ```text
//! link_amount = transient_link × transient_prob
//!             + release_link × (1 − transient_prob)
//!
//! linked_gain = min(gain_l, gain_r)     // most reduction wins
//!
//! out_l = gain_l × (1 − link_amount) + linked_gain × link_amount
//! out_r = gain_r × (1 − link_amount) + linked_gain × link_amount
//! ```
//!
//! Link amount 0.0 → fully independent. Link amount 1.0 → fully linked.

use super::classifier::EventClassification;

/// Dual-stage stereo gain linker.
///
/// Stateless in Phase 0 — computes the linked gain purely from the
/// current per-channel gains and classification. No smoothing state
/// is necessary here because the detectors already smooth their output.
pub struct StereoLinker {
    /// Linking strength on transient events (0 = independent, 1 = fully linked).
    pub transient_link: f32,
    /// Linking strength on release tails (0 = independent, 1 = fully linked).
    pub release_link: f32,
}

impl StereoLinker {
    /// Create a linker with default settings (full transient link, half release link).
    pub fn new() -> Self {
        Self {
            transient_link: 1.0,
            release_link:   0.5,
        }
    }

    /// Apply stereo linking to a pair of per-channel gain multipliers.
    ///
    /// # Arguments
    /// * `gain_l` / `gain_r` — per-channel gain from `GainComputer` (0–1).
    /// * `classification`    — event classification for the current sample.
    ///
    /// # Returns
    /// `(linked_gain_l, linked_gain_r)` — gains after applying the link amount.
    #[inline]
    pub fn process(
        &self,
        gain_l: f32,
        gain_r: f32,
        classification: &EventClassification,
    ) -> (f32, f32) {
        let tp = classification.transient_prob;

        // Interpolate link amount based on transient probability.
        let link_amount =
            self.transient_link * tp + self.release_link * (1.0 - tp);
        let link_amount = link_amount.clamp(0.0, 1.0);

        // Most reduction wins — the final linked gain is the minimum.
        let linked = gain_l.min(gain_r);

        let out_l = gain_l * (1.0 - link_amount) + linked * link_amount;
        let out_r = gain_r * (1.0 - link_amount) + linked * link_amount;

        (out_l, out_r)
    }
}

impl Default for StereoLinker {
    fn default() -> Self { Self::new() }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn make_clf(transient_prob: f32) -> EventClassification {
        EventClassification {
            transient_prob,
            sustained_prob:  1.0 - transient_prob,
            lf_dominance:    0.5,
            spectral_stress: 0.0,
            crest_factor_db: 6.0,
        }
    }

    #[test]
    fn zero_link_is_independent() {
        let linker = StereoLinker { transient_link: 0.0, release_link: 0.0 };
        let clf = make_clf(0.5);
        let (out_l, out_r) = linker.process(0.6, 0.8, &clf);
        assert!((out_l - 0.6).abs() < 1e-5, "L must be independent, got {out_l}");
        assert!((out_r - 0.8).abs() < 1e-5, "R must be independent, got {out_r}");
    }

    #[test]
    fn full_link_equalises_channels() {
        let linker = StereoLinker { transient_link: 1.0, release_link: 1.0 };
        let clf = make_clf(0.5); // 50/50 mix
        let (out_l, out_r) = linker.process(0.6, 0.8, &clf);
        // Both channels should receive the minimum gain (0.6).
        assert!((out_l - 0.6).abs() < 1e-4, "full link L must be min(0.6,0.8)=0.6, got {out_l}");
        assert!((out_r - 0.6).abs() < 1e-4, "full link R must be min(0.6,0.8)=0.6, got {out_r}");
    }

    #[test]
    fn transient_mode_links_more() {
        let linker = StereoLinker { transient_link: 1.0, release_link: 0.0 };
        let t_clf = make_clf(1.0); // pure transient
        let s_clf = make_clf(0.0); // pure sustained

        let (tl, tr) = linker.process(0.6, 0.9, &t_clf);
        let (sl, sr) = linker.process(0.6, 0.9, &s_clf);

        // On a transient, R should be pulled down toward L.
        assert!(tr < 0.9, "transient: R should be pulled toward min, got {tr}");
        // On sustained, channels are independent.
        assert!((sr - 0.9).abs() < 1e-4, "sustained: R must be independent, got {sr}");
        let _ = (tl, sl);
    }
}
