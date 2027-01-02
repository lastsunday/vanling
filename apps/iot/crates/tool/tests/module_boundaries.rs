//! The module graph the compiler will not enforce: Rust checks that crates do not form cycles, modules in
//! one crate may. The directions the app's codemap relies on are asserted here, where a stray `use` fails
//! the build instead of quietly reversing an edge the next reader has to rediscover.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("a crate under apps/iot/crates is always four levels below the root")
        .to_path_buf()
}

fn app_src() -> PathBuf {
    repo_root().join("apps/iot/crates/app/src")
}

fn core_src() -> PathBuf {
    repo_root().join("apps/iot/crates/core/src")
}

fn ui_core_src() -> PathBuf {
    repo_root().join("apps/iot/crates/ui-core/src")
}

/// Every crate in the firmware workspace: a bundle or a context declared in one nobody
/// scanned would otherwise be invisible to the fences below.
fn crates_src() -> PathBuf {
    repo_root().join("apps/iot/crates")
}

fn repo_relative(path: &Path) -> String {
    path.strip_prefix(repo_root())
        .expect("every scanned source lives under the repository root")
        .display()
        .to_string()
}

fn ui_src() -> PathBuf {
    ui_core_src().join("ui")
}

fn sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    collect(dir, &mut found);
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
}

fn collect(dir: &Path, found: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).expect("every source directory is readable") {
        let path = entry
            .expect("the source tree does not change while it is read")
            .path();
        if path.is_dir() {
            // A `tests/` directory is a test module's body, the same as a `#[cfg(test)]`
            // item: it may name anything to build a fixture, so it is not part of the graph.
            if path.file_name().is_some_and(|name| name == "tests") {
                continue;
            }
            collect(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            // The same for a file the parent pulls in with `#[cfg(test)] mod tests;`: the
            // marker lives in the parent, so the child would otherwise be scanned whole.
            if path.file_name().is_some_and(|name| name == "tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source file is UTF-8");
            found.push((path, text));
        }
    }
}

fn assert_no_reference(files: Vec<(PathBuf, String)>, forbidden: &[&str]) {
    for (path, text) in files {
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "{} reaches {needle}; that edge is not in the codemap",
                path.display()
            );
        }
    }
}

/// The same sources, shipping code only: every test-only item and every comment is removed. A test may
/// name whatever it likes to build a fixture, and a doc comment may link anywhere; the graph asserted
/// here is the one the compiler sees.
fn shipping_sources(dir: &Path) -> Vec<(PathBuf, String)> {
    sources(dir)
        .into_iter()
        .filter(|(path, _)| {
            path.file_name()
                .is_some_and(|name| name != "test_support.rs")
        })
        .map(|(path, text)| (path, without_comments(&without_tests(&text))))
        .collect()
}

fn shipping_source(path: PathBuf) -> Vec<(PathBuf, String)> {
    let text = std::fs::read_to_string(&path).expect("the scanned source is readable");
    vec![(path, without_comments(&without_tests(&text)))]
}

/// The text with every comment replaced by one space. String and character literals are
/// copied verbatim, so a `//` inside one is not a comment.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                out.push(b' ');
                i = line_end(bytes, i);
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                out.push(b' ');
                i = block_end(bytes, i);
            }
            b'"' => {
                let end = string_end(bytes, i);
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            }
            b'r' => match raw_string_end(bytes, i) {
                Some(end) => {
                    out.extend_from_slice(&bytes[i..end]);
                    i = end;
                }
                None => {
                    out.push(bytes[i]);
                    i += 1;
                }
            },
            b'\'' => {
                let end = char_end(bytes, i);
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).expect("dropping comments leaves valid UTF-8")
}

fn without_tests(text: &str) -> String {
    const MARKS: [&str; 2] = ["#[cfg(test)]", "#[cfg(all(test,"];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, mark)) = MARKS
        .iter()
        .filter_map(|mark| rest.find(mark).map(|at| (at, *mark)))
        .min_by_key(|(at, _)| *at)
    {
        out.push_str(&rest[..at]);
        match item_end(&rest[at + mark.len()..]) {
            Some(end) => rest = &rest[at + mark.len() + end..],
            // An attribute with nothing after it cannot hide anything.
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Where the item after a `#[cfg(test)]` ends: past its `;` for a declaration, past its
/// matching `}` for a body. Braces in strings, characters and comments are not structure.
fn item_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b';' => return Some(i + 1),
            b'{' => {
                let mut depth = 0usize;
                while i < bytes.len() {
                    match bytes[i] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                return Some(i + 1);
                            }
                        }
                        b'/' if bytes.get(i + 1) == Some(&b'/') => {
                            i = line_end(bytes, i);
                            continue;
                        }
                        b'/' if bytes.get(i + 1) == Some(&b'*') => {
                            i = block_end(bytes, i);
                            continue;
                        }
                        b'"' => {
                            i = string_end(bytes, i);
                            continue;
                        }
                        b'r' => {
                            if let Some(end) = raw_string_end(bytes, i) {
                                i = end;
                                continue;
                            }
                        }
                        b'\'' => {
                            i = char_end(bytes, i);
                            continue;
                        }
                        _ => {}
                    }
                    i += 1;
                }
                return None;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => i = line_end(bytes, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = block_end(bytes, i),
            _ => i += 1,
        }
    }
    None
}

fn line_end(bytes: &[u8], i: usize) -> usize {
    bytes[i..]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(bytes.len(), |at| i + at + 1)
}

fn block_end(bytes: &[u8], i: usize) -> usize {
    let mut at = i + 2;
    let mut depth = 1;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if bytes[at..].starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    bytes.len()
}

fn string_end(bytes: &[u8], i: usize) -> usize {
    let mut at = i + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// `Some(end)` only when the `r` at `i` opens a raw string; otherwise the caller reads it
/// as an ordinary identifier byte.
fn raw_string_end(bytes: &[u8], i: usize) -> Option<usize> {
    let mut at = i + 1;
    let mut hashes = 0;
    while bytes.get(at) == Some(&b'#') {
        hashes += 1;
        at += 1;
    }
    if bytes.get(at) != Some(&b'"') {
        return None;
    }
    at += 1;
    while at < bytes.len() {
        if bytes[at] == b'"'
            && bytes[at + 1..]
                .iter()
                .take(hashes)
                .filter(|&&b| b == b'#')
                .count()
                == hashes
        {
            return Some(at + 1 + hashes);
        }
        at += 1;
    }
    Some(bytes.len())
}

/// A character literal ends after its closing quote; a lifetime is left as one byte.
fn char_end(bytes: &[u8], i: usize) -> usize {
    if bytes.get(i + 1) == Some(&b'\\') {
        let mut at = i + 2;
        while at < bytes.len() {
            if bytes[at] == b'\'' {
                return at + 1;
            }
            at += 1;
        }
        return bytes.len();
    }
    if bytes.get(i + 2) == Some(&b'\'') {
        i + 3
    } else {
        i + 1
    }
}

/// Every `.rs` under a service, except the dispatch and the golden tests, which speak
/// for the whole product on purpose.
fn service_sources() -> Vec<(PathBuf, String, String)> {
    let root = app_src().join("services");
    sources(&root)
        .into_iter()
        .filter_map(|(path, text)| {
            let relative = path.strip_prefix(&root).ok()?;
            if relative == Path::new("mod.rs") || relative == Path::new("tests.rs") {
                return None;
            }
            let name = relative
                .iter()
                .next()?
                .to_str()?
                .trim_end_matches(".rs")
                .to_string();
            Some((path, name, text))
        })
        .collect()
}

/// Page code lives in both crates after the shared layer split: the app keeps app-specific
/// page halves and the shared crate carries the extracted declarations.
fn page_sources() -> Vec<(PathBuf, String, String)> {
    let mut found = Vec::new();
    for root in [
        app_src().join("services"),
        ui_core_src().join("shared/pages"),
    ] {
        found.extend(sources(&root).into_iter().filter_map(|(path, text)| {
            let relative = path.strip_prefix(&root).ok()?;
            if relative == Path::new("mod.rs") || relative == Path::new("tests.rs") {
                return None;
            }
            let name = relative
                .iter()
                .next()?
                .to_str()?
                .trim_end_matches(".rs")
                .to_string();
            Some((path, name, text))
        }));
    }
    found
}

#[test]
fn the_network_never_reaches_the_presentation() {
    assert_no_reference(
        sources(&app_src().join("runtime/feature/network")),
        &[
            "crate::services",
            "crate::render",
            "crate::runtime::coordinator",
        ],
    );
}

#[test]
fn the_presentation_never_reaches_the_radio() {
    let src = app_src();
    let mut files = sources(&src.join("services"));
    files.extend(sources(&src.join("render")));
    files.extend(sources(&src.join("runtime/feature/playback")));
    files.extend(sources(&src.join("runtime/coordinator")));
    files.extend(sources(&src.join("runtime/workers")));
    for name in ["runtime/feature/input/mod.rs", "state/env.rs"] {
        let path = src.join(name);
        let text = std::fs::read_to_string(&path).expect("the file is part of the app");
        files.push((path, text));
    }
    assert_no_reference(files, &["crate::runtime::feature::network"]);
}

/// Probes are the bodies of separate binaries; the panel replay is a feature of the product
/// entry, not a second entry point.
#[test]
fn probes_stay_out_of_the_product_path() {
    let src = app_src();
    let probes = src.join("bench/probe");
    let product: Vec<_> = sources(&src)
        .into_iter()
        .filter(|(path, _)| !path.starts_with(&probes) && !path.starts_with(src.join("bin")))
        .collect();
    assert_no_reference(product, &["bench::probe", "probe::"]);
}

/// The bench is a harness, not a layer: only the product entry names `bench::run`, and only under the
/// `panel-bench` feature. It used to be the other way round too — `lib` registered the replay's system
/// and the network worker asked it for a build credential — which put it in the product path.
#[test]
fn the_bench_is_reached_only_by_its_own_entry() {
    let src = app_src();
    let bench = src.join("bench");
    let bins = src.join("bin");
    let entry = src.join("main.rs");
    let product: Vec<_> = shipping_sources(&src)
        .into_iter()
        .filter(|(path, _)| !path.starts_with(&bench) && !path.starts_with(&bins) && path != &entry)
        .collect();
    assert_no_reference(product, &["crate::bench", "bench::"]);

    let callers: Vec<_> = shipping_sources(&src)
        .into_iter()
        .filter(|(_, text)| text.contains("bench::run"))
        .map(|(path, _)| path)
        .collect();
    assert_eq!(
        callers,
        vec![entry],
        "something besides the product entry reaches the bench"
    );
}

#[test]
fn the_core_never_knows_the_app() {
    assert_no_reference(
        sources(&repo_root().join("apps/iot/crates/core/src")),
        &["iot_app"],
    );
}

#[test]
fn the_pixel_layer_names_no_product() {
    assert_no_reference(
        sources(&ui_src()),
        &[
            "iot_app",
            "PageId",
            "FrameSnapshot",
            "NetworkView",
            "vanling",
        ],
    );
}

#[test]
fn a_service_does_not_import_another_service() {
    let prefix = "crate::services::";
    for (path, name, text) in service_sources() {
        let text = without_comments(&without_tests(&text));
        let mut rest = text.as_str();
        while let Some(at) = rest.find(prefix) {
            rest = &rest[at + prefix.len()..];
            let other: String = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            assert!(
                other.is_empty()
                    || other == name
                    || matches!(
                        other.as_str(),
                        "scrolls" | "gesture" | "ScrollPage" | "LocalPage"
                    ),
                "{} reaches crate::services::{other}; a service's directory is its own slice",
                path.display()
            );
        }
    }
}

/// `services/` holds two things and nothing else: a page, which draws and translates its own
/// gestures, and a service, which runs the device. A third kind of module is a bucket that
/// grew a vocabulary of its own.
#[test]
fn every_service_module_is_a_page_or_a_service() {
    let root = app_src().join("services");
    for (path, _, text) in service_sources() {
        let relative = path.strip_prefix(&root).expect("scanned under services/");
        let depth = relative.components().count();
        let top_level =
            depth == 1 || (depth == 2 && relative.file_name().is_some_and(|n| n == "mod.rs"));
        if !top_level {
            continue;
        }
        let text = without_comments(&without_tests(&text));
        // The runtime's own tables sit beside the pages: the page layer's on and off faces,
        // one order for the gesture layers, and the suites' shared harness.
        if matches!(
            relative.file_name().and_then(|n| n.to_str()),
            Some("localpage.rs" | "localpage_off.rs" | "gesture.rs" | "testkit.rs")
        ) {
            continue;
        }
        assert!(
            text.contains("impl super::LocalPage for")
                || text.contains("impl LocalPage for")
                || text.contains("impl super::Service for")
                || text.contains("impl Service for")
                || text.contains("pub use iot_ui_core::shared::pages::"),
            "{} is neither a page nor a service",
            path.display()
        );
    }
}

/// The page's face is not a source layer: the frame's own hits carry the role, and the shared
/// resolver turns one gesture into the intent the page handles.
#[test]
fn local_page_keeps_no_source_layer() {
    let text = std::fs::read_to_string(ui_core_src().join("shared/pages/layer.rs"))
        .expect("the page's face is readable");
    let text = without_comments(&without_tests(&text));
    let start = text
        .find("pub trait LocalPage")
        .expect("LocalPage is the page's face");
    let end = item_end(&text[start..]).expect("a trait has a body");
    let body = &text[start..start + end];
    for needle in [
        "GestureLayers",
        "fn sources(",
        "Scroller",
        "fn modal",
        "fn held",
    ] {
        assert!(
            !body.contains(needle),
            "LocalPage names {needle}; the page's face is not a source layer"
        );
    }
}

/// The gesture order is the frame's, not a trait a page opts into: the tree's own stacking
/// answers which control a finger reached, and `gesture::claim` reads it once.
#[test]
fn the_gesture_order_is_written_once() {
    for (path, _, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        assert!(
            !text.contains("GestureLayers") && !text.contains("fn sources("),
            "{}: the gesture layers are a trait again",
            path.display()
        );
        assert!(
            !text.contains("fn layer(") && !text.contains("gesture::sample"),
            "{}: a page writes the gesture order; the frame already has it",
            path.display()
        );
    }
    let dispatch = std::fs::read_to_string(ui_core_src().join("shared/pages/layer.rs"))
        .expect("the page dispatch is readable");
    assert_eq!(
        without_comments(&without_tests(&dispatch))
            .matches("gesture::claim(")
            .count(),
        1,
        "the one-source order is the scroll host's input stage, written once"
    );
    let gesture = std::fs::read_to_string(ui_core_src().join("shared/pages/gesture.rs"))
        .expect("the gesture order is readable");
    assert_eq!(
        without_comments(&without_tests(&gesture))
            .matches("pub fn claim(")
            .count(),
        1,
        "the order is written once, in shared/pages/gesture.rs"
    );
}

/// A page reads no raw event: the frame's hits carry the role, and the shared
/// resolver turns one gesture into the intent the page handles.
#[test]
fn a_page_reads_no_raw_event() {
    for (path, _, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        if !text.contains("impl LocalPage for") && !text.contains("impl super::LocalPage for") {
            continue;
        }
        if text.contains("fn on_input(") || text.contains("fn on_target(") {
            continue;
        }
        assert!(
            !text.contains("fn layer("),
            "{}: a page body keeps its own input layer",
            path.display()
        );
        assert!(
            !text.contains("GestureEvent::") && !text.contains("impl GestureSource for"),
            "{}: a page reads or implements raw input; move it into the shared resolver",
            path.display()
        );
    }
}

/// A page names the component, not its hit geometry: the widget declares its own tag, role and
/// painter, so the only role match left is the resolver manifest.
#[test]
fn a_page_does_not_wire_a_component_by_hand() {
    for (path, _, text) in page_sources() {
        if path.ends_with("gesture.rs") {
            continue;
        }
        let text = without_comments(&without_tests(&text));
        assert!(
            !text.contains("role::"),
            "{}: the page names a role; declare it in the widget",
            path.display()
        );
        assert!(
            !text.contains(".interact("),
            "{}: the page wires a hit; declare it in the widget",
            path.display()
        );
    }
}

/// The frame's palette is looked up once per declaration, by `page::theme` or `paint`; a page
/// that writes `Theme::of` inside a painter is repeating the lookup the helper already did.
#[test]
fn a_page_reads_its_theme_through_the_furniture() {
    let mut raw = Vec::new();
    for (path, name, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        assert!(
            !text.contains("Theme::of("),
            "{}: theme lookup belongs to page::theme or paint",
            path.display()
        );
        if text.contains("ui.custom(") || text.contains("ui.custom_state(") {
            raw.push(name);
        }
    }
    raw.sort();
    raw.dedup();
    assert!(
        raw.is_empty(),
        "a self-painted leaf goes through paint; raw painters: {raw:?}"
    );
}

/// A float is a plane the frame orders, not a page saying it is modal: `z_index` on the node
/// is the one answer, and no page may bring back a `modal` flag or an `overlay()` hook.
#[test]
fn a_float_is_ordered_by_its_z_index() {
    let source = std::fs::read_to_string(ui_core_src().join("shared/ui/foundation/role.rs"))
        .expect("the gesture roles are readable");
    assert!(
        !without_comments(&source).contains("fn overlay("),
        "the roles answer overlay(); the frame's z order is the one answer"
    );
    for (path, _, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        assert!(
            !text.contains("fn overlay(&self) -> bool") && !text.contains(".modal()"),
            "{}: a page answers overlay() or asks for a modal layer; declare `.z_index()`",
            path.display()
        );
    }
    let measure = std::fs::read_to_string(ui_core_src().join("ui/layout/measure.rs"))
        .expect("the layout is readable");
    assert!(
        without_comments(&measure).contains("z_index"),
        "the hit order does not read the node's z_index"
    );
}

/// Focus is one slot the frame names, not a bool every field carries: two fields with their own
/// flag can both paint focused.
#[test]
fn a_field_does_not_carry_its_own_focus() {
    for name in ["field.rs", "search_field.rs"] {
        let text = std::fs::read_to_string(ui_core_src().join("shared/ui/widgets").join(name))
            .expect("a field widget is readable");
        let text = without_comments(&without_tests(&text));
        assert!(
            !text.contains("focused: bool"),
            "{name}: a private focus flag is a second focus source"
        );
        assert!(
            text.contains("ui.is_focused("),
            "{name}: the field does not ask the frame who has focus"
        );
    }
}

/// The board's input path reports contacts; the product turns them into gestures. A board that
/// names the recognizer is classifying again, which is the edge C0 removed.
#[test]
fn the_board_reports_contacts_and_the_product_names_gestures() {
    for (path, text) in sources(&repo_root().join("apps/iot/crates/bsp-esp/src")) {
        assert!(
            !text.contains("TouchGestures"),
            "{}: the board names the recognizer; install `PassThrough` instead",
            path.display()
        );
    }
    let input = std::fs::read_to_string(app_src().join("runtime/feature/input/mod.rs"))
        .expect("the input task is readable");
    assert!(
        without_comments(&without_tests(&input)).contains("TouchGestures"),
        "the input task does not own gesture recognition"
    );
    let core = std::fs::read_to_string(ui_core_src().join("drivers/input/mod.rs"))
        .expect("the core input module is readable");
    assert!(
        !without_comments(&without_tests(&core)).contains("struct TouchGestures"),
        "the recognizer is back in core; it belongs to the product"
    );
    let recognize =
        std::fs::read_to_string(ui_core_src().join("shared/ui/interaction/recognize/mod.rs"))
            .expect("the recognizer is readable");
    assert!(
        without_comments(&without_tests(&recognize)).contains("pub struct TouchGestures"),
        "the product no longer owns the recognizer"
    );
}

/// The Menu's demo pages are UI examples: their verbs settle in the input path, and nothing
/// they declare runs the device.
#[test]
fn the_section_ui_demos_leave_apply_empty() {
    const DEMOS: [&str; 9] = [
        "advanced", "planner", "records", "feedback", "extended", "data", "widgets", "list", "text",
    ];
    for (path, name, text) in page_sources() {
        if !DEMOS.contains(&name.as_str()) {
            continue;
        }
        let text = without_comments(&without_tests(&text));
        if text.contains("pub use iot_ui_core::shared::pages::") && !text.contains("impl ") {
            continue;
        }
        let Some(start) = text
            .find("impl super::Service for")
            .or_else(|| text.find("impl Service for"))
        else {
            assert!(
                text.contains("impl LocalPage for") || text.contains("impl super::LocalPage for"),
                "{} is a demo with neither a body nor an empty service",
                path.display()
            );
            continue;
        };
        let end = start + item_end(&text[start..]).expect("an impl has a body");
        let body = &text[start..end];
        let open = body.find('{').expect("an impl has a body");
        let inner = body[open + 1..body.rfind('}').expect("an impl closes")].trim();
        assert!(
            inner.is_empty(),
            "{}: the demo's apply is not empty: {inner}",
            path.display()
        );
    }
}

/// `apply` answers one intent with values the message already carried. A box read there would
/// be geometry the page was never measured for, which is what `remeasure` is.
#[test]
fn apply_never_reads_the_layout() {
    for (path, _, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        if !text.contains("impl super::Service for") && !text.contains("impl Service for") {
            continue;
        }
        let mut rest = text.as_str();
        while let Some(at) = rest.find("fn apply(") {
            rest = &rest[at + "fn apply(".len()..];
            let end = rest.find(") ->").expect("an apply declares its result");
            let params: Vec<&str> = rest[..end]
                .split(',')
                .map(str::trim)
                .filter(|param| !param.is_empty())
                .collect();
            assert_eq!(
                params.len(),
                3,
                "{}: apply takes the intent and the state, nothing else",
                path.display()
            );
            assert!(
                !rest[..end].contains("Layout"),
                "{}: apply takes a layout; the intent already carries the box",
                path.display()
            );
        }
    }
}

/// The intent carries the box: a hosted page never measures a control for input, and the
/// `remeasure` hook belongs to the scroll host. Only a page that owns its scroll names a
/// layout.
#[test]
fn a_hosted_page_takes_its_boxes_from_the_intent() {
    for (path, _, text) in page_sources() {
        let text = without_comments(&without_tests(&text));
        if !text.contains("impl LocalPage for") && !text.contains("impl super::LocalPage for") {
            continue;
        }
        if text.contains("fn on_input(") || text.contains("fn on_target(") {
            continue;
        }
        assert!(
            !text.contains("fn remeasure("),
            "{}: a page body measures a box; the intent carries it",
            path.display()
        );
        assert!(
            !text.contains("Layout"),
            "{}: a page body names the layout; take the box from the intent",
            path.display()
        );
    }
}

/// A controller owns a finger and a view value. The device state belongs to the page, and the
/// box arrives with the intent, so the shared controls name neither.
#[test]
fn a_controller_reads_no_page_state() {
    let mut files = shipping_sources(&ui_core_src().join("shared/ui/widgets"));
    files.extend(shipping_source(
        ui_core_src().join("shared/ui/widgets/keyboard/mod.rs"),
    ));
    files.extend(shipping_source(
        ui_core_src().join("shared/ui/interaction/controller.rs"),
    ));
    for (path, text) in files {
        if !text.contains("impl Controller for") && !text.contains("pub trait Controller") {
            continue;
        }
        for needle in ["DeviceState", "Layout", "BusinessIntent"] {
            assert!(
                !text.contains(needle),
                "{}: a controller names {needle}; it owns a finger and a view value only",
                path.display()
            );
        }
    }
}

/// The shared vocabulary paints for every page but names none: a page's drawing is its own.
#[test]
fn the_shared_vocabulary_names_no_page() {
    let mut files = shipping_sources(&ui_core_src().join("shared/ui"));
    files.extend(shipping_source(ui_core_src().join("shared/page.rs")));
    files.extend(shipping_source(ui_core_src().join("shared/surface.rs")));
    assert_no_reference(
        files,
        &[
            "crate::services",
            "PageId",
            "NetworkView",
            "Entry::",
            "SetupWait",
        ],
    );
}

/// Words are the floor: every bucket may read them, and they read none.
#[test]
fn the_i18n_stays_a_leaf() {
    assert_no_reference(
        shipping_sources(&ui_core_src().join("shared/i18n")),
        &[
            "crate::shared::intent",
            "crate::shared::model",
            "crate::shared::page",
            "crate::shared::route",
            "crate::shared::snapshot",
            "crate::shared::surface",
            "crate::shared::ui",
        ],
    );
}

/// A component that read frame data would be a page.
#[test]
fn the_ui_stays_below_frame_data() {
    assert_no_reference(
        shipping_sources(&ui_core_src().join("shared/ui")),
        &[
            "crate::shared::snapshot",
            "crate::shared::page",
            "crate::shared::surface",
        ],
    );
}

#[test]
fn the_worker_handles_compile_without_the_radio() {
    let runtime =
        std::fs::read_to_string(app_src().join("runtime/mod.rs")).expect("the runtime module");
    let lines: Vec<_> = runtime.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.trim() == "pub mod workers;")
        .expect("the runtime declares the worker handles");
    assert!(
        !lines[at.saturating_sub(1)..at]
            .iter()
            .any(|line| line.trim_start().starts_with("#[cfg")),
        "the handles are the bench/worker boundary; gating them on wifi removes them from the host build"
    );

    let feature = std::fs::read_to_string(app_src().join("runtime/feature/mod.rs"))
        .expect("the feature module");
    let lines: Vec<_> = feature.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.trim() == "pub mod network;")
        .expect("the feature module declares the network worker");
    assert!(
        lines[at.saturating_sub(1)..at]
            .iter()
            .any(|line| line.trim_start().starts_with("#[cfg")),
        "the network worker is the radio; a host build must not compile it"
    );
}

#[test]
fn the_worker_handles_never_reach_a_worker() {
    assert_no_reference(
        sources(&app_src().join("runtime/workers")),
        &[
            "crate::runtime::feature",
            "crate::services",
            "crate::render",
            "crate::runtime::coordinator",
        ],
    );
}

/// The whole point of the entry's `Runtime` is that nothing below can name it: a handle that
/// arrives through a module path is the implicit input this crate spent a refactor removing.
#[test]
fn nothing_below_the_entry_names_the_runtime() {
    let root = app_src();
    let mut files = Vec::new();
    for dir in [
        "runtime/coordinator",
        "runtime/feature",
        "runtime/workers",
        "render",
        "services",
        "state",
    ] {
        files.extend(shipping_sources(&root.join(dir)));
    }
    assert_no_reference(files, &["runtime::Runtime"]);
}

/// The name a line declares, when it declares a struct.
fn declared_struct_name(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    while let Some(word) = words.next() {
        if word == "struct" {
            let name = words.next()?;
            return name.trim_end_matches('{').split('<').next();
        }
    }
    None
}

/// A name ending in `Ctx`/`Context` claims its fields belong together because one boundary
/// fixes them, not because a call site needed them. Every such type is listed, so the next one
/// has to argue for itself rather than collect a signature's leftovers.
#[test]
fn context_types_live_only_at_boundaries() {
    let mut found = Vec::new();
    for (path, text) in shipping_sources(&crates_src()) {
        for line in text.lines() {
            let Some(name) = declared_struct_name(line) else {
                continue;
            };
            if name.ends_with("Ctx") || name.ends_with("Context") {
                found.push(format!("{}: {name}", repo_relative(&path)));
            }
        }
    }
    assert_eq!(
        found,
        [
            "apps/iot/crates/app/src/runtime/feature/network/mod.rs: NetCtx",
            "apps/iot/crates/ui-core/src/shared/snapshot/page.rs: PageContext",
            "apps/iot/crates/ui-core/src/surface.rs: ScreenContext",
        ],
        "a context's fields are fixed by the boundary it crosses, not by its caller"
    );
}

/// A bundle earns its name where its values are gathered: the file that declares it and the
/// entry that knows all of them. A third site is how `Frame` returned — a signature's
/// arguments repackaged mid-chain, as opaque there as the parameters it replaced.
#[test]
fn a_bundle_is_built_where_it_is_owned() {
    let owned: &[(&str, &[&str])] = &[
        (
            "BootFacts",
            &["apps/iot/crates/app/src/runtime/feature/network/safe.rs"],
        ),
        ("Io", &["apps/iot/crates/app/src/lib.rs"]),
        ("NetCtx", &["apps/iot/crates/app/src/main.rs"]),
        (
            "ScreenContext",
            &[
                "apps/iot/crates/app/src/bin/host-smoke/board.rs",
                "apps/iot/crates/bsp-esp/src/virtual_components/screen/paint.rs",
                "apps/iot/crates/ui-core/src/surface.rs",
            ],
        ),
        (
            "Wiring",
            &[
                "apps/iot/crates/app/src/bin/host-smoke/main.rs",
                "apps/iot/crates/app/src/lib.rs",
                "apps/iot/crates/app/src/main.rs",
            ],
        ),
    ];
    for (name, allowed) in owned {
        let literal = format!("{name} {{");
        let mut sites = Vec::new();
        for (path, text) in shipping_sources(&crates_src()) {
            if text.lines().any(|line| {
                line.contains(&literal) && !line.contains("struct ") && !line.contains("impl ")
            }) {
                sites.push(repo_relative(&path));
            }
        }
        sites.sort();
        sites.dedup();
        assert_eq!(
            sites, *allowed,
            "{name} is built away from the files that own it"
        );
    }
}

/// One global per entry is the budget: a `static` here is how a handle becomes implicit again.
#[test]
fn the_runtime_holds_no_module_level_state() {
    fn declares_a_static(line: &str) -> bool {
        for word in line.split_whitespace() {
            match word {
                "pub" | "pub(crate)" | "pub(super)" => {}
                other => return other == "static",
            }
        }
        false
    }

    for (path, text) in shipping_sources(&app_src().join("runtime")) {
        if let Some((index, _)) = text
            .lines()
            .enumerate()
            .find(|(_, line)| declares_a_static(line))
        {
            panic!(
                "{}:{} declares module-level state; the entry builds it and passes it down",
                path.display(),
                index + 1
            );
        }
    }
}

/// The ring counts what it refused and a frame reads that once, at the drain; a second reader
/// would give the number a second meaning.
#[test]
fn the_refusal_count_is_read_where_the_ring_is_drained() {
    let root = app_src();
    let mut readers = Vec::new();
    for (path, text) in shipping_sources(&root) {
        if text.contains("dropped_count") {
            readers.push(
                path.strip_prefix(&root)
                    .expect("every scanned source is under the app root")
                    .display()
                    .to_string(),
            );
        }
    }
    assert_eq!(
        readers,
        vec![
            "bin/host-smoke/scenario.rs".to_string(),
            "runtime/coordinator/systems/mod.rs".to_string(),
            "runtime/feature/input/mod.rs".to_string(),
        ],
        "the refusal count belongs to the ring and is folded once per frame"
    );
}

#[test]
fn the_page_table_is_a_leaf() {
    assert_no_reference(
        shipping_sources(&ui_core_src().join("shared/route")),
        &[
            "crate::state",
            "crate::render",
            "crate::shared::snapshot",
            "crate::services",
        ],
    );
}

#[test]
fn intents_name_what_is_asked_and_not_what_answers_it() {
    assert_no_reference(
        shipping_sources(&ui_core_src().join("shared/intent")),
        &[
            "crate::shared::route",
            "crate::render",
            "crate::shared::snapshot",
            "crate::services",
            "crate::state",
        ],
    );
}

#[test]
fn state_neither_draws_nor_snapshots_itself() {
    assert_no_reference(
        shipping_sources(&app_src().join("state")),
        &["crate::render", "crate::shared::snapshot"],
    );
}

/// The read side is what the coordinator and the renderers hold; every write goes through
/// `manager/write.rs`. A getter that reached a page or the gesture table would make the half
/// that only reads depend on the half that answers.
#[test]
fn the_state_read_side_stays_a_reader() {
    assert_no_reference(
        shipping_source(app_src().join("state/manager/mod.rs")),
        &["crate::shared::intent"],
    );
    // The read side owns the container and never one page: a getter that named a page would
    // make the half that only reads depend on the half that answers.
    for (path, text) in shipping_source(app_src().join("state/manager/mod.rs")) {
        let mut rest = text.as_str();
        while let Some(at) = rest.find("crate::services") {
            rest = &rest[at..];
            assert!(
                rest.starts_with("crate::services::Services"),
                "{} reaches {rest:.40}; the read side may name only the container",
                path.display()
            );
            rest = &rest["crate::services".len()..];
        }
    }
}

#[test]
fn translation_dispatches_without_naming_page_geometry() {
    assert_no_reference(
        shipping_source(app_src().join("services/mod.rs")),
        &["keyboard::", "Band::", "controls::", "Confirm"],
    );
}

#[test]
fn drivers_never_reach_up() {
    let src = core_src().join("drivers");
    // A product page can only reach a driver by naming a variant, so that is the token to
    // forbid.
    let upward = &["iot_app", "PageId::", "FrameSnapshot"];
    let mut plain = Vec::new();
    let mut surface = Vec::new();
    for (path, text) in shipping_sources(&src) {
        if path == src.join("surface.rs") {
            surface.push((path, text));
        } else {
            plain.push((path, text));
        }
    }
    assert_no_reference(plain, upward);
    assert_no_reference(surface, upward);
}

#[test]
fn the_frame_snapshot_without_drawing() {
    assert_no_reference(
        shipping_source(ui_core_src().join("shared/snapshot/mod.rs")),
        &["crate::render"],
    );
}

/// The shared half is the leaf: it holds the records every layer reads, so it may not name a
/// layer that reads it. `DeviceState` and the Network draft live here for exactly this
/// reason — when they lived in `state`, the page and the snapshot had to reach back up.
#[test]
fn shared_never_reaches_up() {
    assert_no_reference(
        shipping_sources(&ui_core_src().join("shared")),
        &[
            "crate::state",
            "crate::services",
            "crate::render",
            "crate::runtime",
        ],
    );
}

/// A new bucket is a decision this test asks a reader to make on purpose.
#[test]
fn the_shared_buckets_are_the_ten_the_taxonomy_names() {
    let shared = ui_core_src().join("shared");
    let mut found: Vec<String> = std::fs::read_dir(&shared)
        .expect("the shared directory is readable")
        .map(|entry| {
            entry
                .expect("the source tree does not change while it is read")
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .expect("every entry is UTF-8")
                .trim_end_matches(".rs")
                .to_string()
        })
        .filter(|name| name != "mod")
        .collect();
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        [
            "i18n", "intent", "model", "page", "pages", "route", "service", "snapshot", "surface",
            "text", "ui"
        ],
        "shared/ is one bucket per change reason; a new one must say why it is not a page's"
    );
}

/// A bucket with one reader is a page's private vocabulary; `bench`/`bin` do not count.
#[test]
fn every_shared_bucket_has_two_product_readers() {
    let app = app_src();
    let shared = ui_core_src().join("shared");
    let readers: Vec<_> = shipping_sources(&app)
        .into_iter()
        .filter(|(path, _)| {
            !path.starts_with(app.join("bench")) && !path.starts_with(app.join("bin"))
        })
        .chain(shipping_sources(&ui_core_src()))
        .collect();
    for bucket in [
        "i18n", "intent", "model", "page", "pages", "route", "service", "snapshot", "surface", "ui",
    ] {
        let dir = shared.join(bucket);
        let file = shared.join(format!("{bucket}.rs"));
        let own = if dir.is_dir() { dir } else { file };
        let needle = format!("shared::{bucket}");
        let count = readers
            .iter()
            .filter(|(path, text)| !path.starts_with(&own) && text.contains(&needle))
            .count();
        assert!(
            count >= 2,
            "shared/{bucket} has {count} product reader(s); a bucket needs at least two"
        );
    }
}

/// A page draws and translates; it does not run the device. Naming the state layer would put
/// the aggregate back above it, which is the cycle the split removed.
#[test]
fn services_never_reach_up() {
    assert_no_reference(
        shipping_sources(&app_src().join("services")),
        &["crate::state", "crate::render", "crate::runtime"],
    );
}

/// Render reads the shared records and calls the page painter. The coordinator owns the frame
/// order and the manager, so neither belongs to the view.
#[test]
fn render_never_reaches_up() {
    assert_no_reference(
        shipping_sources(&app_src().join("render")),
        &["crate::state", "crate::runtime"],
    );
}

/// A lamp paints one colour. Anything a screen adds on top of that colour, or a page to paint
/// at all, means the lamp slice reached into the screen instead of staying on its own side of
/// the split.
#[test]
fn the_lamp_never_reaches_the_screen() {
    assert_no_reference(
        shipping_sources(&app_src().join("render/lamp")),
        &[
            "crate::services",
            "crate::render::screen",
            "policy",
            "painter",
            "repaint",
            "camera",
        ],
    );
}

/// The shared half is shared: if it named a surface, the two renderers would no longer stand
/// on the same bucket.
#[test]
fn what_every_surface_shares_knows_no_surface() {
    assert_no_reference(
        shipping_sources(&app_src().join("render/engine")),
        &[
            "crate::render::screen",
            "crate::render::lamp",
            "crate::services",
        ],
    );
}
