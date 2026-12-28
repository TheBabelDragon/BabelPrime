//! Sparse / packed GF(2) linear algebra for relation matrices.
//! Independent of QS polynomial or factor-base logic (reusable by GNFS).

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LinAlgError {
    #[error("matrix dimension mismatch")]
    DimensionMismatch,
    #[error("row index out of bounds")]
    RowOutOfBounds,
    #[error("column count exceeds hard limit")]
    ColumnLimit,
    #[error("row count exceeds hard limit")]
    RowLimit,
}

pub const MAX_COLUMNS: usize = 65_536;
pub const MAX_ROWS: usize = 262_144;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitRow {
    words: Vec<u64>,
    ncols: usize,
}

impl BitRow {
    pub fn zeros(ncols: usize) -> Result<Self, LinAlgError> {
        if ncols > MAX_COLUMNS {
            return Err(LinAlgError::ColumnLimit);
        }
        let nwords = ncols.div_ceil(64);
        Ok(Self {
            words: vec![0u64; nwords],
            ncols,
        })
    }

    pub fn ncols(&self) -> usize {
        self.ncols
    }

    pub fn set(&mut self, col: usize) {
        if col >= self.ncols {
            return;
        }
        self.words[col / 64] |= 1u64 << (col % 64);
    }

    pub fn get(&self, col: usize) -> bool {
        if col >= self.ncols {
            return false;
        }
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

    pub fn first_one(&self) -> Option<usize> {
        for (i, &w) in self.words.iter().enumerate() {
            if w != 0 {
                return Some(i * 64 + w.trailing_zeros() as usize);
            }
        }
        None
    }
}

#[derive(Clone, Debug)]
pub struct Gf2Matrix {
    rows: Vec<BitRow>,
    ncols: usize,
}

impl Gf2Matrix {
    pub fn new(ncols: usize) -> Result<Self, LinAlgError> {
        if ncols > MAX_COLUMNS {
            return Err(LinAlgError::ColumnLimit);
        }
        Ok(Self {
            rows: Vec::new(),
            ncols,
        })
    }

    pub fn ncols(&self) -> usize {
        self.ncols
    }

    pub fn nrows(&self) -> usize {
        self.rows.len()
    }

    pub fn push_row(&mut self, row: BitRow) -> Result<(), LinAlgError> {
        if row.ncols != self.ncols {
            return Err(LinAlgError::DimensionMismatch);
        }
        if self.rows.len() >= MAX_ROWS {
            return Err(LinAlgError::RowLimit);
        }
        self.rows.push(row);
        Ok(())
    }

    pub fn row(&self, i: usize) -> Result<&BitRow, LinAlgError> {
        self.rows.get(i).ok_or(LinAlgError::RowOutOfBounds)
    }

    pub fn find_dependencies(&self, max_deps: usize) -> Result<Vec<Vec<usize>>, LinAlgError> {
        // Explicit contract: zero dependency limit or empty matrix yields no deps.
        if max_deps == 0 || self.rows.is_empty() {
            return Ok(Vec::new());
        }
        let n = self.rows.len();
        let m = self.ncols;
        let aug_cols = m + n;
        if aug_cols > MAX_COLUMNS {
            return Err(LinAlgError::ColumnLimit);
        }
        let mut work: Vec<BitRow> = Vec::with_capacity(n);
        for (i, src) in self.rows.iter().enumerate() {
            let mut r = BitRow::zeros(aug_cols)?;
            for c in 0..m {
                if src.get(c) {
                    r.set(c);
                }
            }
            r.set(m + i);
            work.push(r);
        }

        let mut pivot_row_for_col: Vec<Option<usize>> = vec![None; m];
        let mut row_used = vec![false; n];

        for (col, pivot_slot) in pivot_row_for_col.iter_mut().enumerate().take(m) {
            let mut piv = None;
            for (r, used) in row_used.iter().enumerate() {
                if !*used && work[r].get(col) {
                    piv = Some(r);
                    break;
                }
            }
            let Some(pr) = piv else {
                continue;
            };
            row_used[pr] = true;
            *pivot_slot = Some(pr);
            let piv_row = work[pr].clone();
            for (r, row) in work.iter_mut().enumerate() {
                if r != pr && row.get(col) {
                    row.xor_with(&piv_row);
                }
            }
        }

        let mut deps = Vec::new();
        for (r, used) in row_used.iter().enumerate() {
            if *used {
                continue;
            }
            let mut left_zero = true;
            for c in 0..m {
                if work[r].get(c) {
                    left_zero = false;
                    break;
                }
            }
            if !left_zero {
                continue;
            }
            let mut idxs = Vec::new();
            for i in 0..n {
                if work[r].get(m + i) {
                    idxs.push(i);
                }
            }
            if !idxs.is_empty() {
                deps.push(idxs);
                if deps.len() >= max_deps {
                    break;
                }
            }
        }
        Ok(deps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_deps_valid(m: &Gf2Matrix, deps: &[Vec<usize>]) {
        for d in deps {
            assert!(!d.is_empty(), "empty dependency set");
            let mut acc = BitRow::zeros(m.ncols()).unwrap();
            for &i in d {
                acc.xor_with(m.row(i).unwrap());
            }
            assert!(acc.is_zero(), "dependency {d:?} does not XOR to zero over original rows");
        }
    }

    #[test]
    fn simple_dependency() {
        let mut m = Gf2Matrix::new(3).unwrap();
        let mut r0 = BitRow::zeros(3).unwrap();
        r0.set(0);
        r0.set(2);
        let r1 = r0.clone();
        m.push_row(r0).unwrap();
        m.push_row(r1).unwrap();
        let deps = m.find_dependencies(4).unwrap();
        assert!(!deps.is_empty());
        assert_deps_valid(&m, &deps);
    }

    #[test]
    fn independent_rows_no_dep() {
        let mut m = Gf2Matrix::new(2).unwrap();
        let mut r0 = BitRow::zeros(2).unwrap();
        r0.set(0);
        let mut r1 = BitRow::zeros(2).unwrap();
        r1.set(1);
        m.push_row(r0).unwrap();
        m.push_row(r1).unwrap();
        let deps = m.find_dependencies(4).unwrap();
        assert!(deps.is_empty());
    }

    #[test]
    fn max_deps_zero_returns_empty() {
        let mut m = Gf2Matrix::new(2).unwrap();
        let mut r0 = BitRow::zeros(2).unwrap();
        r0.set(0);
        let r1 = r0.clone();
        m.push_row(r0).unwrap();
        m.push_row(r1).unwrap();
        let deps = m.find_dependencies(0).unwrap();
        assert!(deps.is_empty());
    }

    #[test]
    fn empty_matrix_returns_empty() {
        let m = Gf2Matrix::new(3).unwrap();
        assert_eq!(m.nrows(), 0);
        let deps = m.find_dependencies(4).unwrap();
        assert!(deps.is_empty());
    }

    #[test]
    fn dimension_mismatch_on_push() {
        let mut m = Gf2Matrix::new(3).unwrap();
        let row = BitRow::zeros(2).unwrap();
        assert_eq!(m.push_row(row), Err(LinAlgError::DimensionMismatch));
    }

    #[test]
    fn column_limit_on_new() {
        assert!(matches!(Gf2Matrix::new(MAX_COLUMNS + 1), Err(LinAlgError::ColumnLimit)));
        assert_eq!(BitRow::zeros(MAX_COLUMNS + 1), Err(LinAlgError::ColumnLimit));
    }

    #[test]
    fn row_out_of_bounds() {
        let m = Gf2Matrix::new(2).unwrap();
        assert_eq!(m.row(0), Err(LinAlgError::RowOutOfBounds));
    }

    #[test]
    fn duplicate_rows_yield_dependency() {
        let mut m = Gf2Matrix::new(4).unwrap();
        let mut r = BitRow::zeros(4).unwrap();
        r.set(1);
        r.set(3);
        m.push_row(r.clone()).unwrap();
        m.push_row(r).unwrap();
        let deps = m.find_dependencies(8).unwrap();
        assert!(!deps.is_empty());
        assert_deps_valid(&m, &deps);
    }

    #[test]
    fn rank_deficient_three_rows() {
        // r2 = r0 XOR r1
        let mut m = Gf2Matrix::new(3).unwrap();
        let mut r0 = BitRow::zeros(3).unwrap();
        r0.set(0);
        r0.set(1);
        let mut r1 = BitRow::zeros(3).unwrap();
        r1.set(1);
        r1.set(2);
        let mut r2 = BitRow::zeros(3).unwrap();
        r2.xor_with(&r0);
        r2.xor_with(&r1);
        m.push_row(r0).unwrap();
        m.push_row(r1).unwrap();
        m.push_row(r2).unwrap();
        let deps = m.find_dependencies(8).unwrap();
        assert!(!deps.is_empty());
        assert_deps_valid(&m, &deps);
    }

    #[test]
    fn dependent_rows_verified() {
        let mut m = Gf2Matrix::new(3).unwrap();
        let mut a = BitRow::zeros(3).unwrap();
        a.set(0);
        let mut b = BitRow::zeros(3).unwrap();
        b.set(1);
        let mut c = BitRow::zeros(3).unwrap();
        c.set(0);
        c.set(1);
        m.push_row(a).unwrap();
        m.push_row(b).unwrap();
        m.push_row(c).unwrap();
        let deps = m.find_dependencies(4).unwrap();
        assert!(!deps.is_empty());
        assert_deps_valid(&m, &deps);
    }
}
