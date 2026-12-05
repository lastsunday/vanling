+++
title = "Scroll Bar Modes and Auto-Hide Record"
weight = 65
sort_by = "weight"
[extra]
source_file_hash = "b377f6757f797d10ad244857b43330e03476802b"
translated_at = "2026-12-05T04:06:17Z"
+++

<!-- doc-audience: ai -->

# Scroll Bar Modes and Auto-Hide Record

The bar's `Off`/`Auto`/`On` modes, `Auto`'s 600 ms linger, and the Scroll demo page. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with reproduction, **`[claimed]`** is unreproduced and only recorded.

## The three modes follow the page, not a device switch

`Off` never draws a bar, `On` draws one whenever the content overflows, and `Auto` (the default) draws one only during interaction. The mode is a page-level default (`ScrollConfig.bar`), and a `ScrollPage` body may override it at runtime through `LocalPage::scroll_bar()`; there is no device-wide switch, because whether a page wants a bar is a layout decision, and one global choice would leave the demo page unable to show all three.

`[test]` `the_three_modes_choose_the_bar` pins how the modes choose; `a_tap_picks_the_mode_and_the_frame_follows` pins the demo page's override.

## Auto uses a 600 ms linger, with no fade

`[test]` `an_auto_bar_lingers_after_the_box_stops_then_hides`: after the box stops, 20 ms steps hide it at exactly 600 ms. There is no fade: the panel is 320×240 RGB565 and the bar is 2 px wide, so per-frame interpolation only spends frame budget without adding legibility.

600 ms is the middle of the touch-device range: Android is about 300 ms (then a 250 ms fade), Flutter's `Scrollbar` about 600 ms (then a 300 ms fade), and GTK4 about 2000 ms (then a 1000 ms fade). `[claimed]` these are upstream defaults, not reproduced on this board; 600 ms is chosen because the board has no hover state, so the bar must stay visible after the finger leaves, yet should not occupy 2 px for as long as a desktop one.

`[test]` `only_auto_keeps_the_render_loop_awake` pins `bar_active` to `Auto` alone: `On`/`Off` never keep `animating()` in `TimeDriven` just for the bar.

## The Scroll demo page

`services/scroll/` is the new `PageId::Scroll`: a title, an `OFF`/`AUTO`/`ON` segmented control, one caption, and a 20-row long list. The page implements `scroll_bar()` to return its own mode, and `ScrollPage::frame` lays that override over the host config through `ScrollFrame::of_with`. `[test]` `the_page_publishes_the_mode_it_picked` and `an_auto_bar_hides_after_the_linger` cover publishing and hiding.

The 600 ms timing has not been measured on hardware; this record describes the design and unit tests only. A serial or visual measurement should be added after the first flash.
