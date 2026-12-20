//! Checked fixed point helpers. Every operation panics on overflow instead of
//! wrapping, and the caller chooses the rounding direction.

use soroban_sdk::Env;

/// `a * b / c`, rounded down. Panics on overflow or a zero divisor.
pub fn mul_div_floor(_env: &Env, a: i128, b: i128, c: i128) -> i128 {
    if c == 0 {
        panic!("division by zero");
    }
    let p = a.checked_mul(b).expect("overflow");
    let q = p / c;
    // Rust division truncates toward zero; move negative results down.
    if (p % c != 0) && ((p < 0) != (c < 0)) {
        q - 1
    } else {
        q
    }
}

/// `a * b / c`, rounded up. Panics on overflow or a zero divisor.
pub fn mul_div_ceil(_env: &Env, a: i128, b: i128, c: i128) -> i128 {
    if c == 0 {
        panic!("division by zero");
    }
    let p = a.checked_mul(b).expect("overflow");
    let q = p / c;
    if (p % c != 0) && ((p < 0) == (c < 0)) {
        q + 1
    } else {
        q
    }
}

/// Move a stored reading `before` toward `cur` by at most `max_bps` of
/// `before` per step, up or down. A sudden drop keeps showing against the
/// stored value for several steps, and a sudden rise (money parked for one
/// update, then pulled) cannot lift the stored value enough to make its own
/// removal look like a drain. A first reading (`before` <= 0) is taken as is.
pub fn step_toward(env: &Env, before: i128, cur: i128, max_bps: u32) -> i128 {
    if before <= 0 {
        return cur;
    }
    let step = mul_div_floor(env, before, max_bps as i128, 10_000);
    cur.clamp(before - step, before.checked_add(step).expect("overflow"))
}

/// Absolute distance between `a` and `b` in basis points of `reference`.
pub fn dev_bps(env: &Env, a: i128, reference: i128) -> i128 {
    if reference <= 0 {
        return i128::MAX;
    }
    let diff = a
        .checked_sub(reference)
        .expect("overflow")
        .checked_abs()
        .expect("overflow");
    mul_div_floor(env, diff, crate::BPS, reference)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn rounding() {
        let e = Env::default();
        assert_eq!(mul_div_floor(&e, 10, 1, 3), 3);
        assert_eq!(mul_div_ceil(&e, 10, 1, 3), 4);
        assert_eq!(mul_div_floor(&e, -10, 1, 3), -4);
        assert_eq!(mul_div_ceil(&e, -10, 1, 3), -3);
        assert_eq!(mul_div_floor(&e, 9, 1, 3), 3);
        assert_eq!(mul_div_ceil(&e, 9, 1, 3), 3);
    }

    #[test]
    fn deviation() {
        let e = Env::default();
        assert_eq!(dev_bps(&e, 110, 100), 1000);
        assert_eq!(dev_bps(&e, 90, 100), 1000);
        assert_eq!(dev_bps(&e, 1, 0), i128::MAX);
    }

    #[test]
    fn step_toward_limits_rises_and_falls() {
        let env = Env::default();
        assert_eq!(step_toward(&env, 1_000, 1_200, 750), 1_075);
        assert_eq!(step_toward(&env, 1_000, 1_050, 750), 1_050);
        assert_eq!(step_toward(&env, 1_000, 960, 750), 960);
        assert_eq!(step_toward(&env, 1_000, 100, 750), 925);
        assert_eq!(step_toward(&env, 0, 50, 750), 50);
    }

    #[test]
    #[should_panic(expected = "overflow")]
    fn overflow_panics() {
        let e = Env::default();
        mul_div_floor(&e, i128::MAX, 2, 1);
    }
}
