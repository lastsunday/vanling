use super::*;
use crate::shared::model::ScrollBarMode;
use iot_core::ui::{BoxConstraints, PX, PaintScreen, Rect, ScrollId, ScrollInfo, Style, Ui};

const AREA: ScrollId = ScrollId::new(1);

/// One region, 40 px tall over `content` px of run, measured the way a page measures.
fn state(content: i16, config: ScrollConfig) -> ScrollState<1> {
    let mut ui = Ui::headless(100, 40, PaintScreen::default());
    ui.scroll(Style::new().height(40).scroll_area(AREA), |ui| {
        ui.node(Style::new().height(content));
    });
    ui.layout(BoxConstraints::tight(100 * PX, 40 * PX));
    let mut state = ScrollState::default();
    state.measure(&ui, [AREA], config);
    state
}

fn settle(state: &mut ScrollState<1>) -> i16 {
    for _ in 0..1_000 {
        if !state.moving() {
            return state.areas()[0].offset;
        }
        state.tick(20);
    }
    panic!("the scroll never came to rest");
}

#[test]
fn a_swipe_speed_is_its_average_over_the_whole_gesture() {
    assert_eq!(fling_speed(120, 100), 1200);
    assert_eq!(fling_speed(0, 100), 0);
    assert_eq!(fling_speed(10, 0), 0);
    assert_eq!(
        fling_speed(2_000, 100),
        FLING_MAX_PX_S,
        "a fast flick is capped"
    );
}

#[test]
fn a_fling_glides_for_a_share_of_its_release_speed() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, STEP_LINES, 1_600);
    assert_eq!(state.areas()[0].offset, 36, "the swipe steps first");
    let rest = settle(&mut state);
    let glide = i32::from(rest - 36);
    assert!(
        (220..=290).contains(&glide),
        "a 1600 px/s fling travelled {glide} px"
    );
}

#[test]
fn a_downward_swipe_at_the_top_comes_home_to_the_top() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, -STEP_LINES, 1_600);
    assert_eq!(state.velocity[0], -1_600, "the fling follows the swipe");
    assert_eq!(settle(&mut state), 0);
}

#[test]
fn a_downward_swipe_below_the_top_moves_up() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, STEP_LINES, 0);
    let before = state.areas()[0].offset;
    state.scroll(0, -STEP_LINES, 1_600);
    assert_eq!(state.areas()[0].offset, before - 36);
    assert_eq!(state.velocity[0], -1_600);
    assert_eq!(settle(&mut state), 0);
}

#[test]
fn a_drag_follows_the_finger_and_damps_past_the_edge() {
    let mut state = state(100, ScrollConfig::default());
    state.drag(0, 30);
    assert_eq!(state.areas()[0].offset, 30);
    state.drag(0, 100);
    assert_eq!(
        state.areas()[0].offset,
        70,
        "the edge gives a quarter viewport"
    );
    state.drag(0, 100);
    assert_eq!(state.areas()[0].offset, 70, "it never passes the limit");
    state.drag(0, -100);
    assert_eq!(state.areas()[0].offset, -10, "the other edge gives too");
}

#[test]
fn a_held_region_does_not_spring_until_the_finger_lifts() {
    let mut state = state(100, ScrollConfig::default());
    state.drag(0, 100);
    state.tick(20);
    assert_eq!(state.areas()[0].offset, 70);
    assert!(!state.moving(), "the finger owns the offset");
    state.fling(0, 0);
    assert_eq!(settle(&mut state), 60);
}

#[test]
fn let_go_keeps_the_offset_and_lets_the_edge_spring() {
    let mut state = state(100, ScrollConfig::default());
    state.drag(0, 100);
    state.let_go(0);
    assert_eq!(state.areas()[0].offset, 70, "the offset stays");
    assert!(settle(&mut state) < 70, "the past-edge travel comes home");
}

#[test]
fn a_release_flings_in_the_direction_it_was_dragged() {
    let mut state = state(1_000, ScrollConfig::default());
    state.drag(0, 40);
    state.fling(0, -800);
    assert_eq!(state.velocity[0], -800);
    assert!(state.moving());
    assert_eq!(settle(&mut state), 0, "it keeps moving up");
}

#[test]
fn a_slow_release_does_not_fling() {
    let mut state = state(1_000, ScrollConfig::default());
    state.fling(0, 100);
    assert_eq!(state.velocity[0], 0);
    assert!(!state.moving());
}

#[test]
fn a_slow_release_steps_without_a_fling() {
    let config = ScrollConfig {
        bounce: false,
        ..ScrollConfig::default()
    };
    let mut state = state(1_000, config);
    state.scroll(0, -STEP_LINES, 200);
    assert_eq!(state.areas()[0].offset, 0, "the top edge clamps the step");
    assert_eq!(state.velocity[0], 0);
    assert!(!state.moving());
}

#[test]
fn the_bottom_edge_gives_and_comes_home() {
    let mut state = state(100, ScrollConfig::default());
    state.scroll(0, 10, 1_600);
    assert_eq!(state.areas()[0].offset, 70, "max plus a quarter viewport");
    let mut deepest = 0;
    for _ in 0..1_000 {
        if !state.moving() {
            break;
        }
        state.tick(20);
        deepest = deepest.max(state.areas()[0].offset);
    }
    assert_eq!(state.areas()[0].offset, 60, "it comes back to the edge");
    assert!(deepest <= 70, "the bounce never passes its limit");
}

#[test]
fn a_region_that_fits_never_moves() {
    let mut state = state(20, ScrollConfig::default());
    state.scroll(0, 10, 1_600);
    assert_eq!(state.areas()[0].offset, 0);
    assert!(!state.moving());
}

#[test]
fn the_bounce_switch_clamps_at_the_edge() {
    let config = ScrollConfig {
        bounce: false,
        ..ScrollConfig::default()
    };
    let mut state = state(100, config);
    state.scroll(0, 10, 0);
    assert_eq!(state.areas()[0].offset, 60);
    assert!(!state.moving());
}

#[test]
fn a_point_finds_the_region_it_landed_in() {
    let state = state(100, ScrollConfig::default());
    assert_eq!(state.area_at(10, 10), Some(0));
    assert_eq!(state.area_at(10, 50), None);
    assert_eq!(state.area_at(-1, 10), None);
}

#[test]
fn a_hidden_page_drops_its_offsets_and_its_glide() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, STEP_LINES, 1_600);
    state.reset();
    assert_eq!(state.areas()[0].offset, 0);
    assert!(!state.moving());
}

#[test]
fn the_three_modes_choose_the_bar() {
    let mut state = state(1_000, ScrollConfig::default());
    assert_eq!(state.bar_alpha(0, ScrollBarMode::Off), 0);
    assert_eq!(
        state.bar_alpha(0, ScrollBarMode::Auto),
        0,
        "nothing moved yet"
    );
    assert_eq!(state.bar_alpha(0, ScrollBarMode::On), 0xFF);
    state.scroll(0, STEP_LINES, 0);
    assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0xFF);
}

#[test]
fn a_touch_without_travel_does_not_show_the_bar() {
    let mut state = state(1_000, ScrollConfig::default());
    state.drag(0, 0);
    state.tick(20);
    assert!(!state.bar_active(), "a bare hold starts no bar");
    state.fling(0, 0);
    state.tick(20);
    assert!(!state.bar_active(), "nothing moved");
}

#[test]
fn an_auto_bar_holds_then_fades_after_the_box_stops() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, STEP_LINES, 0);
    assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0xFF);
    let mut elapsed = 0;
    while state.bar_active() {
        state.tick(20);
        elapsed += 20;
        let alpha = state.bar_alpha(0, ScrollBarMode::Auto);
        if elapsed <= u16::from(BAR_HOLD_MS) {
            assert_eq!(alpha, 0xFF, "the hold stays solid");
        } else if elapsed < u16::from(BAR_HOLD_MS + BAR_FADE_MS) {
            assert!(alpha > 0 && alpha < 0xFF, "the fade ramps down");
        }
    }
    assert_eq!(elapsed, BAR_HOLD_MS + BAR_FADE_MS);
    assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0);
}

#[test]
fn a_moving_box_keeps_its_bar_up() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, STEP_LINES, 1_600);
    state.tick(20);
    assert!(state.moving());
    assert_eq!(state.bar_ms[0], BAR_HOLD_MS + BAR_FADE_MS);
}

/// Two regions side by side, both overflowing, without a declaration.
fn two_regions() -> ScrollState<2> {
    let mut state = ScrollState::default();
    state.areas = [
        ScrollInfo {
            id: ScrollId::new(1),
            rect: Rect::new(0, 0, 100, 40),
            offset: 0,
            content: 240,
            viewport: 40,
        },
        ScrollInfo {
            id: ScrollId::new(2),
            rect: Rect::new(0, 40, 100, 40),
            offset: 0,
            content: 240,
            viewport: 40,
        },
    ];
    state
}

#[test]
fn each_region_keeps_its_own_bar_timer() {
    let mut state = two_regions();
    state.scroll(1, STEP_LINES, 0);
    assert_eq!(
        state.bar_alpha(0, ScrollBarMode::Auto),
        0,
        "the untouched region stays clear"
    );
    assert_eq!(state.bar_alpha(1, ScrollBarMode::Auto), 0xFF);
    assert!(state.bar_active());

    for _ in 0..(u32::from(BAR_HOLD_MS + BAR_FADE_MS) / 20) {
        state.tick(20);
    }
    assert!(!state.bar_active(), "the moved region's bar has faded");
    assert_eq!(state.bar_alpha(1, ScrollBarMode::Auto), 0);
}

#[test]
fn an_overscrolled_thumb_shrinks_at_the_edge() {
    let (_, rest) = thumb(40, 50, 100, MIN_THUMB).expect("a bar");
    let (top, shrunk) = thumb(40, -10, 100, MIN_THUMB).expect("a bar");
    assert_eq!(top, 0, "the thumb stays pinned to the top");
    assert!(shrunk < rest, "overscroll shortens the thumb");
    let (bottom_top, bottom) = thumb(40, 110, 100, MIN_THUMB).expect("a bar");
    assert_eq!(bottom, shrunk);
    assert_eq!(bottom_top, 40 - bottom, "and pinned to the bottom");
}

#[test]
fn a_partial_pull_only_partly_shrinks_the_thumb() {
    let (_, rest) = thumb(40, 0, 100, MIN_THUMB).expect("a bar");
    let (_, pulled) = thumb(40, -4, 100, MIN_THUMB).expect("a bar");
    assert!(pulled < rest && pulled > MIN_THUMB as i16);
}

#[test]
fn a_long_thumb_stops_at_the_shrunken_floor() {
    let (_, height) = thumb(40, -10, 1_000, MIN_THUMB).expect("a bar");
    assert_eq!(
        height, 4,
        "at least half the normal length, never below 4 px"
    );
}

const PULL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: ScrollBarMode::Auto,
    pull: 44,
};

#[test]
fn a_pull_region_gives_at_the_top_even_when_its_content_fits() {
    let mut state = state(20, PULL);
    state.drag(0, -100);
    assert_eq!(
        state.areas()[0].offset,
        -44,
        "the pull limit, not the quarter"
    );
    assert_eq!(state.pull(0), 44);
    state.fling(0, 0);
    assert_eq!(settle(&mut state), 0, "a released pull comes home");
    assert_eq!(state.pull(0), 0);
}

#[test]
fn a_pull_limit_is_the_wider_of_the_quarter_and_the_threshold() {
    let tight = ScrollConfig {
        bounce: true,
        bar: ScrollBarMode::Auto,
        pull: 8,
    };
    let mut tight_state = state(1_000, tight);
    tight_state.drag(0, -100);
    assert_eq!(
        tight_state.areas()[0].offset,
        -10,
        "a quarter of the viewport wins"
    );
    let mut pulled = state(20, PULL);
    pulled.drag(0, -100);
    assert_eq!(
        pulled.areas()[0].offset,
        -44,
        "with no travel, the threshold is all"
    );
}

#[test]
fn a_short_region_without_pull_still_never_moves() {
    let mut state = state(20, ScrollConfig::default());
    state.drag(0, -100);
    assert_eq!(state.areas()[0].offset, 0);
    assert_eq!(state.pull(0), 0);
}

#[test]
fn a_new_content_extent_brings_a_scrolled_region_back_inside_it() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, 10, 0);
    assert!(state.areas()[0].offset > 0);
    state.set_content(0, 20);
    assert_eq!(
        state.areas()[0].offset,
        0,
        "the old offset is past the new end"
    );
    state.set_content(0, 1_000);
    assert_eq!(state.areas()[0].max(), 960);
}

#[test]
fn a_pulled_region_holds_its_pull_when_the_rows_shrink() {
    let mut state = state(20, PULL);
    state.drag(0, -100);
    state.set_content(0, 10);
    assert_eq!(state.areas()[0].offset, -44);
}

#[test]
fn a_region_the_page_stops_declaring_forgets_its_box_but_keeps_its_offset() {
    let mut state = state(1_000, ScrollConfig::default());
    state.scroll(0, 10, 0);
    let offset = state.areas()[0].offset;
    assert!(offset > 0);
    state.remeasure_at(0, None);
    let area = state.areas()[0];
    assert!(area.id.is_none());
    assert_eq!(area.rect, Rect::default());
    assert_eq!(area.content, 0);
    assert_eq!(area.viewport, 0);
    assert_eq!(
        area.offset, offset,
        "leaving focus returns to the same place"
    );
    assert!(!state.moving());
}
