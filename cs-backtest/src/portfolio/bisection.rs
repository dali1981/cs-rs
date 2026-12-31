//! Minimum viable equity search over a caller-supplied pass predicate.

use rust_decimal::Decimal;

use super::error::PortfolioError;

pub(super) const MAX_BISECTION_EQUITY: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);

pub(super) fn find_min_viable_equity(
    grid_outcomes: &[(Decimal, bool, usize)],
    passes_at: impl Fn(Decimal) -> Result<bool, PortfolioError>,
) -> Result<Option<Decimal>, PortfolioError> {
    if grid_outcomes.iter().all(|(_, _, eval)| *eval == 0) {
        return Ok(None);
    }

    let last_failing = grid_outcomes
        .iter()
        .rev()
        .find(|(_, passes, _)| !*passes)
        .map(|(eq, _, _)| *eq);
    let first_passing = grid_outcomes
        .iter()
        .find(|(_, passes, _)| *passes)
        .map(|(eq, _, _)| *eq);

    let (mut lo, mut hi) = match (last_failing, first_passing) {
        // Every tested equity passed; check whether $1,000 already passes.
        (None, Some(h)) => {
            let floor = Decimal::from(1000).min(h);
            if passes_at(floor)? {
                return Ok(Some(floor));
            }
            (floor, h)
        }
        // Standard bracket: highest failure strictly below a higher passing point.
        (Some(f), Some(p)) if f < p => (f, p),
        // Non-monotonic grid (a higher equity failed after a lower equity passed):
        // find a passing grid point above `f`, or probe upward above `f`.
        (Some(f), Some(_)) => {
            if let Some((next_p, _, _)) = grid_outcomes
                .iter()
                .find(|(eq, passes, _)| *eq > f && *passes)
            {
                (f, *next_p)
            } else {
                let Some(found) = probe_upward(f, &passes_at)? else {
                    return Ok(None);
                };
                found
            }
        }
        // Nothing on the grid passed: probe upward from the highest failing equity.
        (Some(f), None) => {
            let Some(found) = probe_upward(f, &passes_at)? else {
                return Ok(None);
            };
            found
        }
        (None, None) => return Ok(None),
    };

    if hi <= lo {
        return Ok(Some(hi));
    }

    for _ in 0..24 {
        if hi - lo <= Decimal::ONE {
            break;
        }
        let mid = ((lo + hi) / Decimal::from(2)).round();
        if mid <= lo || mid >= hi {
            break;
        }
        if passes_at(mid)? {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(Some(hi))
}

fn probe_upward<F>(
    start_failing: Decimal,
    passes_at: &F,
) -> Result<Option<(Decimal, Decimal)>, PortfolioError>
where
    F: Fn(Decimal) -> Result<bool, PortfolioError>,
{
    let mut lo = start_failing;
    let mut probe = lo * Decimal::from(2);
    while probe <= MAX_BISECTION_EQUITY {
        if passes_at(probe)? {
            return Ok(Some((lo, probe)));
        }
        lo = probe;
        probe *= Decimal::from(2);
    }
    Ok(None)
}

#[cfg(test)]
#[path = "bisection_tests.rs"]
mod tests;
