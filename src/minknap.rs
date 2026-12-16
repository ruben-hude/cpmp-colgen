//! Fournit une interface sûre au solveur de sac à dos MINKNAP écrit en C.

use std::ffi::{c_int, c_long, c_void};

unsafe extern "C" {
    fn minknap_prepare(maxn: c_int) -> *mut c_void;
    fn minknap_free(data: *mut c_void);
    fn minknap(
        data: *mut c_void,
        n: c_int,
        profits: *mut c_int,
        weights: *mut c_int,
        selected: *mut c_int,
        capacity: c_int,
    ) -> c_long;
}

/// Résout un problème de sac à dos 0-1 avec des profits, poids et capacité entiers.
///
/// Retourne le profit maximal et un booléen par objet indiquant sa sélection.
pub fn solve(
    profits: &[c_int],
    weights: &[c_int],
    capacity: c_int,
) -> Result<(c_long, Vec<bool>), &'static str> {
    if profits.len() != weights.len() {
        return Err("profits and weights must have the same length");
    }
    if capacity < 0 || profits.iter().any(|&p| p <= 0) || weights.iter().any(|&w| w <= 0) {
        return Err("capacity must be nonnegative; profits and weights must be positive");
    }
    if profits.is_empty() {
        return Ok((0, Vec::new()));
    }
    if capacity == 0 {
        return Ok((0, vec![false; profits.len()]));
    }

    let n = c_int::try_from(profits.len()).map_err(|_| "too many items")?;
    let total_profit = profits
        .iter()
        .try_fold(0 as c_long, |sum, &p| sum.checked_add(c_long::from(p)))
        .ok_or("profit sum overflows C long")?;
    let total_weight = weights
        .iter()
        .try_fold(0 as c_long, |sum, &w| sum.checked_add(c_long::from(w)))
        .ok_or("weight sum overflows C long")?;
    if total_weight <= c_long::from(capacity) {
        return Ok((total_profit, vec![true; profits.len()]));
    }

    let mut p = profits.to_vec();
    let mut w = weights.to_vec();
    let mut x = vec![0 as c_int; profits.len()];

    let data = unsafe { minknap_prepare(n) };
    if data.is_null() {
        return Err("minknap allocation failed");
    }

    let value = unsafe {
        minknap(
            data,
            n,
            p.as_mut_ptr(),
            w.as_mut_ptr(),
            x.as_mut_ptr(),
            capacity,
        )
    };
    unsafe { minknap_free(data) };

    Ok((value, x.into_iter().map(|item| item != 0).collect()))
}

#[cfg(test)]
mod tests {
    use super::solve;

    #[test]
    fn solves_small_knapsack() {
        let (profit, selected) = solve(&[13, 10, 7], &[8, 6, 4], 10).unwrap();
        assert_eq!(profit, 17);
        assert_eq!(selected, [false, true, true]);
    }

    #[test]
    fn selects_every_item_when_capacity_is_sufficient() {
        let (profit, selected) = solve(&[13, 10], &[8, 6], 14).unwrap();
        assert_eq!(profit, 23);
        assert_eq!(selected, [true, true]);
    }
}
