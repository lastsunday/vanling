//! Measures the TF recording store on the S3: start, batching appends, reopen, playback reads and delete.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use embassy_time::Instant;
use iot_bsp_esp::components::sdcard::SdCard;
use iot_core::drivers::recording::{RecordError, Recording, TfStore};

const FRAMES: usize = 200;
const FRAME_BYTES: usize = 80;
const FRAME_MS: u32 = 20;

fn frame_data(index: usize, out: &mut [u8; FRAME_BYTES]) {
    out[0] = index as u8;
    for (offset, byte) in out.iter_mut().enumerate().skip(1) {
        *byte = (index as u8).wrapping_mul(31).wrapping_add(offset as u8);
    }
}

fn aligned_frame() -> usize {
    (2 + FRAME_BYTES).next_multiple_of(4)
}

pub fn measure(
    sdhost: esp_hal::peripherals::SDHOST<'static>,
    clk: esp_hal::peripherals::GPIO47<'static>,
    cmd: esp_hal::peripherals::GPIO48<'static>,
    data0: esp_hal::peripherals::GPIO21<'static>,
) {
    let card = SdCard::new(sdhost, clk, cmd, data0);
    if let Err(error) = run(card) {
        log::error!("[RECPROBE] failed: {error}");
    }
    log::info!("[RECPROBE] probe done");
}

fn run(card: SdCard) -> Result<(), String> {
    let open_start = Instant::now();
    let mut store = TfStore::open(card).map_err(|error| format!("open store: {error:?}"))?;
    log::info!(
        "[RECPROBE] open={} us slots={} existing={}",
        open_start.elapsed().as_micros(),
        store.slots(),
        store.recordings().len()
    );
    let leftovers: Vec<u8> = store
        .recordings()
        .into_iter()
        .filter(is_probe_recording)
        .map(|r| r.id)
        .collect();
    for id in leftovers {
        let _ = store.delete(id);
    }
    let before: Vec<u8> = store.recordings().iter().map(|r| r.id).collect();

    let start = Instant::now();
    let id = store.start().map_err(|error| format!("start: {error:?}"))?;
    log::info!(
        "[RECPROBE] start={} us id={id}",
        start.elapsed().as_micros()
    );

    let mut packet = [0u8; FRAME_BYTES];
    let append_start = Instant::now();
    let mut slowest = 0u64;
    for index in 0..FRAMES {
        frame_data(index, &mut packet);
        let call = Instant::now();
        if let Err(error) = store.append(&packet, FRAME_MS) {
            let _ = store.stop();
            let _ = store.delete(id);
            return Err(format!("append {index}: {error:?}"));
        }
        slowest = slowest.max(call.elapsed().as_micros());
    }
    let append_us = append_start.elapsed().as_micros();
    log::info!(
        "[RECPROBE] append frames={FRAMES} frame_bytes={FRAME_BYTES} total={append_us} us slowest={slowest} us",
    );

    match store.delete(id) {
        Err(RecordError::Busy) => {}
        other => {
            let _ = store.stop();
            let _ = store.delete(id);
            return Err(format!("active delete returned {other:?}"));
        }
    }

    let stop = Instant::now();
    let recording = store
        .stop()
        .map_err(|error| format!("stop: {error:?}"))?
        .ok_or_else(|| String::from("stop returned no recording"))?;
    log::info!(
        "[RECPROBE] stop={} us id={} frames={} bytes={} ms={}",
        stop.elapsed().as_micros(),
        recording.id,
        recording.frames,
        recording.bytes,
        recording.ms
    );
    let expected_bytes = (FRAMES * aligned_frame()) as u32;
    if recording.frames != FRAMES as u32
        || recording.bytes != expected_bytes
        || recording.ms != FRAMES as u32 * FRAME_MS
    {
        let _ = store.delete(id);
        return Err(format!("metadata mismatch: {recording:?}"));
    }

    let card = store.into_storage();
    let reopen = Instant::now();
    let mut store = TfStore::open(card).map_err(|error| format!("reopen: {error:?}"))?;
    log::info!(
        "[RECPROBE] reopen={} us count={}",
        reopen.elapsed().as_micros(),
        store.recordings().len()
    );
    let listed = store
        .recording(id)
        .ok_or_else(|| String::from("reopened list lost id"))?;
    if listed != recording {
        let _ = store.delete(id);
        return Err(format!("reopened metadata {listed:?} != {recording:?}"));
    }

    let read_frames = Instant::now();
    let mut offset = 0u32;
    let mut check = [0u8; FRAME_BYTES];
    for index in 0..FRAMES {
        frame_data(index, &mut check);
        let mut out = [0u8; FRAME_BYTES];
        let Some((next, len)) = store
            .read_frame(id, offset, &mut out)
            .map_err(|error| format!("read_frame {index}: {error:?}"))?
        else {
            let _ = store.delete(id);
            return Err(format!("read_frame ended at {index}"));
        };
        if len != FRAME_BYTES || out != check {
            let _ = store.delete(id);
            return Err(format!("read_frame {index} data mismatch"));
        }
        offset = next;
    }
    let read_frames_us = read_frames.elapsed().as_micros();
    if store
        .read_frame(id, offset, &mut check)
        .map_err(|error| format!("read_frame end: {error:?}"))?
        .is_some()
    {
        let _ = store.delete(id);
        return Err(String::from("read_frame did not end"));
    }
    log::info!("[RECPROBE] read_frame frames={FRAMES} total={read_frames_us} us");

    let read_payload = Instant::now();
    let mut chunk = [0u8; 1024];
    let mut at = 0u32;
    let mut expected = [0u8; 1024];
    while at < recording.bytes {
        let got = store
            .read_payload(id, at, &mut chunk)
            .map_err(|error| format!("read_payload {at}: {error:?}"))?;
        if got == 0 {
            let _ = store.delete(id);
            return Err(format!("read_payload ended at {at}"));
        }
        fill_payload(at, &mut expected[..got]);
        if chunk[..got] != expected[..got] {
            let _ = store.delete(id);
            return Err(format!("read_payload mismatch at {at}"));
        }
        at += got as u32;
    }
    log::info!(
        "[RECPROBE] read_payload bytes={} total={} us",
        recording.bytes,
        read_payload.elapsed().as_micros()
    );

    let delete = Instant::now();
    if !store
        .delete(id)
        .map_err(|error| format!("delete: {error:?}"))?
    {
        return Err(String::from("delete reported missing"));
    }
    log::info!("[RECPROBE] delete={} us", delete.elapsed().as_micros());

    let zero_id = store
        .start()
        .map_err(|error| format!("zero start: {error:?}"))?;
    if store
        .stop()
        .map_err(|error| format!("zero stop: {error:?}"))?
        .is_some()
    {
        return Err(String::from("zero-frame take was kept"));
    }
    if store.recording(zero_id).is_some() {
        return Err(String::from("zero-frame take is listed"));
    }

    let after: Vec<u8> = store.recordings().iter().map(|r| r.id).collect();
    if after != before {
        return Err(format!("recordings changed: {before:?} -> {after:?}"));
    }
    Ok(())
}

fn is_probe_recording(recording: &Recording) -> bool {
    recording.frames == FRAMES as u32
        && recording.bytes == (FRAMES * aligned_frame()) as u32
        && recording.ms == FRAMES as u32 * FRAME_MS
}

fn fill_payload(offset: u32, mut out: &mut [u8]) {
    let stride = aligned_frame();
    let mut index = offset as usize / stride;
    let mut at = offset as usize % stride;
    let mut frame_bytes = [0u8; FRAME_BYTES];
    frame_data(index, &mut frame_bytes);
    while !out.is_empty() {
        let remaining_in_frame = stride - at;
        let count = remaining_in_frame.min(out.len());
        for (position, byte) in out[..count].iter_mut().enumerate() {
            let within = at + position;
            *byte = if within < 2 {
                if within == 0 { 0 } else { FRAME_BYTES as u8 }
            } else if within < 2 + FRAME_BYTES {
                frame_bytes[within - 2]
            } else {
                0
            };
        }
        out = &mut out[count..];
        at += count;
        if at == stride {
            at = 0;
            index += 1;
            frame_data(index, &mut frame_bytes);
        }
    }
}
