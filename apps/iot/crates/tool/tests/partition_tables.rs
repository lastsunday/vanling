//! The flash layouts decide which board exposes a recording store, so the C6 table must not
//! carry a recordings partition while the product board keeps its own.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("a crate under apps/iot/crates is always four levels below the root")
        .to_path_buf()
}

fn partitions(board: &str) -> BTreeMap<String, String> {
    let path = repo_root()
        .join("apps/iot/partitions")
        .join(format!("{board}.csv"));
    let text = fs::read_to_string(&path).expect("the board's partition table is readable");
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            (!line.is_empty() && !line.starts_with('#'))
                .then(|| line.split(',').map(str::trim).collect::<Vec<_>>())
        })
        .filter_map(|fields| {
            let [name, kind, subtype, offset, size, flags] = fields.as_slice() else {
                return None;
            };
            (name != &"Name").then(|| {
                (
                    name.to_string(),
                    format!("{kind},{subtype},{offset},{size},{flags}"),
                )
            })
        })
        .collect()
}

#[test]
fn only_the_product_board_carries_a_recording_partition() {
    let c6 = partitions("esp32c6-devkitc-1");
    assert!(c6.contains_key("creds"), "the C6 still stores networks");
    assert!(
        !c6.contains_key("recordings"),
        "the C6 has no microphone and must not expose recording: {c6:?}"
    );

    let s3 = partitions("lckfb-szpi-esp32s3");
    assert!(
        s3.contains_key("recordings"),
        "the product board keeps its recording partition: {s3:?}"
    );
}
