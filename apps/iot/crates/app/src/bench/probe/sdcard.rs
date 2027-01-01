//! Verifies the S3's TF component: mount, raw block reads and storage-trait file operations.

use alloc::format;
use alloc::string::String;
use embassy_time::Instant;
use iot_bsp_esp::components::sdcard::SdCard;
use iot_core::drivers::storage::{BlockDevice, Storage, StorageError};

const SINGLE_READ_ITERS: u32 = 128;
const MULTI_READ_BLOCKS: usize = 8;
const MULTI_READ_ITERS: u32 = 32;

pub fn measure(
    sdhost: esp_hal::peripherals::SDHOST<'static>,
    clk: esp_hal::peripherals::GPIO47<'static>,
    cmd: esp_hal::peripherals::GPIO48<'static>,
    data0: esp_hal::peripherals::GPIO21<'static>,
) {
    let start = Instant::now();
    let mut card = SdCard::new(sdhost, clk, cmd, data0);
    log::info!("[SDCARD] component open {} us", start.elapsed().as_micros());
    match run(&mut card) {
        Ok(()) => {
            cleanup(&mut card);
            log::info!("[SDCARD] probe done");
        }
        Err(reason) => {
            cleanup(&mut card);
            log::error!("[SDCARD] probe failed: {reason}");
        }
    }
}

/// Destructive: erases the bench card, formats it exFAT, then runs the ordinary probe.
pub fn format_exfat(
    sdhost: esp_hal::peripherals::SDHOST<'static>,
    clk: esp_hal::peripherals::GPIO47<'static>,
    cmd: esp_hal::peripherals::GPIO48<'static>,
    data0: esp_hal::peripherals::GPIO21<'static>,
) {
    let start = Instant::now();
    let mut card = SdCard::new(sdhost, clk, cmd, data0);
    if let Err(error) = card.format_exfat() {
        log::error!("[SDCARD] format probe failed: {error:?}");
        return;
    }
    log::info!(
        "[SDCARD] exfat formatted in {} us",
        start.elapsed().as_micros()
    );
    match run(&mut card) {
        Ok(()) => {
            cleanup(&mut card);
            log::info!("[SDCARD] format probe verify done");
        }
        Err(reason) => {
            cleanup(&mut card);
            log::error!("[SDCARD] format probe verify failed: {reason}");
        }
    }
}

fn run(card: &mut SdCard) -> Result<(), String> {
    cleanup(card);
    let blocks = card
        .block_count()
        .map_err(|error| format!("card block count: {error:?}"))?;
    if blocks <= MULTI_READ_BLOCKS as u64 {
        return Err(format!("card has too few blocks: {blocks}"));
    }

    measure_raw_reads(card, blocks)?;
    let entries = card
        .list("")
        .map_err(|error| format!("list root: {error:?}"))?;
    log::info!("[SDCARD] root entries={}", entries.len());

    let mkdir_start = Instant::now();
    card.mkdir("VPROBE")
        .map_err(|error| format!("mkdir: {error:?}"))?;
    log::info!("[SDCARD] mkdir {} us", mkdir_start.elapsed().as_micros());

    probe_file_lifecycle(card)?;
    probe_directory_rename(card)?;
    probe_long_name(card)?;
    probe_append_read(card)?;

    let space_start = Instant::now();
    let space = card.space().map_err(|error| format!("space: {error:?}"))?;
    let space_us = space_start.elapsed().as_micros();
    let cached_start = Instant::now();
    let space_cached = card
        .space()
        .map_err(|error| format!("cached space: {error:?}"))?;
    let cached_us = cached_start.elapsed().as_micros();
    if space != space_cached {
        return Err(format!("space changed: {space:?} vs {space_cached:?}"));
    }
    let mut mbr = alloc::vec![0u8; card.block_size()];
    card.read_blocks(0, &mut mbr)
        .map_err(|error| format!("read mbr: {error:?}"))?;
    let mut part_start = None;
    let mut part_sectors = None;
    for entry in 0..4 {
        let base = 446 + entry * 16;
        if mbr[base + 4] != 0 {
            part_start = Some(u32::from_le_bytes(
                mbr[base + 8..base + 12].try_into().unwrap(),
            ));
            part_sectors = Some(u32::from_le_bytes(
                mbr[base + 12..base + 16].try_into().unwrap(),
            ));
            break;
        }
    }
    log::info!(
        "[SDCARD] space first={space_us} us cached={cached_us} us total={} B free={:?} partition start={:?} sectors={:?}",
        space.total_bytes,
        space.free_bytes,
        part_start,
        part_sectors
    );
    Ok(())
}

fn measure_raw_reads(card: &mut SdCard, blocks: u64) -> Result<(), String> {
    let block_size = card.block_size();
    let single = Instant::now();
    for index in 0..SINGLE_READ_ITERS {
        let mut buffer = alloc::vec![0u8; block_size];
        let block = u64::from(index) % blocks.min(1024);
        card.read_blocks(block, &mut buffer)
            .map_err(|error| format!("single read: {error:?}"))?;
    }
    let single_us = single.elapsed().as_micros();
    let single_bytes = u64::from(SINGLE_READ_ITERS) * block_size as u64;
    log::info!(
        "[SDCARD] raw read 1x{block_size}B: {single_us} us for {single_bytes} B ({} B/s, {:.1} us/block)",
        single_bytes * 1_000_000 / single_us.max(1),
        single_us as f64 / f64::from(SINGLE_READ_ITERS)
    );

    let multi = Instant::now();
    let mut buffers = alloc::vec![0u8; MULTI_READ_BLOCKS * block_size];
    for index in 0..MULTI_READ_ITERS {
        let block =
            (u64::from(index) * MULTI_READ_BLOCKS as u64) % (blocks - MULTI_READ_BLOCKS as u64);
        card.read_blocks(block, &mut buffers)
            .map_err(|error| format!("multi read: {error:?}"))?;
    }
    let multi_us = multi.elapsed().as_micros();
    let multi_bytes = u64::from(MULTI_READ_ITERS) * (MULTI_READ_BLOCKS * block_size) as u64;
    log::info!(
        "[SDCARD] raw read {MULTI_READ_BLOCKS}x{block_size}B: {multi_us} us for {multi_bytes} B ({} B/s)",
        multi_bytes * 1_000_000 / multi_us.max(1)
    );
    Ok(())
}

fn probe_file_lifecycle(card: &mut SdCard) -> Result<(), String> {
    const PATH: &str = "VPROBE/TEST.TXT";
    const RENAMED: &str = "VPROBE/RENAMED.TXT";
    const PAYLOAD: &[u8] = b"vanling sdcard component";
    const APPENDED: &[u8] = b" appended";

    let write_start = Instant::now();
    let written = card
        .write(PATH, 0, PAYLOAD)
        .map_err(|error| format!("write: {error:?}"))?;
    if written != PAYLOAD.len() {
        return Err(format!("short write: {written}"));
    }
    let total = card
        .append(PATH, APPENDED)
        .map_err(|error| format!("append: {error:?}"))?;
    let expected = (PAYLOAD.len() + APPENDED.len()) as u64;
    if total != expected {
        return Err(format!("append length {total}, expected {expected}"));
    }
    let mut buffer = [0u8; 128];
    let count = card
        .read(PATH, 0, &mut buffer)
        .map_err(|error| format!("read: {error:?}"))?;
    let expected_bytes = [PAYLOAD, APPENDED].concat();
    if count != expected_bytes.len() || buffer[..count] != expected_bytes[..] {
        return Err(format!("read-back mismatch: {count} bytes"));
    }
    let stat = card
        .stat(PATH)
        .map_err(|error| format!("stat: {error:?}"))?;
    if stat.is_dir || stat.size != expected {
        return Err(format!("stat mismatch: {stat:?}"));
    }
    let overwritten = card
        .write(PATH, 0, b"VANLING")
        .map_err(|error| format!("overwrite: {error:?}"))?;
    if overwritten != 7 {
        return Err(format!("short overwrite: {overwritten}"));
    }
    if card
        .stat(PATH)
        .map_err(|error| format!("stat after overwrite: {error:?}"))?
        .size
        != expected
    {
        return Err(String::from("write at offset truncated the file"));
    }

    card.rename(PATH, RENAMED)
        .map_err(|error| format!("rename: {error:?}"))?;
    match card.stat(PATH) {
        Err(StorageError::NotFound) => {}
        other => return Err(format!("old name after rename: {other:?}")),
    }
    let renamed = card
        .stat(RENAMED)
        .map_err(|error| format!("stat renamed: {error:?}"))?;
    if renamed.size != expected {
        return Err(format!("renamed size {} != {expected}", renamed.size));
    }
    let write_us = write_start.elapsed().as_micros();
    log::info!(
        "[SDCARD] file write+append+read+rename ok ({expected} B, {write_us} us, create/append timing includes metadata)"
    );
    Ok(())
}

fn probe_directory_rename(card: &mut SdCard) -> Result<(), String> {
    card.mkdir("VPROBE/SUB")
        .map_err(|error| format!("mkdir sub: {error:?}"))?;
    card.write("VPROBE/SUB/A.TXT", 0, b"nested")
        .map_err(|error| format!("write nested: {error:?}"))?;
    card.rename("VPROBE/SUB", "VPROBE/SUB2")
        .map_err(|error| format!("rename dir: {error:?}"))?;
    match card.stat("VPROBE/SUB") {
        Err(StorageError::NotFound) => {}
        other => return Err(format!("old dir after rename: {other:?}")),
    }
    let nested = card
        .stat("VPROBE/SUB2/A.TXT")
        .map_err(|error| format!("stat nested: {error:?}"))?;
    if nested.size != 6 {
        return Err(format!("nested size {} != 6", nested.size));
    }
    let entries = card
        .list("VPROBE/SUB2")
        .map_err(|error| format!("list nested: {error:?}"))?;
    if entries.len() != 1 || entries[0].name != "A.TXT" {
        return Err(format!("nested listing mismatch: {entries:?}"));
    }

    card.mkdir("VPROBE/DEST")
        .map_err(|error| format!("mkdir dest: {error:?}"))?;
    card.rename("VPROBE/SUB2/A.TXT", "VPROBE/DEST/A.TXT")
        .map_err(|error| format!("cross-dir move: {error:?}"))?;
    match card.stat("VPROBE/SUB2/A.TXT") {
        Err(StorageError::NotFound) => {}
        other => return Err(format!("old file after cross-dir move: {other:?}")),
    }
    let moved = card
        .stat("VPROBE/DEST/A.TXT")
        .map_err(|error| format!("stat moved: {error:?}"))?;
    if moved.size != 6 {
        return Err(format!("moved size {} != 6", moved.size));
    }
    if !card
        .list("VPROBE/SUB2")
        .map_err(|error| format!("list emptied dir: {error:?}"))?
        .is_empty()
    {
        return Err(String::from(
            "source directory not empty after cross-dir move",
        ));
    }
    log::info!("[SDCARD] directory rename + cross-dir move ok");
    Ok(())
}

fn probe_long_name(card: &mut SdCard) -> Result<(), String> {
    const LONG: &str = "VPROBE/vanling long name.txt";
    const RENAMED_LONG: &str = "VPROBE/renamed long name.txt";
    card.write(LONG, 0, b"long")
        .map_err(|error| format!("long-name create: {error:?}"))?;
    let stat = card
        .stat(LONG)
        .map_err(|error| format!("long-name stat: {error:?}"))?;
    if stat.name != "vanling long name.txt" || stat.size != 4 {
        return Err(format!("long-name stat mismatch: {stat:?}"));
    }
    card.rename(LONG, RENAMED_LONG)
        .map_err(|error| format!("long-name rename: {error:?}"))?;
    card.stat(RENAMED_LONG)
        .map_err(|error| format!("long-name renamed stat: {error:?}"))?;
    log::info!("[SDCARD] long-name create+rename ok");
    Ok(())
}

fn probe_append_read(card: &mut SdCard) -> Result<(), String> {
    const PATH: &str = "VPROBE/APPEND.BIN";
    const CHUNK: usize = 4096;
    const CHUNKS: usize = 16;
    let payload = [0x5a; CHUNK];
    let total = (CHUNK * CHUNKS) as u64;

    let write_start = Instant::now();
    for chunk in 0..CHUNKS {
        let length = card
            .append(PATH, &payload)
            .map_err(|error| format!("append chunk {chunk}: {error:?}"))?;
        let expected = ((chunk + 1) * CHUNK) as u64;
        if length != expected {
            return Err(format!("append length {length}, expected {expected}"));
        }
    }
    let write_us = write_start.elapsed().as_micros();

    let mut buffer = [0u8; CHUNK];
    let read_start = Instant::now();
    for chunk in 0..CHUNKS {
        let offset = (chunk * CHUNK) as u64;
        let count = card
            .read(PATH, offset, &mut buffer)
            .map_err(|error| format!("read chunk {chunk}: {error:?}"))?;
        if count != CHUNK || buffer != payload {
            return Err(format!(
                "read-back mismatch at chunk {chunk}: {count} bytes"
            ));
        }
    }
    let read_us = read_start.elapsed().as_micros();
    log::info!(
        "[SDCARD] append {CHUNKS}x{CHUNK}B: {write_us} us ({} B/s); read back: {read_us} us ({} B/s)",
        total * 1_000_000 / write_us.max(1),
        total * 1_000_000 / read_us.max(1)
    );
    Ok(())
}

fn cleanup(card: &mut SdCard) {
    let _ = card.remove("VPROBE/TEST.TXT");
    let _ = card.remove("VPROBE/RENAMED.TXT");
    let _ = card.remove("VPROBE/SUB/A.TXT");
    let _ = card.remove("VPROBE/SUB2/A.TXT");
    let _ = card.remove("VPROBE/DEST/A.TXT");
    let _ = card.remove("VPROBE/SUB");
    let _ = card.remove("VPROBE/SUB2");
    let _ = card.remove("VPROBE/DEST");
    let _ = card.remove("VPROBE/vanling long name.txt");
    let _ = card.remove("VPROBE/renamed long name.txt");
    let _ = card.remove("VPROBE/APPEND.BIN");
    let _ = card.remove("VPROBE");
}
