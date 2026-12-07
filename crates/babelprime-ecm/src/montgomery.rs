//! Montgomery projective (X:Z) arithmetic for ECM.
use num_bigint::BigUint;
use num_traits::Zero;

use crate::EcmOutcome;

#[derive(Debug, Clone)]
pub(crate) struct Point {
    pub x: BigUint,
    pub z: BigUint,
}

impl Point {
    pub fn infinity() -> Self {
        Self {
            x: BigUint::zero(),
            z: BigUint::zero(),
        }
    }
    pub fn is_infinity(&self) -> bool {
        self.z.is_zero()
    }
}

pub(crate) fn mod_add(a: &BigUint, b: &BigUint, n: &BigUint) -> BigUint {
    (a + b) % n
}

pub(crate) fn mod_sub(a: &BigUint, b: &BigUint, n: &BigUint) -> BigUint {
    if a >= b {
        (a - b) % n
    } else {
        (n - ((b - a) % n)) % n
    }
}

pub(crate) struct MontCurve<'a> {
    pub n: &'a BigUint,
    pub a24: BigUint,
}

impl<'a> MontCurve<'a> {
    pub fn double(&self, p: &Point, ops: &mut u64) -> Point {
        if p.is_infinity() {
            return Point::infinity();
        }
        let xpz = mod_add(&p.x, &p.z, self.n);
        let xmz = mod_sub(&p.x, &p.z, self.n);
        let xpz2 = (&xpz * &xpz) % self.n;
        let xmz2 = (&xmz * &xmz) % self.n;
        let four_xz = mod_sub(&xpz2, &xmz2, self.n);
        let x2 = (&xpz2 * &xmz2) % self.n;
        let t = {
            let diff = mod_sub(&xpz2, &xmz2, self.n);
            let ad = (&self.a24 * &diff) % self.n;
            mod_add(&xmz2, &ad, self.n)
        };
        let z2 = (&four_xz * &t) % self.n;
        *ops += 8;
        Point { x: x2, z: z2 }
    }

    pub fn add(&self, p: &Point, q: &Point, pmq: &Point, ops: &mut u64) -> Point {
        if p.is_infinity() {
            return q.clone();
        }
        if q.is_infinity() {
            return p.clone();
        }
        let u = (&mod_sub(&p.x, &p.z, self.n) * &mod_add(&q.x, &q.z, self.n)) % self.n;
        let v = (&mod_add(&p.x, &p.z, self.n) * &mod_sub(&q.x, &q.z, self.n)) % self.n;
        let upv2 = {
            let t = mod_add(&u, &v, self.n);
            (&t * &t) % self.n
        };
        let umv2 = {
            let t = mod_sub(&u, &v, self.n);
            (&t * &t) % self.n
        };
        *ops += 8;
        Point {
            x: (&pmq.z * &upv2) % self.n,
            z: (&pmq.x * &umv2) % self.n,
        }
    }

    #[allow(dead_code)]
    pub fn scalar_mul(&self, p: &Point, k: &BigUint, ops: &mut u64) -> Point {
        if k.is_zero() || p.is_infinity() {
            return Point::infinity();
        }
        let mut r0 = Point::infinity();
        let mut r1 = p.clone();
        for i in (0..k.bits()).rev() {
            if k.bit(i) {
                r0 = self.add(&r0, &r1, p, ops);
                r1 = self.double(&r1, ops);
            } else {
                r1 = self.add(&r0, &r1, p, ops);
                r0 = self.double(&r0, ops);
            }
        }
        r0
    }

    /// Interruptible, resumable scalar mul.
    ///
    /// On interrupt returns `Err((outcome, next_bit, r0, r1))` where `next_bit`
    /// is the next MSB-first bit index still to process (no bit is skipped or
    /// replayed on resume when the same state is restored).
    #[allow(clippy::result_large_err)]
    pub fn scalar_mul_interruptible(
        &self,
        p: &Point,
        k: &BigUint,
        ops: &mut u64,
        check: &dyn Fn(u64) -> Option<EcmOutcome>,
        resume: Option<(i64, Point, Point)>,
    ) -> Result<Point, (EcmOutcome, i64, Point, Point)> {
        if k.is_zero() || p.is_infinity() {
            return Ok(Point::infinity());
        }
        let bits = k.bits() as i64;
        let (mut next_bit, mut r0, mut r1) = if let Some((nb, a, b)) = resume {
            (nb, a, b)
        } else {
            (bits - 1, Point::infinity(), p.clone())
        };
        if next_bit >= bits {
            next_bit = bits - 1;
            r0 = Point::infinity();
            r1 = p.clone();
        }
        while next_bit >= 0 {
            if let Some(out) = check(*ops) {
                return Err((out, next_bit, r0, r1));
            }
            let i = next_bit as u64;
            if k.bit(i) {
                r0 = self.add(&r0, &r1, p, ops);
                r1 = self.double(&r1, ops);
            } else {
                r1 = self.add(&r0, &r1, p, ops);
                r0 = self.double(&r0, ops);
            }
            next_bit -= 1;
        }
        Ok(r0)
    }
}
