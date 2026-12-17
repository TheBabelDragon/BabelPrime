//! GF(2) linear algebra for quadratic sieve dependency finding.
//!
//! Dense bit-matrix representation with Gaussian elimination over GF(2).
//! Column count is bounded to keep memory and time predictable.

use thiserror::Error;

/// Hard ceiling on matrix width (factor-base size + 1 for the sign bit).
pub const MAX_COLUMNS: usize = 4096;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LinAlgError {
    #[error("column count exceeds MAX_COLUMNS ({MAX_COLUMNS})")]
    ColumnLimit,
    #[error("row width mismatch")]
    WidthMismatch,
}

/// A single row of bits packed into u64 words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitRow {
    words: Vec<u64>,
    ncols: usize,
}

impl BitRow {
    pub fn new(ncols: usize) -> Result<Self, LinAlgError> {
        if ncols > MAX_COLUMNS {
            return Err(LinAlgError::ColumnLimit);
        }
        let nwords = ncols.div_ceil(64);
        Ok(Self { words: vec![0u64; nwords], ncols })
    }

    pub fn ncols(&self) -> usize {
        self.ncols
    }

    pub fn set(&mut self, col: usize) {
        debug_assert!(col < self.ncols);
        self.words[col / 64] |= 1u64 << (col % 64);
    }

    pub fn get(&self, col: usize) -> bool {
        debug_assert!(col < self.ncols);
        (self.words[col / 64] >> (col % 64)) & 1 == 1
    }

    pub fn xor_with(&mut self, other: &Self) {
        debug_assert_eq!(self.ncols, other.ncols);
        for (a, b) in self.words.iter_mut().zip(other.words.iter()) {
            *a ^= *b;
        }
    }

    pub fn is_zero(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }
}

/// Dense GF(2) matrix stored as a list of BitRows.
#[derive(Debug, Clone)]
pub struct Gf2Matrix {
    rows: Vec<BitRow>,
    ncols: usize,
}

impl Gf2Matrix {
    pub fn new(ncols: usize) -> Result<Self, LinAlgError> {
        if ncols > MAX_COLUMNS {
            return Err(LinAlgError::ColumnLimit);
        }
        Ok(Self { rows: Vec::new(), ncols })
    }

    pub fn ncols(&self) -> usize {
        self.ncols
    }

    pub fn nrows(&self) -> usize {
        self.rows.len()
    }

    pub fn push_row(&mut self, row: BitRow) -> Result<(), LinAlgError> {
        if row.ncols() != self.ncols {
            return Err(LinAlgError::WidthMismatch);
        }
        self.rows.push(row);
        Ok(())
    }

    /// Find up to `max_deps` linear dependencies among the rows.
    ///
    /// Returns a list of dependency vectors; each vector lists the indices of
    /// rows that sum (XOR) to the zero vector over GF(2).
    pub fn find_dependencies(&self, max_deps: usize) -> Vec<Vec<usize>> {
        if self.rows.is_empty() || max_deps == 0 {
            return Vec::new();
        }
        let nrows = self.rows.len();
        let ncols = self.ncols;

        // Augment each row with an identity block tracking original indices.
        let aug_cols = ncols + nrows;
        let mut work: Vec<BitRow> = Vec::with_capacity(nrows);
        for (i, row) in self.rows.iter().enumerate() {
            let mut r = BitRow::new(aug_cols).expect("aug within limit");
            for c in 0..ncols {
                if row.get(c) {
                    r.set(c);
                }
            }
            r.set(ncols + i);
            work.push(r);
        }

        // Gaussian elimination to row-echelon form.
        let mut pivot_row = 0usize;
        for col in 0..ncols {
            if pivot_row >= nrows {
                break;
            }
            // Find pivot.
            let mut found = None;
            for r in pivot_row..nrows {
                if work[r].get(col) {
                    found = Some(r);
                    break;
                }
            }
            let Some(pr) = found else {
                continue;
            };
            work.swap(pivot_row, pr);
            // Eliminate.
            for r in 0..nrows {
                if r != pivot_row && work[r].get(col) {
                    // split borrow
                    let (left, right) = if r < pivot_row {
                        let (a, b) = work.split_at_mut(pivot_row);
                        (&mut a[r], &b[0])
                    } else {
                        let (a, b) = work.split_at_mut(r);
                        (&mut b[0], &a[pivot_row])
                    };
                    // Actually need xor of pivot into r; redo simply:
                    let _ = (left, right);
                }
            }
            // Simpler elimination with clone to avoid borrow issues.
            let pivot_clone = work[pivot_row].clone();
            for r in 0..nrows {
                if r != pivot_row && work[r].get(col) {
                    work[r].xor_with(&pivot_clone);
                }
            }
            pivot_row += 1;
        }

        // Zero rows in the data part correspond to dependencies.
        let mut deps = Vec::new();
        for row in &work {
            let data_zero = (0..ncols).all(|c| !row.get(c));
            if data_zero {
                let mut dep = Vec::new();
                for i in 0..nrows {
                    if row.get(ncols + i) {
                        dep.push(i);
                    }
                }
                if !dep.is_empty() {
                    deps.push(dep);
                    if deps.len() >= max_deps {
                        break;
                    }
                }
            }
        }
        deps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_dependency() {
        // Two identical rows => dependency {0,1}
        let mut m = Gf2Matrix::new(3).unwrap();
        let mut r0 = BitRow::new(3).unwrap();
        r0.set(0);
        r0.set(2);
        let r1 = r0.clone();
        m.push_row(r0).unwrap();
        m.push_row(r1).unwrap();
        let deps = m.find_dependencies(4);
        assert!(!deps.is_empty());
        assert_eq!(deps[0].len(), 2);
    }

    #[test]
    fn column_limit() {
        assert!(BitRow::new(MAX_COLUMNS + 1).is_err());
        assert!(Gf2Matrix::new(MAX_COLUMNS + 1).is_err());
    }
}
