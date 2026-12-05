+++
title = "Scroll Bar Modes, Fade and Overscroll Shrink Record"
weight = 65
sort_by = "weight"
[extra]
source_file_hash = "2dda75b0bf7f8239ab4ae1bebb65f03796c14261"
translated_at = "2026-12-05T17:50:22Z"
+++

<!-- doc-audience: ai -->

# Scroll Bar Modes, Fade and Overscroll Shrink Record

The bar's `Off`/`Auto`/`On` modes, `Auto`'s 600 ms hold plus 300 ms fade, the thumb shrinking on overscroll, and the Scroll demo page. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with reproduction, **`[claimed]`** is unreproduced and only recorded.

## The three modes follow the page, not a device switch

`Off` never draws a bar, `On` draws one whenever the content overflows, and `Auto` (the default) draws one only during interaction. The mode is a page-level default (`ScrollConfig.bar`), and a `ScrollPage` body may override it at runtime through `LocalPage::scroll_bar()`; there is no device-wide switch, because whether a page wants a bar is a layout decision, and one global choice would leave the demo page unable to show all three.

`[test]` `the_three_modes_choose_the_bar` pins how the modes choose; `a_tap_picks_the_mode_and_the_frame_follows` pins the demo page's override.

## Auto holds for 600 ms, then fades over 300 ms

`bar_alpha(region, mode)` folds the three modes into one opacity: `Off` is always 0, `On` is always 255, and `Auto` holds 255 for `BAR_HOLD_MS = 600` and then ramps linearly to 0 over `BAR_FADE_MS = 300`. Each region has its own timer (`bar_ms: [u16; N]`), so on the `Text` page's two side-by-side regions only the swiped one lights up while the other stays clear. `[test]` `the_three_modes_choose_the_bar` pins the modes, `an_auto_bar_holds_then_fades_after_the_box_stops` steps in 20 ms ticks and pins the hold/fade/zero, and `each_region_keeps_its_own_bar_timer` pins the per-region timing.

The fade changes only alpha, not geometry, so the frame diff sees the same structure with only the bar's paint state changed: `Style::fingerprint()` hashes only the `ColorId` and not the palette's colour value, so alpha must live in `custom_state` to produce damage; otherwise the fingerprint stays put across the fade and the picture freezes at the previous step. The damage lands on the 2 px bar alone, never the page. `[test]` `the_three_modes_choose_the_bar` and the demo page's `an_auto_bar_fades_after_the_hold` cover publishing and the return to zero.

`bar_active` stays true through both hold and fade while any region's bar remains, so `FrameSnapshot::animating()` keeps the renderer `TimeDriven` until every region reaches zero; `On`/`Off` never spin just for the bar (`only_auto_keeps_the_render_loop_awake`).

900 ms sits in the middle of the touch-device range: Android is about 300 ms (then a 250 ms fade), Compose Material3 about 400 ms (then 250 ms), Flutter's `Scrollbar` about 600 ms (then 300 ms), and GTK4 about 2000 ms (then 1000 ms). `[claimed]` these are upstream defaults, not reproduced on this board; 600 + 300 is chosen because the board has no hover state, so the bar must stay visible after the finger leaves, yet should not occupy 2 px for as long as a desktop one.

## The thumb shrinks and pins to the edge on overscroll

`thumb()`'s length is still the viewport's share of the content and its position the offset's share of the travel; it also reads the overscroll. When `offset < 0` or `offset > max`, the further past the edge, the shorter the thumb. At `viewport / SHRINK_SPAN` (`SHRINK_SPAN = 5`, a fifth of the viewport) it reaches the floor `max(normal length / 2, 4 px)` and stays pinned to the top or bottom edge. `[test]` `an_overscrolled_thumb_shrinks_at_the_edge`, `a_partial_pull_only_partly_shrinks_the_thumb` and `a_long_thumb_stops_at_the_shrunken_floor` pin the pinning, the partial shrink and the 4 px floor.

This deliberately differs from Flutter's `minOverscrollLength`: the bar is only 2 px wide here, so shrinking it further is barely visible, hence "at most half, floor 4 px" with the shrink progressing linearly with the overscroll. AOSP does not shrink the thumb on overscroll at all. `[claimed]` upstream behaviour, not compared on this board.

During overscroll the offset itself moves, so the existing scroll-shift repaint path (the narrow strip and the gutter) already runs; the thumb's geometry change does not add damage.

## The Scroll demo page

`services/scroll/` is the new `PageId::Scroll`: a title, an `OFF`/`AUTO`/`ON` segmented control, one caption, and a 20-row long list. The page implements `scroll_bar()` to return its own mode, and `ScrollPage::frame` lays that override over the host config through `ScrollFrame::of_with`. `[test]` `the_page_publishes_the_mode_it_picked` and `an_auto_bar_fades_after_the_hold` cover publishing and hiding.

The 900 ms timing exists only in unit tests and has not been measured on hardware; a serial or visual measurement should be added after the first flash.
