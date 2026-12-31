//! Exploratory 72-triad complex lattice model (8×9).
//!
//! Ports the behavioral specification of the accompanying Python triad-field
//! script. This is a **numerical lattice experiment**, not experimentally
//! validated physics, proven topology, or evidence of a physical mechanism.
//!
//! Final-form Hebrew letters are normalized via [`crate::alphabet::normalize_final`]
//! and valued via [`crate::gematria::gematria_of`].

use crate::alphabet::normalize_final;
use crate::gematria::gematria_of;

/// Number of triads / lattice cells.
pub const TRIAD_COUNT: usize = 72;
/// Lattice rows.
pub const FIELD_ROWS: usize = 8;
/// Lattice columns.
pub const FIELD_COLS: usize = 9;

/// Default evolution coupling (α).
pub const DEFAULT_ALPHA: f64 = 0.22;
/// Default nonlinear coefficient (β).
pub const DEFAULT_BETA: f64 = 0.03;
/// Default damping (γ).
pub const DEFAULT_GAMMA: f64 = 0.08;
/// Default evolution step count.
pub const DEFAULT_STEPS: usize = 120;
/// Default external perturbation strength.
pub const DEFAULT_PERTURB_STRENGTH: f64 = 2.5;

/// Exact 72 triad strings (row-major, 8×9), order preserved from the reference script.
pub const TRIADS: [&str; TRIAD_COUNT] = [
    "והו", "יזה", "ואל", "התנ", "וחי", "ההה", "והו", "םמנ", "במד", "ילי", "דלא", "ילכ", "אאה",
    "חהל", "כימ", "ינד", "ליי", "קנמ", "טיס", "ואל", "וול", "תרי", "קוכ", "לוו", "שחה", "חרה",
    "עיא", "םלע", "עהה", "להפ", "האש", "דנמ", "הלי", "םמע", "רצמ", "ובח", "שהמ", "לזי", "ךלנ",
    "ייר", "ינא", "לאס", "אננ", "במו", "האר", "הלל", "הבמ", "ייי", "םוא", "םעח", "ירע", "תינ",
    "ההי", "מבי", "אכא", "ירה", "הלמ", "בכל", "הער", "לשע", "הבמ", "ונע", "ייה", "תהכ", "םקה",
    "והח", "רשו", "זיי", "הימ", "יופ", "יחמ", "םומ",
];

/// Minimal complex number (f64 components) for the lattice field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    /// Zero.
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };

    /// Construct from rectangular components.
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// `amp * exp(i * phase)`.
    pub fn from_polar(amp: f64, phase: f64) -> Self {
        Self { re: amp * phase.cos(), im: amp * phase.sin() }
    }

    /// Modulus.
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Argument (phase) in radians.
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// Scale by a real factor.
    pub fn scale(self, s: f64) -> Self {
        Self { re: self.re * s, im: self.im * s }
    }
}

impl std::ops::Add for Complex {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self { re: self.re + rhs.re, im: self.im + rhs.im }
    }
}

impl std::ops::Sub for Complex {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self { re: self.re - rhs.re, im: self.im - rhs.im }
    }
}

impl std::ops::AddAssign for Complex {
    fn add_assign(&mut self, rhs: Self) {
        self.re += rhs.re;
        self.im += rhs.im;
    }
}

/// Sum gematria of every alphabet character in `text` (finals normalized).
/// Non-alphabet characters contribute 0 (matches the Python reference).
pub fn text_gematria(text: &str) -> u32 {
    text.chars().map(|c| gematria_of(normalize_final(c)).unwrap_or(0)).sum()
}

/// Amplitude and phase from gematria per the source equations:
/// `amp = g / 100`, `phase = (g % 360) * π / 180`.
pub fn amplitude_phase_from_gematria(g: u32) -> (f64, f64) {
    let amp = (g as f64) / 100.0;
    let phase = ((g % 360) as f64) * std::f64::consts::PI / 180.0;
    (amp, phase)
}

/// 8×9 complex field (row-major storage).
#[derive(Debug, Clone, PartialEq)]
pub struct TriadField {
    /// Flat row-major cells (`FIELD_ROWS * FIELD_COLS`).
    pub cells: [Complex; TRIAD_COUNT],
}

impl TriadField {
    /// Initialize from the triad corpus using gematria-derived polar values.
    pub fn init() -> Self {
        let mut cells = [Complex::ZERO; TRIAD_COUNT];
        for (idx, triad) in TRIADS.iter().enumerate() {
            let g = text_gematria(triad);
            let (amp, phase) = amplitude_phase_from_gematria(g);
            cells[idx] = Complex::from_polar(amp, phase);
        }
        Self { cells }
    }

    /// Cell at row `i`, column `j`.
    pub fn get(&self, i: usize, j: usize) -> Complex {
        self.cells[i * FIELD_COLS + j]
    }

    /// Mutable cell at row `i`, column `j`.
    pub fn get_mut(&mut self, i: usize, j: usize) -> &mut Complex {
        &mut self.cells[i * FIELD_COLS + j]
    }

    /// Periodic four-neighbor average.
    pub fn neighbor_average(&self, i: usize, j: usize) -> Complex {
        let r = FIELD_ROWS;
        let c = FIELD_COLS;
        let up = self.get((i + r - 1) % r, j);
        let down = self.get((i + 1) % r, j);
        let left = self.get(i, (j + c - 1) % c);
        let right = self.get(i, (j + 1) % c);
        (up + down + left + right).scale(0.25)
    }

    /// Inject an external perturbation at `(row, col)` with given strength and phase 0.
    pub fn inject(&mut self, row: usize, col: usize, strength: f64) {
        let add = Complex::from_polar(strength, 0.0);
        *self.get_mut(row, col) += add;
    }

    /// One evolution step with parameters α, β, γ.
    pub fn step(&mut self, alpha: f64, beta: f64, gamma: f64) {
        let mut new = [Complex::ZERO; TRIAD_COUNT];
        for i in 0..FIELD_ROWS {
            for j in 0..FIELD_COLS {
                let psi = self.get(i, j);
                let lap = self.neighbor_average(i, j) - psi;
                let mag2 = psi.abs().powi(2);
                let nonlinear = psi.scale(beta * (mag2 / (1.0 + mag2)));
                let damping = psi.scale(-gamma);
                new[i * FIELD_COLS + j] = psi + lap.scale(alpha) + nonlinear + damping;
            }
        }
        self.cells = new;
    }

    /// Evolve for `steps` iterations; return variance and entropy histories.
    pub fn evolve(&mut self, steps: usize, alpha: f64, beta: f64, gamma: f64) -> (Vec<f64>, Vec<f64>) {
        let mut var_hist = Vec::with_capacity(steps);
        let mut ent_hist = Vec::with_capacity(steps);
        for _ in 0..steps {
            self.step(alpha, beta, gamma);
            let (v, e) = self.observables();
            var_hist.push(v);
            ent_hist.push(e);
        }
        (var_hist, ent_hist)
    }

    /// Amplitude variance and Shannon entropy of normalized amplitudes.
    pub fn observables(&self) -> (f64, f64) {
        let amps: Vec<f64> = self.cells.iter().map(|c| c.abs()).collect();
        let mean = amps.iter().sum::<f64>() / amps.len() as f64;
        let variance = amps.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / amps.len() as f64;
        let total: f64 = amps.iter().sum::<f64>().max(1e-12);
        let entropy = -amps
            .iter()
            .map(|a| {
                let p = a / total;
                if p > 0.0 {
                    p * (p + 1e-12).ln()
                } else {
                    0.0
                }
            })
            .sum::<f64>();
        let variance = if variance.is_finite() { variance } else { 0.0 };
        let entropy = if entropy.is_finite() { entropy } else { 0.0 };
        (variance, entropy)
    }

    /// Flat amplitudes.
    pub fn amplitudes(&self) -> [f64; TRIAD_COUNT] {
        let mut out = [0.0; TRIAD_COUNT];
        for (i, c) in self.cells.iter().enumerate() {
            out[i] = c.abs();
        }
        out
    }

    /// Top `n` dominant cells by amplitude (deterministic).
    pub fn top_structures(&self, n: usize) -> Vec<DominantNode> {
        let mut idxs: Vec<usize> = (0..TRIAD_COUNT).collect();
        idxs.sort_by(|&a, &b| {
            let aa = self.cells[a].abs();
            let bb = self.cells[b].abs();
            bb.partial_cmp(&aa)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        idxs.into_iter()
            .take(n.min(TRIAD_COUNT))
            .map(|idx| {
                let row = idx / FIELD_COLS;
                let col = idx % FIELD_COLS;
                DominantNode {
                    index: idx,
                    row,
                    col,
                    triad: TRIADS[idx],
                    amplitude: self.cells[idx].abs(),
                }
            })
            .collect()
    }
}

/// A dominant lattice node after evolution.
#[derive(Debug, Clone, PartialEq)]
pub struct DominantNode {
    /// Flat index.
    pub index: usize,
    /// Row coordinate.
    pub row: usize,
    /// Column coordinate.
    pub col: usize,
    /// Triad string at this cell.
    pub triad: &'static str,
    /// Amplitude.
    pub amplitude: f64,
}

/// Simulation parameters (defaults match the Python reference).
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationConfig {
    /// Evolution steps.
    pub steps: usize,
    /// α coupling.
    pub alpha: f64,
    /// β nonlinear coefficient.
    pub beta: f64,
    /// γ damping.
    pub gamma: f64,
    /// Perturbation strength at (0,0); `None` skips injection.
    pub perturb_strength: Option<f64>,
}

impl Default for SimulationConfig {
    fn default() -> Self {
        Self {
            steps: DEFAULT_STEPS,
            alpha: DEFAULT_ALPHA,
            beta: DEFAULT_BETA,
            gamma: DEFAULT_GAMMA,
            perturb_strength: Some(DEFAULT_PERTURB_STRENGTH),
        }
    }
}

/// Full simulation result (machine-readable numerical export).
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationResult {
    /// Final field.
    pub field: TriadField,
    /// Per-step amplitude variance.
    pub variance_history: Vec<f64>,
    /// Per-step Shannon entropy.
    pub entropy_history: Vec<f64>,
    /// Final variance.
    pub final_variance: f64,
    /// Final entropy.
    pub final_entropy: f64,
    /// Top ten dominant nodes.
    pub top_ten: Vec<DominantNode>,
}

impl SimulationResult {
    /// CSV export: `step,variance,entropy` plus top nodes.
    pub fn to_csv(&self) -> String {
        let mut s = String::from("step,variance,entropy\n");
        for (i, (v, e)) in self
            .variance_history
            .iter()
            .zip(self.entropy_history.iter())
            .enumerate()
        {
            s.push_str(&format!("{i},{v},{e}\n"));
        }
        s.push_str("\nrank,index,row,col,triad,amplitude\n");
        for (rank, node) in self.top_ten.iter().enumerate() {
            s.push_str(&format!(
                "{},{},{},{},{},{}\n",
                rank + 1,
                node.index,
                node.row,
                node.col,
                node.triad,
                node.amplitude
            ));
        }
        s
    }
}

/// Run the full pipeline: init → optional perturb → evolve → metrics.
pub fn run_simulation(cfg: &SimulationConfig) -> SimulationResult {
    let mut field = TriadField::init();
    if let Some(strength) = cfg.perturb_strength {
        field.inject(0, 0, strength);
    }
    let (variance_history, entropy_history) =
        field.evolve(cfg.steps, cfg.alpha, cfg.beta, cfg.gamma);
    let (final_variance, final_entropy) = field.observables();
    let top_ten = field.top_structures(10);
    SimulationResult {
        field,
        variance_history,
        entropy_history,
        final_variance,
        final_entropy,
        top_ten,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alphabet::{normalize_final, symbol_index};

    #[test]
    fn exactly_72_triads() {
        assert_eq!(TRIADS.len(), 72);
        assert_eq!(TRIAD_COUNT, 72);
        assert_eq!(FIELD_ROWS * FIELD_COLS, 72);
    }

    #[test]
    fn every_triad_three_valid_hebrew() {
        for t in &TRIADS {
            let chars: Vec<char> = t.chars().collect();
            assert_eq!(chars.len(), 3, "triad {t}");
            for c in chars {
                assert!(symbol_index(c).is_ok(), "invalid symbol {c:?} in triad {t}");
            }
        }
    }

    #[test]
    fn final_form_normalization_in_triads() {
        assert_eq!(normalize_final('ם'), 'מ');
        assert_eq!(normalize_final('ך'), 'כ');
        assert_eq!(text_gematria("םמנ"), text_gematria("ממנ"));
        assert_eq!(text_gematria("ךלנ"), text_gematria("כלנ"));
    }

    #[test]
    fn initial_amp_phase_match_equations() {
        let field = TriadField::init();
        for (idx, triad) in TRIADS.iter().enumerate() {
            let g = text_gematria(triad);
            let (amp, phase) = amplitude_phase_from_gematria(g);
            let cell = field.cells[idx];
            assert!((cell.abs() - amp).abs() < 1e-12, "amp mismatch at {idx} {triad}");
            let expected = Complex::from_polar(amp, phase);
            assert!((cell.re - expected.re).abs() < 1e-12);
            assert!((cell.im - expected.im).abs() < 1e-12);
        }
    }

    #[test]
    fn periodic_neighbors() {
        let field = TriadField::init();
        let avg = field.neighbor_average(0, 0);
        assert!(avg.re.is_finite() && avg.im.is_finite());
        let direct = (field.get(FIELD_ROWS - 1, 0)
            + field.get(1, 0)
            + field.get(0, FIELD_COLS - 1)
            + field.get(0, 1))
            .scale(0.25);
        assert!((avg.re - direct.re).abs() < 1e-12);
        assert!((avg.im - direct.im).abs() < 1e-12);
    }

    #[test]
    fn perturbation_only_target_node() {
        let a = TriadField::init();
        let mut b = TriadField::init();
        b.inject(0, 0, 3.0);
        for i in 0..TRIAD_COUNT {
            if i == 0 {
                assert!(b.cells[i].abs() > a.cells[i].abs());
            } else {
                assert_eq!(a.cells[i], b.cells[i]);
            }
        }
    }

    #[test]
    fn evolution_finite() {
        let mut field = TriadField::init();
        field.inject(0, 0, 3.0);
        let (vh, eh) = field.evolve(150, DEFAULT_ALPHA, DEFAULT_BETA, DEFAULT_GAMMA);
        for c in &field.cells {
            assert!(c.re.is_finite() && c.im.is_finite());
            assert!(c.abs().is_finite());
        }
        for v in &vh {
            assert!(v.is_finite());
        }
        for e in &eh {
            assert!(e.is_finite());
        }
    }

    #[test]
    fn dominant_ordering_deterministic() {
        let cfg = SimulationConfig {
            steps: 50,
            perturb_strength: Some(3.0),
            ..Default::default()
        };
        let r1 = run_simulation(&cfg);
        let r2 = run_simulation(&cfg);
        assert_eq!(r1.top_ten.len(), 10);
        for (a, b) in r1.top_ten.iter().zip(r2.top_ten.iter()) {
            assert_eq!(a.index, b.index);
            assert_eq!(a.triad, b.triad);
            assert!((a.amplitude - b.amplitude).abs() < 1e-12);
        }
        for w in r1.top_ten.windows(2) {
            assert!(w[0].amplitude >= w[1].amplitude - 1e-15);
        }
    }

    #[test]
    fn identical_runs_identical_outputs() {
        let cfg = SimulationConfig::default();
        let a = run_simulation(&cfg);
        let b = run_simulation(&cfg);
        assert_eq!(a.variance_history, b.variance_history);
        assert_eq!(a.entropy_history, b.entropy_history);
        assert_eq!(a.field.cells, b.field.cells);
        assert_eq!(a.to_csv(), b.to_csv());
    }

    #[test]
    fn default_params_match_reference() {
        assert!((DEFAULT_ALPHA - 0.22).abs() < 1e-15);
        assert!((DEFAULT_BETA - 0.03).abs() < 1e-15);
        assert!((DEFAULT_GAMMA - 0.08).abs() < 1e-15);
        assert_eq!(DEFAULT_STEPS, 120);
        assert!((DEFAULT_PERTURB_STRENGTH - 2.5).abs() < 1e-15);
    }
}
