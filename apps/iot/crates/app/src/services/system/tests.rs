use super::*;
use crate::services::Service;
use crate::shared::intent::NavigationIntent;

#[test]
fn a_reboot_intent_asks_for_the_system_reboot_command() {
    let mut state = DeviceState::default();
    let intent = BusinessIntent::System(SystemIntent::Reboot);
    let (command, effects) = SystemService.apply(&intent, &mut state);
    assert_eq!(command, Some(Command::System(SystemCommand::Reboot)));
    assert_eq!(effects, Effects::NONE);
}

#[test]
fn another_owners_intent_leaves_the_system_service_alone() {
    let mut state = DeviceState::default();
    let intent = BusinessIntent::Navigation(NavigationIntent::NextPage);
    assert_eq!(
        SystemService.apply(&intent, &mut state),
        (None, Effects::NONE)
    );
}

#[test]
fn a_valid_clock_intent_asks_for_the_rtc_write_and_an_invalid_one_is_ignored() {
    use crate::shared::model::{CivilTime, SENSOR_READY, SensorEntry, SensorSnapshot};

    let time = CivilTime {
        year: 2026,
        month: 12,
        date: 30,
        hour: 23,
        minute: 59,
        second: 58,
    };
    let mut state = DeviceState::default();
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SetClock(time)),
        &mut state,
    );
    assert_eq!(
        command,
        Some(Command::System(SystemCommand::SetClock(time)))
    );
    assert_eq!(effects, Effects::NONE);

    let mut invalid = time;
    invalid.month = 2;
    invalid.date = 30;
    assert_eq!(
        SystemService.apply(
            &BusinessIntent::System(SystemIntent::SetClock(invalid)),
            &mut state
        ),
        (None, Effects::NONE)
    );

    let mut snapshot = SensorSnapshot::default();
    snapshot.supported = true;
    snapshot.set(&[SensorEntry::pcf8591(0x48, SENSOR_READY, [127; 4])]);
    assert_eq!(
        SystemService.apply(
            &BusinessIntent::System(SystemIntent::Sensors(snapshot)),
            &mut state
        ),
        (None, Effects::NONE)
    );
    assert_eq!(state.sensors, snapshot);
}

#[test]
fn timezone_intent_updates_state_and_asks_the_store_to_persist_it() {
    use crate::shared::model::{NetworkCommand, UtcOffset};

    let mut state = DeviceState::default();
    let offset = UtcOffset::from_minutes(-300).expect("valid offset");
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SetTimezone(offset)),
        &mut state,
    );
    assert_eq!(state.timezone, offset);
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::SetTimezone(offset)))
    );
    assert_eq!(effects, Effects::NONE);
}

#[test]
fn log_config_intent_updates_state_clamps_and_asks_the_store_to_persist_it() {
    use crate::shared::model::{LOG_FLUSH_SECS_MIN, LogConfig, NetworkCommand};

    let mut state = DeviceState::default();
    let config = LogConfig {
        enabled: false,
        flush_interval_secs: 30,
        segment_bytes: 128 * 1024,
        total_bytes: 1024 * 1024,
        retention_days: 7,
    };
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SetLogConfig(config)),
        &mut state,
    );
    assert_eq!(state.log_config, config);
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::SetLogConfig(config)))
    );
    assert_eq!(effects, Effects::NONE);

    let out_of_range = LogConfig {
        flush_interval_secs: 0,
        ..config
    };
    let clamped = LogConfig {
        flush_interval_secs: LOG_FLUSH_SECS_MIN,
        ..config
    };
    let (command, _) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SetLogConfig(out_of_range)),
        &mut state,
    );
    assert_eq!(state.log_config, clamped);
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::SetLogConfig(clamped)))
    );
}

#[test]
fn sntp_only_sets_wall_time_without_a_valid_rtc_or_a_pending_write() {
    use crate::shared::model::{CivilTime, ClockWrite, SENSOR_READY, SensorEntry, TimeOfDay};

    let fallback = TimeOfDay {
        hour: 12,
        minute: 34,
        second: 56,
    };
    let intent = BusinessIntent::System(SystemIntent::SetTime(fallback));
    let mut state = DeviceState::default();
    assert_eq!(
        SystemService.apply(&intent, &mut state).1.wall_time,
        Some(fallback)
    );

    state.sensors.set(&[SensorEntry::ds3231(
        0x68,
        SENSOR_READY,
        CivilTime {
            year: 2026,
            month: 12,
            date: 30,
            hour: 20,
            minute: 0,
            second: 0,
        },
    )]);
    let report = SystemService.apply(
        &BusinessIntent::System(SystemIntent::Sensors(state.sensors)),
        &mut state,
    );
    assert_eq!(
        report.1.wall_time,
        Some(TimeOfDay {
            hour: 20,
            minute: 0,
            second: 0
        })
    );
    assert_eq!(
        SystemService.apply(&intent, &mut state).1.wall_time,
        None,
        "a valid RTC is authoritative over SNTP"
    );

    state.sensors = Default::default();
    state.clock_write = ClockWrite::Saving;
    assert_eq!(
        SystemService.apply(&intent, &mut state).1.wall_time,
        None,
        "a pending manual write is not overwritten by SNTP"
    );

    let result = SystemService.apply(
        &BusinessIntent::System(SystemIntent::ClockWrite(ClockWrite::Failed)),
        &mut state,
    );
    assert_eq!(result, (None, Effects::NONE));
    assert_eq!(state.clock_write, ClockWrite::Failed);
}

#[test]
fn sntp_server_intent_updates_state_and_asks_the_store_to_persist_it() {
    use crate::shared::model::{NetworkCommand, SntpServer};

    let mut state = DeviceState::default();
    let server = SntpServer::PRESETS[2];
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SetSntpServer(server)),
        &mut state,
    );
    assert_eq!(state.sntp_server, server);
    assert_eq!(
        command,
        Some(Command::Network(NetworkCommand::SetSntpServer(server)))
    );
    assert_eq!(effects, Effects::NONE);
}

#[test]
fn manual_sntp_sync_with_a_rtc_writes_utc_and_reports_the_sync_result() {
    use crate::shared::model::{CivilTime, ClockWrite, SENSOR_READY, SensorEntry, SntpSync};

    let time = CivilTime {
        year: 2026,
        month: 12,
        date: 30,
        hour: 23,
        minute: 59,
        second: 58,
    };
    let mut state = DeviceState::default();
    let (command, effects) =
        SystemService.apply(&BusinessIntent::System(SystemIntent::SyncSntp), &mut state);
    assert_eq!(state.sntp_sync, SntpSync::Syncing);
    assert_eq!(command, Some(Command::Network(NetworkCommand::SyncSntp)));
    assert_eq!(effects, Effects::NONE);

    state.sensors.set(&[SensorEntry::ds3231(
        0x68,
        SENSOR_READY,
        CivilTime {
            year: 2025,
            month: 1,
            date: 2,
            hour: 3,
            minute: 4,
            second: 5,
        },
    )]);
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SntpSynced(time)),
        &mut state,
    );
    assert_eq!(state.sntp_sync, SntpSync::Succeeded);
    assert_eq!(state.clock_write, ClockWrite::Saving);
    assert_eq!(
        command,
        Some(Command::System(SystemCommand::SetClock(time)))
    );
    assert_eq!(effects, Effects::NONE);
}

#[test]
fn manual_sntp_sync_without_a_rtc_sets_wall_time_and_failure_keeps_existing_time() {
    use crate::shared::model::{CivilTime, ClockWrite, SntpSync, TimeOfDay};

    let time = CivilTime {
        year: 2026,
        month: 12,
        date: 30,
        hour: 23,
        minute: 59,
        second: 58,
    };
    let mut state = DeviceState::default();
    state.clock_write = ClockWrite::Confirmed;
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SntpSynced(time)),
        &mut state,
    );
    assert_eq!(state.sntp_sync, SntpSync::Succeeded);
    assert_eq!(state.clock_write, ClockWrite::Confirmed);
    assert_eq!(command, None);
    assert_eq!(
        effects.wall_time,
        Some(TimeOfDay {
            hour: 23,
            minute: 59,
            second: 58
        })
    );

    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SntpFailed),
        &mut state,
    );
    assert_eq!(state.sntp_sync, SntpSync::Failed);
    assert_eq!(state.clock_write, ClockWrite::Confirmed);
    assert_eq!(command, None);
    assert_eq!(effects, Effects::NONE);

    let mut invalid = time;
    invalid.month = 13;
    let (command, effects) = SystemService.apply(
        &BusinessIntent::System(SystemIntent::SntpSynced(invalid)),
        &mut state,
    );
    assert_eq!(state.sntp_sync, SntpSync::Failed);
    assert_eq!(state.clock_write, ClockWrite::Confirmed);
    assert_eq!(command, None);
    assert_eq!(effects, Effects::NONE);
}

#[cfg(feature = "localpage")]
mod page {
    use super::super::localpage::{Action, SystemPage};
    use crate::services::tests::render_snapshot;
    use crate::services::{LocalPage, Services, descriptor, testkit};
    use crate::shared::i18n::Lang;
    use crate::shared::intent::{
        BusinessIntent, CertificateIntent, GestureIntent, InputIntent, Key, SystemIntent,
    };
    use crate::shared::model::{DeviceFacts, DeviceState};
    use crate::shared::route::PageId;
    use crate::shared::snapshot::{FrameSnapshot, PageSnapshot};
    use crate::shared::surface::{finish, headless};
    use crate::shared::ui::foundation::tag::Tag;
    use crate::shared::ui::interaction::scroll::LINE_PX as SCROLL_LINE;
    use crate::shared::ui::widgets::{dialog, keyboard};
    use iot_core::diagnostics::{ChipDiagnostics, ChipRevision, ResetReason, StackPeak};
    use iot_core::drivers::credentials::CertNames;
    use iot_core::drivers::input::{GestureEvent, InputEvent};
    use iot_core::drivers::network::Ipv4;
    use iot_core::ui::MAX_NODES;

    fn names(text: &str) -> CertNames {
        let mut names = CertNames::EMPTY;
        names.set_from_text(text).expect("valid names");
        names
    }

    fn state_with_names(text: &str) -> DeviceState {
        let mut state = DeviceState::default();
        state.certificate.names = names(text);
        state
    }

    fn tap_state(page: &mut SystemPage, tag: u16, state: &DeviceState) -> Option<BusinessIntent> {
        let rect = testkit::layout(page, PageId::System)
            .rect(tag)
            .unwrap_or_default();
        page.handle_event(
            GestureIntent::Tap {
                id: 0,
                tag,
                value: 0,
                rect,
            },
            state,
        )
    }

    fn tap(page: &mut SystemPage, tag: u16) -> Option<BusinessIntent> {
        tap_state(page, tag, &DeviceState::default())
    }

    fn published(page: &SystemPage) -> PageSnapshot {
        let mut pages = PageSnapshot::default();
        page.publish(&mut pages);
        pages
    }

    fn scroll_to(page: &mut SystemPage, tag: u16) {
        let rect = testkit::layout(page, PageId::System)
            .rect(tag)
            .expect("a mark to scroll to");
        let area = page.scroll.area();
        let rows = rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2);
        let lines = i8::try_from((rows / i32::from(SCROLL_LINE)).clamp(-127, 127)).unwrap_or(0);
        page.scroll.scroll(0, lines, 0);
    }

    fn tap_at(page: &mut SystemPage, tag: u16, state: &DeviceState) -> Option<BusinessIntent> {
        let layout = testkit::layout(page, PageId::System);
        let rect = layout.rect(tag).expect("the control is on screen");
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x: u16::try_from(rect.x + rect.w / 2).unwrap(),
                y: u16::try_from(rect.y + rect.h / 2).unwrap(),
                held_ms: 0,
                at_ms: 0,
            }),
        };
        page.on_input(&op, state, &layout)
    }

    #[test]
    fn the_reboot_button_opens_confirmation_without_asking_yet() {
        let mut page = SystemPage::default();
        assert!(!published(&page).system_page.confirm);
        assert_eq!(tap(&mut page, Action::Reboot.tag()), None);
        assert!(published(&page).system_page.confirm);
        assert!(
            testkit::layout(&page, PageId::System)
                .rect(Action::DialogCard.tag())
                .is_some()
        );
    }

    #[test]
    fn cancel_closes_the_confirmation_without_rebooting() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        assert_eq!(tap(&mut page, dialog::CANCEL), None);
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn confirming_asks_for_reboot_and_closes_the_confirmation() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        assert_eq!(
            tap(&mut page, dialog::OK),
            Some(BusinessIntent::System(SystemIntent::Reboot))
        );
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn leaving_the_page_drops_an_open_confirmation() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        page.on_leave();
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn the_names_field_seeds_from_the_effective_names_when_tapped() {
        let state = state_with_names("Console.Test");
        let mut page = SystemPage::default();
        assert!(!published(&page).system_page.seeded);
        assert_eq!(tap_state(&mut page, Action::Field.tag(), &state), None);
        let w = published(&page).system_page;
        assert!(w.focused);
        assert!(w.seeded);
        assert!(!w.invalid);
        assert_eq!(w.text.as_bytes(), b"console.test");
    }

    #[test]
    fn typing_backspace_and_cancel_edit_the_names_draft() {
        let state = state_with_names("console.test");
        let mut page = SystemPage::default();
        tap_state(&mut page, Action::Field.tag(), &state);
        assert_eq!(
            page.handle_event(
                GestureIntent::Key {
                    tag: keyboard::TAG,
                    key: Key::Backspace,
                    at_ms: 0,
                },
                &state,
            ),
            None
        );
        assert_eq!(published(&page).system_page.text.as_bytes(), b"console.tes");
        assert_eq!(
            page.handle_event(
                GestureIntent::Key {
                    tag: keyboard::TAG,
                    key: Key::Cancel,
                    at_ms: 1,
                },
                &state,
            ),
            None
        );
        assert!(!published(&page).system_page.focused);
    }

    #[test]
    fn a_valid_names_list_is_normalized_saved_and_forwarded() {
        let state = state_with_names("old.test");
        let mut page = SystemPage::default();
        tap_state(&mut page, Action::Field.tag(), &state);
        page.field.set(b"Console.Test, desk.example");
        assert_eq!(
            tap_state(&mut page, Action::SaveNames.tag(), &state),
            Some(BusinessIntent::Certificate(CertificateIntent::SetNames(
                names("console.test, desk.example"),
            )))
        );
        let w = published(&page).system_page;
        assert!(!w.invalid);
        assert_eq!(w.text.as_bytes(), b"console.test, desk.example");
    }

    #[test]
    fn an_invalid_names_list_is_marked_and_sends_nothing() {
        let state = state_with_names("old.test");
        let mut page = SystemPage::default();
        tap_state(&mut page, Action::Field.tag(), &state);
        page.field.set(b"bad..name");
        assert_eq!(tap_state(&mut page, Action::SaveNames.tag(), &state), None);
        let w = published(&page).system_page;
        assert!(w.invalid);
        assert_eq!(w.text.as_bytes(), b"bad..name");

        page.field.set(b"\xff\xfe");
        assert_eq!(tap_state(&mut page, Action::SaveNames.tag(), &state), None);
        assert!(published(&page).system_page.invalid);

        page.field.set(b"ok.test");
        assert_eq!(
            tap_state(&mut page, Action::SaveNames.tag(), &state),
            Some(BusinessIntent::Certificate(CertificateIntent::SetNames(
                names("ok.test"),
            )))
        );
        assert!(!published(&page).system_page.invalid);
    }

    #[test]
    fn regenerate_asks_first_and_confirms_its_own_dialog() {
        let state = DeviceState::default();
        let mut page = SystemPage::default();
        assert_eq!(tap_state(&mut page, Action::Regenerate.tag(), &state), None);
        let w = published(&page).system_page;
        assert!(w.regen);
        assert!(!w.confirm);
        assert!(
            testkit::layout(&page, PageId::System)
                .rect(Action::DialogCard.tag())
                .is_some()
        );
        assert_eq!(tap_state(&mut page, dialog::CANCEL, &state), None);
        let w = published(&page).system_page;
        assert!(!w.regen);
        assert!(!w.confirm);

        tap_state(&mut page, Action::Regenerate.tag(), &state);
        assert_eq!(
            tap_state(&mut page, dialog::OK, &state),
            Some(BusinessIntent::Certificate(CertificateIntent::Regenerate))
        );
        let w = published(&page).system_page;
        assert!(!w.regen);
        assert!(!w.confirm);
    }

    #[test]
    fn the_two_confirmations_replace_each_other() {
        let state = DeviceState::default();
        let mut page = SystemPage::default();
        tap_state(&mut page, Action::Reboot.tag(), &state);
        assert!(published(&page).system_page.confirm);
        tap_state(&mut page, Action::Regenerate.tag(), &state);
        assert!(!published(&page).system_page.confirm);
        assert!(published(&page).system_page.regen);
        assert_eq!(
            tap_state(&mut page, dialog::OK, &state),
            Some(BusinessIntent::Certificate(CertificateIntent::Regenerate))
        );

        tap_state(&mut page, Action::Regenerate.tag(), &state);
        tap_state(&mut page, Action::Reboot.tag(), &state);
        assert!(published(&page).system_page.confirm);
        assert!(!published(&page).system_page.regen);
        assert_eq!(
            tap_state(&mut page, dialog::OK, &state),
            Some(BusinessIntent::System(SystemIntent::Reboot))
        );
    }

    #[test]
    fn leaving_the_page_clears_the_draft_and_every_confirmation() {
        let state = state_with_names("old.test");
        let mut page = SystemPage::default();
        tap_state(&mut page, Action::Field.tag(), &state);
        page.field.set(b"bad..name");
        tap_state(&mut page, Action::SaveNames.tag(), &state);
        tap_state(&mut page, Action::Regenerate.tag(), &state);
        assert!(published(&page).system_page.invalid);
        assert!(published(&page).system_page.regen);

        page.on_leave();
        let w = published(&page).system_page;
        assert!(!w.focused);
        assert!(!w.seeded);
        assert!(!w.invalid);
        assert!(!w.confirm);
        assert!(!w.regen);
        assert!(w.text.as_bytes().is_empty());
        assert!(page.field.text().as_bytes().is_empty());
    }

    #[test]
    fn a_routed_tap_on_the_names_field_focuses_it() {
        let state = state_with_names("panel.test");
        let mut page = SystemPage::default();
        scroll_to(&mut page, Action::Field.tag());
        assert_eq!(tap_at(&mut page, Action::Field.tag(), &state), None);
        let w = published(&page).system_page;
        assert!(w.focused);
        assert_eq!(w.text.as_bytes(), b"panel.test");
    }

    #[test]
    fn the_page_declaration_fits_every_language() {
        testkit::assert_single_declaration::<SystemPage>(PageId::System);
    }

    #[test]
    fn a_routed_tap_on_the_drawn_button_opens_the_confirmation() {
        let layout = testkit::layout(&SystemPage::default(), PageId::System);
        let rect = layout.rect(Action::Reboot.tag()).expect("reboot button");
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        let mut state = DeviceState::default();
        state
            .nav
            .go(PageId::System, Default::default(), state.surface_roles);
        let mut services = Services::default();
        assert_eq!(
            services.on_input(
                &InputIntent {
                    source: 0,
                    event: InputEvent::Gesture(GestureEvent::Tap {
                        id: 0,
                        x,
                        y,
                        held_ms: 0,
                        at_ms: 0,
                    }),
                },
                &state,
                &layout,
            ),
            None
        );
        assert!(services.snapshot(PageId::System).system_page.confirm);
    }

    #[test]
    fn a_routed_tap_after_scrolling_reaches_the_save_names_button() {
        let state = state_with_names("old.test");
        let mut page = SystemPage::default();
        scroll_to(&mut page, Action::SaveNames.tag());
        assert_eq!(
            tap_at(&mut page, Action::SaveNames.tag(), &state),
            Some(BusinessIntent::Certificate(CertificateIntent::SetNames(
                names("old.test"),
            )))
        );
    }

    fn rich_state() -> DeviceState {
        let mut state = DeviceState::default();
        state.device = DeviceFacts {
            chip: "esp32s3",
            firmware: "1.2.3",
            heap_total: 4 * 1024 * 1024,
        };
        state.diagnostics = crate::shared::model::DiagnosticsState {
            chip: ChipDiagnostics {
                temperature_c10: Some(423),
                reset_reason: ResetReason::PowerOn,
                crashed_boots: 2,
                second_core_stack: Some(StackPeak {
                    used: 1_024,
                    total: 4_096,
                }),
                chip_revision: Some(ChipRevision { major: 1, minor: 2 }),
            },
            cpu_load: Some(37),
        };
        state.server.heap_free = 1_500_000;
        state.server.heap_min = 1_000_000;
        state.server.served = 42;
        state.server.rx_bytes = 123_456;
        state.server.tx_bytes = 654_321;
        state.server.ws_sessions = 2;
        state.server.ws_rx_bytes = 1_024;
        state.server.ws_tx_bytes = 2_048;
        state.server.ws_rx_messages = 10;
        state.server.ws_tx_messages = 20;
        state.certificate.fingerprint = Some([0xAB; 32]);
        state.certificate.names = names("console.test, desk.example");
        state.network.link.address = Some(Ipv4::from_octets([192, 168, 1, 20]));
        state.network.mac = Some([0x02, 0x1F, 0x88, 0xAB, 0xCD, 0xEF]);
        state.uptime_secs = 3_725;
        state.clock_mhz = 240;
        state.actions = 1_234;
        state.dropped_intents = 5;
        state
    }

    fn frame(state: &DeviceState) -> FrameSnapshot {
        FrameSnapshot {
            page: PageId::System,
            lang: state.lang,
            theme: state.theme,
            backed: state.backed,
            device: state.device,
            diagnostics: state.diagnostics,
            server: state.server,
            link: state.network.link,
            certificate: state.certificate,
            uptime_secs: state.uptime_secs,
            clock_mhz: state.clock_mhz,
            actions: state.actions,
            dropped_intents: state.dropped_intents,
            mac: state.network.mac,
            pages: Services::default().snapshot(PageId::System),
            ..FrameSnapshot::default()
        }
    }

    fn scrolled_picture(state: &DeviceState, part: i16) -> alloc::vec::Vec<u8> {
        let mut snapshot = frame(state);
        let mut page = SystemPage::default();
        page.publish(&mut snapshot.pages);
        let mut ui = headless();
        snapshot.pages.scroll = page.frame();
        descriptor(PageId::System).view()(&snapshot, &mut ui);
        finish(&mut ui);
        page.remeasure(&ui.geometry());
        let offset = page.scroll.area().max() * part / 4;
        snapshot.pages.scroll = page.frame();
        snapshot.pages.scroll.areas[0].offset = offset;
        render_snapshot(&snapshot, false)
    }

    /// Five windows across the scroll, since the whole page is taller than one viewport.
    fn picture(state: &DeviceState) -> alloc::vec::Vec<alloc::vec::Vec<u8>> {
        (0..=4).map(|part| scrolled_picture(state, part)).collect()
    }

    #[test]
    fn every_device_and_certificate_value_reaches_the_picture() {
        let base = rich_state();
        let before = picture(&base);
        let edits: [(&str, fn(&mut DeviceState)); 27] = [
            ("chip", |s| s.device.chip = "other"),
            ("firmware", |s| s.device.firmware = "9.9.9"),
            ("heap total", |s| s.device.heap_total *= 2),
            ("uptime", |s| s.uptime_secs += 60),
            ("clock", |s| s.clock_mhz = 160),
            ("revision", |s| {
                s.diagnostics.chip.chip_revision = Some(ChipRevision { major: 2, minor: 0 })
            }),
            ("temperature", |s| {
                s.diagnostics.chip.temperature_c10 = Some(424)
            }),
            ("cpu load", |s| s.diagnostics.cpu_load = Some(38)),
            ("reset reason", |s| {
                s.diagnostics.chip.reset_reason = ResetReason::Watchdog
            }),
            ("crashed boots", |s| s.diagnostics.chip.crashed_boots += 1),
            ("stack", |s| {
                s.diagnostics.chip.second_core_stack = Some(StackPeak {
                    used: 1_025,
                    total: 4_096,
                })
            }),
            ("heap free", |s| s.server.heap_free -= 100_000),
            ("heap min", |s| s.server.heap_min -= 100_000),
            ("served", |s| s.server.served += 1),
            ("intents", |s| s.actions += 1),
            ("dropped", |s| s.dropped_intents += 1),
            ("mac", |s| s.network.mac = Some([2, 0, 0, 0, 0, 2])),
            ("address", |s| {
                s.network.link.address = Some(Ipv4::from_octets([192, 168, 1, 21]))
            }),
            ("rx bytes", |s| s.server.rx_bytes += 1_000),
            ("tx bytes", |s| s.server.tx_bytes += 1_000),
            ("ws sessions", |s| s.server.ws_sessions += 1),
            ("ws rx bytes", |s| s.server.ws_rx_bytes += 1_024),
            ("ws tx bytes", |s| s.server.ws_tx_bytes += 1_024),
            ("ws rx messages", |s| s.server.ws_rx_messages += 1),
            ("ws tx messages", |s| s.server.ws_tx_messages += 1),
            ("fingerprint", |s| {
                s.certificate.fingerprint = Some([0xCD; 32])
            }),
            ("names", |s| s.certificate.names = names("other.test")),
        ];
        for (name, edit) in edits {
            let mut state = base.clone();
            edit(&mut state);
            assert!(before != picture(&state), "{name} is not drawn");
        }
    }

    #[test]
    fn a_filled_page_fits_every_language_budget() {
        let base = frame(&rich_state());
        for lang in Lang::ALL {
            let snapshot = FrameSnapshot {
                lang: *lang,
                ..base
            };
            let mut ui = headless();
            descriptor(PageId::System).view()(&snapshot, &mut ui);
            assert!(
                ui.node_count() <= MAX_NODES,
                "{lang:?}: {} nodes",
                ui.node_count()
            );
            assert!(
                ui.text_bytes() <= 2048,
                "{lang:?}: {} bytes",
                ui.text_bytes()
            );
            finish(&mut ui);
        }
    }
}
