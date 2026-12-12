use super::*;
use crate::shared::model::SetupWait;
use iot_core::drivers::network::{Ipv4, LinkPhase, SetupPass};

fn in_setup(host: SetupHost, cancellable: bool) -> LinkStatus {
    LinkStatus {
        mode: NetworkMode::Setup { host, cancellable },
        ..LinkStatus::default()
    }
}

#[test]
fn a_link_offers_leave_and_an_idle_one_offers_the_next_round() {
    let linked = LinkStatus {
        phase: LinkPhase::Connected,
        address: Some(Ipv4::from_octets([192, 168, 1, 136])),
        ..LinkStatus::default()
    };
    let linked = strip(NetworkView::default(), linked);
    assert!(linked.is_split());
    assert_eq!(linked.kind(ToolbarCell::Left), ControlKind::Leave);
    assert_eq!(
        linked.command(ToolbarCell::Left),
        Some(BusinessIntent::Network(NetworkIntent::Leave))
    );
    assert_eq!(linked.kind(ToolbarCell::Right), ControlKind::Test);
    assert_eq!(
        linked.command(ToolbarCell::Right),
        Some(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Http.code()
        )))
    );

    let idle = strip(NetworkView::default(), LinkStatus::default());
    assert_eq!(idle.kind(ToolbarCell::Right), ControlKind::Scan);
    assert_eq!(
        idle.command(ToolbarCell::Right),
        Some(BusinessIntent::Network(NetworkIntent::ScanNow))
    );

    let waiting = NetworkView {
        rescan_wait: true,
        ..NetworkView::default()
    };
    let waiting = strip(waiting, LinkStatus::default());
    assert_eq!(waiting.kind(ToolbarCell::Right), ControlKind::Wait);
    assert_eq!(
        waiting.command(ToolbarCell::Right),
        None,
        "a waiting cell sends nothing, so a tap cannot ask again"
    );
}

#[test]
fn a_connecting_link_offers_leave_but_no_test_page() {
    let connecting = LinkStatus {
        phase: LinkPhase::Connecting,
        ..LinkStatus::default()
    };
    let split = strip(NetworkView::default(), connecting);
    assert!(split.is_split());
    assert_eq!(split.kind(ToolbarCell::Left), ControlKind::Leave);
    assert_eq!(
        split.command(ToolbarCell::Left),
        Some(BusinessIntent::Network(NetworkIntent::Leave))
    );
    assert_eq!(
        split.kind(ToolbarCell::Right),
        ControlKind::Wait,
        "without an address the test page can only report no link"
    );
    assert_eq!(split.command(ToolbarCell::Right), None);
}

#[test]
fn setup_offers_the_way_back_beside_the_front_switch() {
    let split = strip(NetworkView::default(), in_setup(SetupHost::Panel, true));
    assert!(split.is_split());
    assert_eq!(split.kind(ToolbarCell::Left), ControlKind::Cancel);
    assert_eq!(
        split.command(ToolbarCell::Left),
        Some(BusinessIntent::Network(NetworkIntent::CloseSetup))
    );
    assert_eq!(split.kind(ToolbarCell::Right), ControlKind::AccessPoint);
    assert_eq!(
        split.command(ToolbarCell::Right),
        Some(BusinessIntent::Network(NetworkIntent::SwitchHost))
    );
}

#[test]
fn the_offline_list_keeps_both_cells() {
    let browsing = LinkStatus {
        mode: NetworkMode::Browsing,
        ..LinkStatus::default()
    };
    let split = strip(NetworkView::default(), browsing);
    assert!(split.is_split());
    assert_eq!(split.kind(ToolbarCell::Left), ControlKind::Scan);
    assert_eq!(
        split.command(ToolbarCell::Left),
        Some(BusinessIntent::Network(NetworkIntent::ScanNow))
    );
    assert_eq!(split.kind(ToolbarCell::Right), ControlKind::AccessPoint);
    assert_eq!(
        split.command(ToolbarCell::Right),
        Some(BusinessIntent::Network(NetworkIntent::SwitchHost))
    );
}

#[test]
fn a_panel_with_nothing_to_go_back_to_still_has_the_next_round() {
    let split = strip(NetworkView::default(), in_setup(SetupHost::Panel, false));
    assert!(split.is_split());
    assert_eq!(split.kind(ToolbarCell::Left), ControlKind::Scan);
    assert_eq!(
        split.command(ToolbarCell::Left),
        Some(BusinessIntent::Network(NetworkIntent::ScanNow))
    );
    assert_eq!(split.kind(ToolbarCell::Right), ControlKind::AccessPoint);

    let waiting = NetworkView {
        rescan_wait: true,
        ..NetworkView::default()
    };
    let waiting = strip(waiting, in_setup(SetupHost::Panel, false));
    assert_eq!(waiting.kind(ToolbarCell::Left), ControlKind::Wait);
}

#[test]
fn the_phones_one_box_switches_on_either_half() {
    let one = strip(
        NetworkView::default(),
        in_setup(SetupHost::AccessPoint, false),
    );
    assert!(!one.is_split());
    for cell in [ToolbarCell::Left, ToolbarCell::Right] {
        assert_eq!(one.kind(cell), ControlKind::Panel);
        assert_eq!(
            one.command(cell),
            Some(BusinessIntent::Network(NetworkIntent::SwitchHost))
        );
    }
}

#[test]
fn the_passphrase_answer_names_the_state_it_moves_to() {
    let secured = LinkStatus {
        mode: NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            cancellable: false,
        },
        setup_password: Some(SetupPass::from_array(*b"k3mq9t7w2x")),
        ..LinkStatus::default()
    };
    let secured = answers(secured);
    assert_eq!(secured.keep.kind, ControlKind::NoPass);
    assert_eq!(
        secured.keep.command,
        BusinessIntent::Network(NetworkIntent::SetOpenAccessPoint(true))
    );
    assert_eq!(secured.act.kind, ControlKind::Panel);
    assert_eq!(
        secured.act.command,
        BusinessIntent::Network(NetworkIntent::SwitchHost)
    );

    let open = LinkStatus {
        mode: NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            cancellable: false,
        },
        ..LinkStatus::default()
    };
    let open = answers(open);
    assert_eq!(open.keep.kind, ControlKind::Pass);
    assert_eq!(
        open.keep.command,
        BusinessIntent::Network(NetworkIntent::SetOpenAccessPoint(false))
    );
}

#[test]
fn a_confirmation_is_named_by_what_it_does() {
    assert_eq!(confirm_verb(Confirm::Leave), ControlKind::Leave);
    assert_eq!(
        confirm_verb(Confirm::Forget(
            iot_core::drivers::network::AccessPoint::default()
        )),
        ControlKind::Forget
    );
}

#[test]
fn a_pending_join_turns_the_front_switch_into_a_wait() {
    let draft = NetworkView {
        join_wait: true,
        ..NetworkView::default()
    };
    let browsing = LinkStatus {
        mode: NetworkMode::Browsing,
        ..LinkStatus::default()
    };
    let split = strip(draft, browsing);
    assert_eq!(split.kind(ToolbarCell::Right), ControlKind::Wait);
    assert_eq!(
        split.command(ToolbarCell::Right),
        None,
        "the switch is not offered again while the join it is waiting on is in flight"
    );
}

#[test]
fn a_pending_setup_change_turns_both_cells_into_waits() {
    let asked = NetworkView {
        setup_wait: Some(SetupWait::Host(SetupHost::AccessPoint)),
        ..NetworkView::default()
    };
    let panel = strip(asked, in_setup(SetupHost::Panel, false));
    assert_eq!(panel.kind(ToolbarCell::Left), ControlKind::Wait);
    assert_eq!(panel.kind(ToolbarCell::Right), ControlKind::Wait);
    assert_eq!(panel.command(ToolbarCell::Left), None);
    assert_eq!(panel.command(ToolbarCell::Right), None);

    let closable = strip(asked, in_setup(SetupHost::Panel, true));
    assert_eq!(
        closable.kind(ToolbarCell::Left),
        ControlKind::Wait,
        "closing is not offered while the switch is on its way either"
    );

    let open = NetworkView {
        setup_wait: Some(SetupWait::Open(true)),
        ..NetworkView::default()
    };
    let one = strip(open, in_setup(SetupHost::AccessPoint, false));
    assert_eq!(one.kind(ToolbarCell::Right), ControlKind::Wait);
}
