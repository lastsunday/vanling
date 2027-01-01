use super::*;
use crate::drivers::motion::MotionCapabilities;
use alloc::vec::Vec;

#[test]
fn every_page_answers_to_its_own_path() {
    for page in PageId::ALL {
        assert_eq!(PageId::from_path(page.path()), Some(page), "{page:?}");
        assert_eq!(
            PageId::from_path(&page.path().to_ascii_uppercase()),
            Some(page),
            "{page:?} in capitals"
        );
    }
    assert_eq!(PageId::from_path("  CAMERA  "), Some(PageId::Camera));
    assert_eq!(PageId::from_path("\tcamera\n"), Some(PageId::Camera));
    assert_eq!(PageId::from_path("photograph"), None);
    assert_eq!(
        PageId::from_path("recordings"),
        None,
        "the recordings page is merged into audio with no alias"
    );
    assert_eq!(PageId::from_path(""), None);
    assert_eq!(PageId::from_path("   "), None);
}

#[test]
fn the_wire_code_is_the_position_in_all() {
    for (position, page) in PageId::ALL.iter().enumerate() {
        assert_eq!(usize::from(page.code()), position, "{page:?}");
    }
}

#[test]
fn the_headless_page_is_named_but_never_walked_to() {
    assert_eq!(PageId::from_path("headless"), Some(PageId::Headless));
    assert_eq!(PageId::from_path(" HEADLESS "), Some(PageId::Headless));
    assert!(!PageId::ALL.contains(&PageId::Headless));
    assert_eq!(
        PageId::from_code(PageId::Headless.code()),
        Some(PageId::Headless),
        "the wire code names it for boot and the host walk, not for the menu"
    );
}

#[test]
fn no_two_pages_share_a_path() {
    for (position, page) in PageId::ALL.iter().enumerate() {
        for other in &PageId::ALL[position + 1..] {
            assert_ne!(page.path(), other.path(), "{page:?} and {other:?}");
        }
    }
}

#[test]
fn every_route_is_either_bootable_or_transient() {
    for page in PageId::ALL {
        assert!(
            page.bootable() || page.timeout_ms().is_some(),
            "{page:?} is neither somewhere the device may come up nor a transient with a \
             lifetime"
        );
    }
}

const SCREEN: [SurfaceRole; MAX_LIGHTS] = [SurfaceRole::Screen, SurfaceRole::Absent];

fn lap(board: Backed) -> Vec<PageId> {
    let mut walked = Vec::new();
    let mut page = PageId::Input;
    for _ in 0..PageId::ALL.len() {
        page = page.next_page(board, SCREEN);
        if page == PageId::Input {
            break;
        }
        walked.push(page);
    }
    walked
}

#[test]
fn one_lap_visits_exactly_the_pages_the_board_backs() {
    let board = |motion: bool, audio: bool, playback: bool, camera: bool, network: bool| Backed {
        files: false,
        motion: motion.then_some(MotionCapabilities::EMPTY),
        audio,
        playback,
        camera,
        network,
        recording: false,
    };
    let bare = [
        PageId::Env,
        PageId::Clock,
        PageId::System,
        PageId::Text,
        PageId::Widgets,
        PageId::Advanced,
        PageId::Feedback,
        PageId::Extended,
        PageId::Chart,
        PageId::Data,
        PageId::Planner,
        PageId::Records,
        PageId::List,
        PageId::Scroll,
        PageId::Lighting,
        PageId::Menu,
    ];
    assert_eq!(lap(Backed::NONE), bare);
    assert_eq!(
        lap(board(true, false, false, false, false)),
        [
            PageId::Attitude,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
    assert_eq!(
        lap(board(false, true, false, false, false)),
        [
            PageId::Audio,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
    assert_eq!(
        lap(board(false, false, true, false, false)),
        [
            PageId::Speaker,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
    assert_eq!(
        lap(board(false, false, false, true, false)),
        [
            PageId::Camera,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
    assert_eq!(
        lap(board(false, false, false, false, true)),
        [
            PageId::Network,
            PageId::Http,
            PageId::Server,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
    assert_eq!(
        lap(board(true, true, true, true, true)),
        [
            PageId::Attitude,
            PageId::Audio,
            PageId::Speaker,
            PageId::Camera,
            PageId::Network,
            PageId::Http,
            PageId::Server,
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu
        ]
    );
}

#[test]
fn a_lamp_role_gates_the_rgb_page_and_a_screen_role_gates_lighting() {
    let lamp = [SurfaceRole::Lamp, SurfaceRole::Absent];
    assert!(PageId::Lighting.is_backed(Backed::NONE));
    assert!(!PageId::Lighting.is_available(Backed::NONE, lamp));
    assert!(PageId::Rgb.is_available(Backed::NONE, lamp));
    assert!(!PageId::Rgb.is_available(Backed::NONE, SCREEN));
    let walked = lap(Backed::NONE);
    assert_eq!(
        walked,
        [
            PageId::Env,
            PageId::Clock,
            PageId::System,
            PageId::Text,
            PageId::Widgets,
            PageId::Advanced,
            PageId::Feedback,
            PageId::Extended,
            PageId::Chart,
            PageId::Data,
            PageId::Planner,
            PageId::Records,
            PageId::List,
            PageId::Scroll,
            PageId::Lighting,
            PageId::Menu,
        ]
    );
}

#[test]
fn every_page_the_board_can_back_is_shown_on_the_way_round() {
    for (motion, audio, playback, camera, network) in [
        (false, false, false, false, false),
        (true, false, false, false, false),
        (false, true, false, false, false),
        (false, false, true, false, false),
        (false, false, false, true, false),
        (false, false, false, false, true),
        (true, true, true, true, true),
        (false, true, true, true, true),
        (true, false, false, true, true),
        (true, true, true, true, false),
    ] {
        let wired = Backed {
            files: false,
            motion: motion.then_some(MotionCapabilities::EMPTY),
            audio,
            playback,
            camera,
            network,
            recording: false,
        };
        let cycle: Vec<PageId> = PageId::ALL
            .into_iter()
            .filter(|page| page.timeout_ms().is_none())
            .collect();
        let backed: Vec<PageId> = cycle
            .iter()
            .copied()
            .filter(|page| page.is_available(wired, SCREEN))
            .collect();
        assert!(
            !backed.is_empty(),
            "Input needs no capability, so there is always somewhere to go"
        );
        for start in cycle {
            let start_is_backed = backed.contains(&start);
            let mut seen = Vec::new();
            let mut page = start;
            for _ in 0..backed.len() {
                page = page.next_page(wired, SCREEN);
                seen.push(page);
            }
            let mut expected = backed.clone();
            let mut walked = seen.clone();
            expected.sort_by_key(|page| page.code());
            walked.sort_by_key(|page| page.code());
            assert_eq!(
                walked, expected,
                "a full turn from {start:?} did not visit each backed page once \
                 (motion={motion} audio={audio} playback={playback} camera={camera} \
                 network={network})"
            );
            if start_is_backed {
                assert_eq!(
                    page, start,
                    "and a full turn from a page the board backs comes back to it, so \
                     the toggle is a cycle rather than a drift"
                );
            } else {
                assert!(
                    backed.contains(&seen[0]),
                    "one tap off {start:?} enters the cycle rather than staying put"
                );
            }
        }
    }
}

#[test]
fn only_the_reading_page_holds_the_light_still() {
    let steady: alloc::vec::Vec<PageId> = PageId::ALL
        .iter()
        .copied()
        .filter(|page| page.steady())
        .collect();
    assert_eq!(
        steady,
        [PageId::Text],
        "a page that breathes must not claim stillness"
    );
}
