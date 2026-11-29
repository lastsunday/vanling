use super::*;
use crate::shared::model::EFFECTS;

#[test]
fn the_pattern_strip_switches_the_glass_style() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    for pattern in EFFECTS {
        page.set(pattern_control(pattern), 0, &mut state);
        assert_eq!(page.breath.pattern, pattern);
    }
}

#[test]
fn every_effect_has_one_cell_in_exactly_one_row() {
    for pattern in EFFECTS {
        let lit = PATTERN_ROWS
            .into_iter()
            .filter(|&row| pattern_cell(pattern, row) < row.len() as u8)
            .count();
        assert_eq!(lit, 1, "{pattern:?}");
    }
    assert_eq!(PATTERN_ROWS.len() * PATTERN_ROWS[0].len(), EFFECTS.len());
}

#[test]
fn every_pattern_label_fits_its_cell() {
    let metrics = iot_core::ui::font::Metrics::at(iot_core::ui::font::Metrics::ROOT as u16);
    let cell = (CONTENT_W / PATTERN_ROWS[0].len() as i16) as usize;
    for lang in [Lang::En, Lang::ZhHans] {
        for pattern in EFFECTS {
            let label = pattern_msg(pattern).bytes(lang);
            assert!(
                iot_core::ui::typeset::max_content(label, metrics) <= cell,
                "{pattern:?} {lang:?} label overflows its cell"
            );
        }
    }
}

#[test]
fn a_steady_glow_ignores_the_period_slider() {
    let mut page = LightingPage::default();
    let mut state = DeviceState::default();
    page.set(LightingControl::PatternSteady, 0, &mut state);
    let period = page.breath.period_ms;
    page.set(LightingControl::Period, 0, &mut state);
    assert_eq!(page.breath.period_ms, period);

    page.set(LightingControl::PatternBreath, 0, &mut state);
    page.set(LightingControl::Period, 0, &mut state);
    assert_eq!(page.breath.period_ms, GlassBreath::FASTEST_MS);
}
