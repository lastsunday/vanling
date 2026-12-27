use super::*;
use alloc::vec::Vec;

fn walk(codes: u8, poll_ms: u64) -> Vec<CornerStep> {
    let mut sweep = CornerSweep::new(codes);
    let mut steps = Vec::new();
    let mut now = 0;
    loop {
        let step = sweep.step(now);
        let done = step == CornerStep::Done;
        steps.push(step);
        if done {
            return steps;
        }
        now += poll_ms;
    }
}

#[test]
fn every_code_is_written_and_read_in_order() {
    let steps = walk(8, CAPTURE_MS);
    let written: Vec<u8> = steps
        .iter()
        .filter_map(|s| match s {
            CornerStep::Write(code) => Some(*code),
            _ => None,
        })
        .collect();
    assert_eq!(written, alloc::vec![0, 1, 2, 3, 4, 5, 6, 7]);
    let read: Vec<u8> = steps
        .iter()
        .filter_map(|s| match s {
            CornerStep::Read(code) => Some(*code),
            _ => None,
        })
        .collect();
    assert_eq!(read, alloc::vec![0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn a_code_is_read_only_after_it_has_settled() {
    let mut sweep = CornerSweep::new(2);
    assert_eq!(sweep.step(0), CornerStep::Write(0));
    assert_eq!(sweep.step(1), CornerStep::Settling);
    assert_eq!(sweep.step(CORNER_SETTLE_MS - 1), CornerStep::Settling);
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Read(0));
}

#[test]
fn a_read_is_followed_by_the_next_code_not_another_read() {
    let mut sweep = CornerSweep::new(3);
    assert_eq!(sweep.step(0), CornerStep::Write(0));
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Read(0));
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Write(1));
    assert_eq!(sweep.step(CORNER_SETTLE_MS * 2), CornerStep::Read(1));
    assert_eq!(sweep.step(CORNER_SETTLE_MS * 2), CornerStep::Write(2));
    assert_eq!(sweep.step(CORNER_SETTLE_MS * 3), CornerStep::Read(2));
    assert_eq!(sweep.step(CORNER_SETTLE_MS * 3), CornerStep::Done);
}

#[test]
fn done_is_reported_once_and_never_repeats() {
    let mut sweep = CornerSweep::new(1);
    assert_eq!(sweep.step(0), CornerStep::Write(0));
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Read(0));
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Done);
    assert_eq!(sweep.step(CORNER_SETTLE_MS), CornerStep::Done);
}

#[test]
fn a_part_with_no_codes_finishes_on_the_first_poll() {
    let mut sweep = CornerSweep::new(0);
    assert_eq!(sweep.step(0), CornerStep::Done);
}

#[test]
fn a_clock_that_goes_backwards_waits_rather_than_reading_early() {
    let mut sweep = CornerSweep::new(2);
    assert_eq!(sweep.step(10_000), CornerStep::Write(0));
    assert_eq!(sweep.step(0), CornerStep::Settling);
    assert_eq!(sweep.step(12_999), CornerStep::Settling);
    assert_eq!(sweep.step(13_000), CornerStep::Read(0));
}

#[test]
fn every_read_follows_its_own_write_by_a_full_settle() {
    let mut sweep = CornerSweep::new(8);
    let mut now = 0;
    let mut written_at: Option<u64> = None;
    let mut reads = 0;
    loop {
        match sweep.step(now) {
            CornerStep::Write(code) => {
                assert_eq!(code, reads, "codes are written in order");
                written_at = Some(now);
            }
            CornerStep::Read(code) => {
                assert_eq!(code, reads, "codes are read in order");
                let gap = now - written_at.expect("a code is written before it is read");
                assert!(
                    gap >= CORNER_SETTLE_MS,
                    "code {code} read after only {gap} ms"
                );
                reads += 1;
            }
            CornerStep::Done => break,
            CornerStep::Settling => {}
        }
        now += CAPTURE_MS;
    }
    assert_eq!(reads, 8);
}
