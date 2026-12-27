//! Pure geometry: axis bands, the swipe threshold, and integer square roots.

use super::*;

#[test]
fn swipe_classify_reads_axes_bands_and_none_below_threshold() {
    for (x0, y0, x1, y1, direction, px) in [
        (10, 100, 90, 100, SwipeDirection::Right, 80),
        (90, 100, 10, 100, SwipeDirection::Left, 80),
        (100, 200, 100, 120, SwipeDirection::Up, 80),
        (100, 120, 100, 200, SwipeDirection::Down, 80),
    ] {
        assert_eq!(swipe_classify(x0, y0, x1, y1), Some((direction, px)));
    }
    for (x0, y0, x1, y1, direction) in [
        (0, 0, 60, 60, SwipeDirection::DownRight),
        (0, 60, 60, 0, SwipeDirection::UpRight),
        (60, 0, 0, 60, SwipeDirection::DownLeft),
        (60, 60, 0, 0, SwipeDirection::UpLeft),
    ] {
        assert_eq!(swipe_classify(x0, y0, x1, y1), Some((direction, 84)));
    }
    let (direction, _) = swipe_classify(0, 0, 20, 60).unwrap();
    assert_eq!(direction, SwipeDirection::Down);
    let (direction, distance) = swipe_classify(10, 10, 80, 80).unwrap();
    assert_eq!(direction, SwipeDirection::DownRight);
    assert_eq!(distance, 98, "sqrt(70²+70²) floors to 98");
    assert_eq!(swipe_classify(0, 0, 50, 0), None);
    assert_eq!(swipe_classify(0, 0, 0, 59), None);
}

#[test]
fn swipe_threshold_straddles_slop_monotonically() {
    // On the 240-px-wide panel a quarter is 60 px: the threshold never
    // exceeds it so a deliberate flick always crosses.
    const QUARTER_PANEL: u16 = 240 / 4;
    const _: () = assert!(SWIPE_MIN_DISTANCE_PX <= QUARTER_PANEL);
    for (label, (x0, y0), (x_below, y_below), (x_at, y_at), (x_far, y_far), direction) in [
        (
            "right",
            (0, 100),
            (59, 100),
            (60, 100),
            (80, 100),
            SwipeDirection::Right,
        ),
        (
            "left",
            (80, 100),
            (21, 100),
            (20, 100),
            (0, 100),
            SwipeDirection::Left,
        ),
        (
            "down",
            (100, 0),
            (100, 59),
            (100, 60),
            (100, 80),
            SwipeDirection::Down,
        ),
        (
            "up",
            (100, 80),
            (100, 21),
            (100, 20),
            (100, 0),
            SwipeDirection::Up,
        ),
        (
            "down-right",
            (0, 0),
            (50, 32),
            (50, 34),
            (80, 80),
            SwipeDirection::DownRight,
        ),
        (
            "up-right",
            (0, 80),
            (50, 48),
            (50, 46),
            (80, 0),
            SwipeDirection::UpRight,
        ),
        (
            "down-left",
            (80, 0),
            (30, 32),
            (30, 34),
            (0, 80),
            SwipeDirection::DownLeft,
        ),
        (
            "up-left",
            (80, 80),
            (30, 48),
            (30, 46),
            (0, 0),
            SwipeDirection::UpLeft,
        ),
    ] {
        assert_eq!(
            swipe_classify(x0, y0, x_below, y_below),
            None,
            "{label}: 59 px of travel is still a tap"
        );
        let (dir, px) =
            swipe_classify(x0, y0, x_at, y_at).expect("{label}: 60 px crosses the slop threshold");
        assert_eq!(dir, direction);
        assert_eq!(px, 60);
        let (dir, px) = swipe_classify(x0, y0, x_far, y_far).unwrap();
        assert_eq!(dir, direction, "{label}: the far slide keeps its direction");
        assert!(px > 60, "{label}: travel keeps growing past the threshold");
    }
}

#[test]
fn direction_between_reads_axes_and_respects_the_deadband() {
    assert_eq!(
        direction_between(100, 200, 100, 120, MOVE_DEADBAND_PX),
        Some(SwipeDirection::Up)
    );
    assert_eq!(
        direction_between(100, 120, 100, 200, MOVE_DEADBAND_PX),
        Some(SwipeDirection::Down)
    );
    assert_eq!(
        direction_between(120, 100, 30, 100, MOVE_DEADBAND_PX),
        Some(SwipeDirection::Left)
    );
    assert_eq!(
        direction_between(30, 100, 90, 100, MOVE_DEADBAND_PX),
        Some(SwipeDirection::Right)
    );
    assert_eq!(
        direction_between(100, 100, 50, 150, MOVE_DEADBAND_PX),
        Some(SwipeDirection::DownLeft)
    );
    assert_eq!(
        direction_between(100, 150, 160, 60, MOVE_DEADBAND_PX),
        Some(SwipeDirection::UpRight)
    );
    assert_eq!(
        direction_between(10, 10, 80, 80, MOVE_DEADBAND_PX),
        Some(SwipeDirection::DownRight)
    );
    assert_eq!(direction_between(10, 10, 11, 10, MOVE_DEADBAND_PX), None);
    assert_eq!(direction_between(10, 10, 10, 11, MOVE_DEADBAND_PX), None);
    assert_eq!(direction_between(10, 10, 11, 11, MOVE_DEADBAND_PX), None);
}

#[test]
fn isqrt_u32_floors_perfect_and_imperfect_squares() {
    assert_eq!(isqrt_u32(0), 0);
    assert_eq!(isqrt_u32(1), 1);
    assert_eq!(isqrt_u32(4), 2);
    assert_eq!(isqrt_u32(65536), 256);
    assert_eq!(isqrt_u32(9800), 98);
    assert_eq!(isqrt_u32(u32::MAX), 65535);
}
