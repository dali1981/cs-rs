use super::*;
use std::cell::RefCell;

fn d(v: i64) -> Decimal {
    Decimal::from(v)
}

#[test]
fn brackets_between_the_grid_points_and_converges_to_the_threshold() {
    let grid = [(d(1_000), false, 1), (d(100_000), true, 1)];
    let found = find_min_viable_equity(&grid, |eq| Ok(eq >= d(12_345))).unwrap();
    assert_eq!(found, Some(d(12_345)));
}

#[test]
fn probes_upward_when_no_grid_point_passes() {
    let probes = RefCell::new(Vec::new());
    let found = find_min_viable_equity(&[(d(1_000), false, 1)], |eq| {
        probes.borrow_mut().push(eq);
        Ok(eq >= d(3_000))
    })
    .unwrap();
    assert_eq!(found, Some(d(3_000)));
    assert_eq!(probes.borrow()[..2], [d(2_000), d(4_000)]);
}

#[test]
fn no_evaluated_trades_or_an_unreachable_threshold_give_none() {
    let none = find_min_viable_equity(&[(d(1_000), false, 0)], |_| Ok(true)).unwrap();
    assert_eq!(none, None);
    let unreachable = find_min_viable_equity(&[(d(1_000), false, 1)], |_| Ok(false)).unwrap();
    assert_eq!(unreachable, None);
}
