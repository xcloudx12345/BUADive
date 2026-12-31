//! Physical-pixel geometry for movable notches, including displays with negative origins.
pub(super) type Bounds = (i32, i32, i32, i32);

pub(super) fn intersects(a: Bounds, b: Bounds) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

pub(super) fn clamp_origin(work: Bounds, size: (i32, i32), origin: (i32, i32)) -> (i32, i32) {
    (origin.0.clamp(work.0, (work.2 - size.0).max(work.0)),
     origin.1.clamp(work.1, (work.3 - size.1).max(work.1)))
}

/// Keep the current position unless it overlaps. Prefer the closest clear position.
/// None means the target covers every available position; temporarily hide the overlay.
pub(super) fn avoid_origin(work: Bounds, size: (i32, i32), origin: (i32, i32), target: Bounds) -> Option<(i32, i32)> {
    let origin = clamp_origin(work, size, origin);
    let target = (target.0.saturating_sub(12), target.1.saturating_sub(12),
                  target.2.saturating_add(12), target.3.saturating_add(12));
    let clear = |p: (i32, i32)| !intersects((p.0, p.1, p.0 + size.0, p.1 + size.1), target);
    if clear(origin) { return Some(origin); }
    [
        (origin.0, target.1.saturating_sub(size.1)), (origin.0, target.3),
        (target.0.saturating_sub(size.0), origin.1), (target.2, origin.1),
        (work.0, work.1), (work.2 - size.0, work.1),
        (work.0, work.3 - size.1), (work.2 - size.0, work.3 - size.1),
    ].into_iter().map(|p| clamp_origin(work, size, p)).filter(|p| clear(*p))
        .min_by_key(|p| {
            let dx = i64::from(p.0) - i64::from(origin.0);
            let dy = i64::from(p.1) - i64::from(origin.1);
            dx * dx + dy * dy
        })
}

#[test]
fn avoids_targets_without_jitter_and_handles_negative_displays() {
    let work = (-1920, -1080, 0, -40);
    let size = (342, 46);
    let start = (-1100, -1070);
    let target = (-1050, -1080, -950, -1020);
    let moved = avoid_origin(work, size, start, target).unwrap();
    assert_ne!(moved, start);
    assert_eq!(avoid_origin(work, size, moved, target), Some(moved));
    assert!(!intersects((moved.0, moved.1, moved.0 + size.0, moved.1 + size.1), target));
    assert_eq!(avoid_origin(work, size, start, work), None);
    assert_eq!(clamp_origin(work, size, (3000, 3000)), (-342, -86));
}

#[test]
fn expanding_a_pinned_panel_stays_inside_the_work_area() {
    assert_eq!(clamp_origin((100, 100, 900, 700), (492, 400), (650, 650)), (408, 300));
    assert_eq!(clamp_origin((100, 100, 300, 200), (492, 400), (650, 650)), (100, 100));
}
