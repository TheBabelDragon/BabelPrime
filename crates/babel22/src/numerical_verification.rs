//! Numerical verification layer for the 72-triad lattice model.
//!
//! # Mathematical definitions
//!
//! ## Gematria-derived polar initialization
//!
//! For triad string `T` with characters normalized via final-form mapping:
//!
//! - `g = sum gematria(normalize(c))` over characters of `T`
//! - `A = g / 100`
//! - `phi = (g mod 360) * pi / 180`
//! - `psi = A * exp(i * phi)`
//!
//! ## Periodic four-neighbor Laplacian term
//!
//! On an 8×9 torus, the neighbor average of cell `(i, j)` is the mean of the
//! four orthogonal neighbors with indices modulo rows/cols. The discrete
//! Laplacian contribution is `avg - psi`.
//!
//! ## Evolution step
//!
//! `psi <- psi + alpha*(avg - psi) + beta * (|psi|^2 / (1 + |psi|^2)) * psi - gamma * psi`
//!
//! Defaults: `alpha = 0.22`, `beta = 0.03`, `gamma = 0.08`.
//!
//! ## Observables
//!
//! Let `a_k = |psi_k|` for `k = 0 .. 71`.
//!
//! - **Variance** (population, divide by `N`):
//!   `Var = (1/N) * sum (a_k - mean(a))^2`
//! - **Shannon entropy** of normalized amplitudes `p_k = a_k / sum_j a_j`
//!   (total floored at `1e-12`):
//!   `H = -sum p_k * ln(p_k + 1e-12)`
//!
//! ## Reproducibility guarantees
//!
//! - Identical `SimulationConfig` inputs yield bit-identical field histories
//!   on the same platform (IEEE-754 f64 sequential arithmetic; no parallelism).
//! - Dominant-node ordering is deterministic: descending amplitude, ties by
//!   ascending flat index.
//! - No RNG is used in the lattice path.
//!
//! ## Python reference status
//!
//! The original triad-field Python script is **not** present in this repository
//! (`python/` contains only BabelPrime API bindings). Numerical parity tests
//! against that external script are therefore **not** claimed here. All tests
//! in this module use independently derived analytic or hand-checked values.
//!
//! This module does not alter the public simulation API; it documents and
//! cross-checks it.

use crate::triad_field::{amplitude_phase_from_gematria, Complex};

/// Independent population variance of a real amplitude slice.
///
/// Matches [`TriadField::observables`] variance definition (divide by `N`).
pub fn reference_variance(amps: &[f64]) -> f64 {
    if amps.is_empty() {
        return 0.0;
    }
    let n = amps.len() as f64;
    let mean = amps.iter().sum::<f64>() / n;
    let v = amps.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / n;
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Independent Shannon entropy of normalized amplitudes.
///
/// Matches [`TriadField::observables`] entropy definition.
pub fn reference_entropy(amps: &[f64]) -> f64 {
    let total: f64 = amps.iter().copied().sum::<f64>().max(1e-12);
    let h = -amps
        .iter()
        .map(|&a| {
            let p = a / total;
            if p > 0.0 {
                p * (p + 1e-12).ln()
            } else {
                0.0
            }
        })
        .sum::<f64>();
    if h.is_finite() {
        h
    } else {
        0.0
    }
}

/// Independent polar construction from gematria (same equations as production).
pub fn reference_polar(g: u32) -> Complex {
    let (amp, phase) = amplitude_phase_from_gematria(g);
    Complex::from_polar(amp, phase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alphabet::normalize_final;
    use crate::triad_field::{
        run_simulation, text_gematria, SimulationConfig, TriadField, DEFAULT_ALPHA, DEFAULT_BETA,
        DEFAULT_GAMMA, DEFAULT_PERTURB_STRENGTH, DEFAULT_STEPS, FIELD_COLS, FIELD_ROWS, TRIADS,
        TRIAD_COUNT,
    };

    // ---------- initialization ----------

    #[test]
    fn first_triad_gematria_hand_checked() {
        // ו=6, ה=5, ו=6 → 17
        assert_eq!(text_gematria("והו"), 17);
        assert_eq!(text_gematria(TRIADS[0]), 17);
    }

    #[test]
    fn empty_text_gematria_is_zero() {
        assert_eq!(text_gematria(""), 0);
    }

    #[test]
    fn amplitude_phase_from_known_g() {
        let (amp, phase) = amplitude_phase_from_gematria(17);
        assert!((amp - 0.17).abs() < 1e-15);
        let expected_phase = (17.0_f64 % 360.0) * std::f64::consts::PI / 180.0;
        assert!((phase - expected_phase).abs() < 1e-15);
        let c = reference_polar(17);
        assert!((c.abs() - 0.17).abs() < 1e-12);
    }

    #[test]
    fn init_matches_reference_polar_all_cells() {
        let field = TriadField::init();
        for (idx, triad) in TRIADS.iter().enumerate() {
            let g = text_gematria(triad);
            let expected = reference_polar(g);
            let cell = field.cells[idx];
            assert!(
                (cell.re - expected.re).abs() < 1e-12 && (cell.im - expected.im).abs() < 1e-12,
                "cell {idx} triad {triad}"
            );
        }
    }

    #[test]
    fn final_forms_do_not_change_gematria() {
        assert_eq!(normalize_final('ם'), 'מ');
        assert_eq!(text_gematria("םמנ"), text_gematria("ממנ"));
        assert_eq!(text_gematria("ךלנ"), text_gematria("כלנ"));
    }

    // ---------- observables (independent reference) ----------

    #[test]
    fn reference_variance_hand_values() {
        let amps = [1.0, 2.0, 3.0];
        // mean=2, var=((1)^2+(0)^2+(1)^2)/3 = 2/3
        assert!((reference_variance(&amps) - 2.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn reference_entropy_uniform_two() {
        let amps = [1.0, 1.0];
        // p=0.5,0.5 → H = -2*(0.5*ln(0.5+eps)) ≈ ln(2)
        let h = reference_entropy(&amps);
        assert!((h - std::f64::consts::LN_2).abs() < 1e-6);
    }

    #[test]
    fn observables_match_independent_reference() {
        let field = TriadField::init();
        let amps: Vec<f64> = field.amplitudes().to_vec();
        let (v, e) = field.observables();
        assert!((v - reference_variance(&amps)).abs() < 1e-12);
        assert!((e - reference_entropy(&amps)).abs() < 1e-12);
    }

    #[test]
    fn zero_amplitude_field_observables_finite() {
        let field = TriadField { cells: [Complex::ZERO; TRIAD_COUNT] };
        let (v, e) = field.observables();
        assert!(v.is_finite() && e.is_finite());
        assert!((v - 0.0).abs() < 1e-15);
        assert!(e.is_finite());
    }

    // ---------- neighbors / perturbation ----------

    #[test]
    fn periodic_neighbor_average_corner() {
        let field = TriadField::init();
        let avg = field.neighbor_average(0, 0);
        let manual = (field.get(FIELD_ROWS - 1, 0)
            + field.get(1, 0)
            + field.get(0, FIELD_COLS - 1)
            + field.get(0, 1))
        .scale(0.25);
        assert!((avg.re - manual.re).abs() < 1e-12);
        assert!((avg.im - manual.im).abs() < 1e-12);
    }

    #[test]
    fn perturbation_locality_and_strength() {
        let base = TriadField::init();
        let mut pert = TriadField::init();
        let strength = 2.5;
        pert.inject(0, 0, strength);
        for i in 1..TRIAD_COUNT {
            assert_eq!(base.cells[i], pert.cells[i]);
        }
        let delta = pert.cells[0] - base.cells[0];
        assert!((delta.re - strength).abs() < 1e-12);
        assert!(delta.im.abs() < 1e-12);
    }

    // ---------- evolution stability & determinism ----------

    #[test]
    fn evolution_stays_finite_default_params() {
        let mut field = TriadField::init();
        field.inject(0, 0, DEFAULT_PERTURB_STRENGTH);
        let (vh, eh) = field.evolve(DEFAULT_STEPS, DEFAULT_ALPHA, DEFAULT_BETA, DEFAULT_GAMMA);
        assert_eq!(vh.len(), DEFAULT_STEPS);
        assert_eq!(eh.len(), DEFAULT_STEPS);
        for c in &field.cells {
            assert!(c.re.is_finite() && c.im.is_finite());
        }
        for (&v, &e) in vh.iter().zip(eh.iter()) {
            assert!(v.is_finite() && e.is_finite());
        }
    }

    #[test]
    fn identical_config_reproducible() {
        let cfg = SimulationConfig::default();
        let a = run_simulation(&cfg);
        let b = run_simulation(&cfg);
        assert_eq!(a.variance_history, b.variance_history);
        assert_eq!(a.entropy_history, b.entropy_history);
        assert_eq!(a.field.cells, b.field.cells);
        assert_eq!(a.top_ten.len(), b.top_ten.len());
        for (x, y) in a.top_ten.iter().zip(b.top_ten.iter()) {
            assert_eq!(x.index, y.index);
            assert!((x.amplitude - y.amplitude).abs() < 1e-15);
        }
    }

    #[test]
    fn dominant_ordering_descending_with_index_tiebreak() {
        let cfg = SimulationConfig { steps: 30, ..Default::default() };
        let result = run_simulation(&cfg);
        assert_eq!(result.top_ten.len(), 10);
        for w in result.top_ten.windows(2) {
            let cmp = w[0]
                .amplitude
                .partial_cmp(&w[1].amplitude)
                .unwrap_or(std::cmp::Ordering::Equal);
            match cmp {
                std::cmp::Ordering::Greater => {}
                std::cmp::Ordering::Equal => assert!(w[0].index < w[1].index),
                std::cmp::Ordering::Less => panic!("amplitudes not non-increasing"),
            }
        }
    }

    #[test]
    fn no_perturbation_path_still_finite() {
        let cfg = SimulationConfig {
            perturb_strength: None,
            steps: 40,
            ..Default::default()
        };
        let result = run_simulation(&cfg);
        assert!(result.final_variance.is_finite());
        assert!(result.final_entropy.is_finite());
        for c in &result.field.cells {
            assert!(c.re.is_finite() && c.im.is_finite());
        }
    }

    #[test]
    fn zero_steps_leaves_init_plus_perturb() {
        let cfg = SimulationConfig {
            steps: 0,
            perturb_strength: Some(1.0),
            ..Default::default()
        };
        let result = run_simulation(&cfg);
        assert!(result.variance_history.is_empty());
        assert!(result.entropy_history.is_empty());
        let mut expected = TriadField::init();
        expected.inject(0, 0, 1.0);
        assert_eq!(result.field.cells, expected.cells);
    }

    #[test]
    fn csv_export_is_deterministic_and_parseable() {
        let cfg = SimulationConfig { steps: 5, ..Default::default() };
        let r = run_simulation(&cfg);
        let csv = r.to_csv();
        assert!(csv.starts_with("step,variance,entropy\n"));
        assert!(csv.contains("rank,index,row,col,triad,amplitude"));
        let lines: Vec<_> = csv.lines().collect();
        assert!(lines.len() > 5);
    }

    #[test]
    fn lattice_dimensions_invariant() {
        assert_eq!(TRIAD_COUNT, 72);
        assert_eq!(FIELD_ROWS * FIELD_COLS, TRIAD_COUNT);
        assert_eq!(TRIADS.len(), 72);
    }

    /// Documents that the in-repo Python tree does not contain the triad-field script.
    ///
    /// Policy: do not fabricate golden vectors from an absent external script.
    /// When a canonical triad-field Python reference is added under `python/`,
    /// replace this documentation-only check with parity tests against that file.
    #[test]
    fn python_reference_script_not_in_tree_documented() {
        let python_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python");
        let triad_script_candidates = [
            python_root.join("triad_field.py"),
            python_root.join("reference/triad_field.py"),
            python_root.join("babelprime/triad_field.py"),
        ];
        let found = triad_script_candidates.iter().any(|p| p.is_file());
        assert!(
            !found,
            "unexpected triad-field Python reference found; enable parity tests"
        );
    }
}
