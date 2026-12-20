//! The device's web on a host: the same routes, the same state, the same JSON. A browser can
//! exercise the SPA without a board, and the firmware's route table is the one being tested.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use iot_app::shared::intent::Intent;
use iot_app::shared::model::{Backed, SurfaceRole};
use iot_app::shared::route::PageId;
use iot_app::shared::snapshot::WebState;
use iot_app::state::{Boot, DeviceManager};
use iot_app::web::route::{Action, RequestFacts, route};
use iot_core::drivers::network::{AccessPoint, ApList, Ssid};
use iot_core::provision::{PIECE_BYTES, ParseError, Piece, Request, ScanJson, scan_json_row};
use iot_core::ui::Layout;
use iot_core::web::WebConfig;
use iot_core::web::key::DeviceKey;

const REQUEST_BYTES: usize = 2_048;
const SCRATCH_BYTES: usize = 1_024;
const MAC: [u8; 6] = [0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef];

fn main() -> std::io::Result<()> {
    let address = std::env::var("IOT_WEB_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".into());
    let setup = std::env::var("IOT_WEB_SETUP").is_ok_and(|value| value != "0");
    let key = device_key();
    let scan = scan_list();
    let mut manager = DeviceManager::boot(Boot {
        backed: Backed {
            audio: true,
            playback: true,
            network: true,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Screen, SurfaceRole::Lamp],
        boot_page: PageId::Menu,
        key: Some(key),
        ..Boot::default()
    });

    let listener = TcpListener::bind(&address)?;
    println!(
        "[WEB-SIM] http://{address} key {} setup {setup}",
        key.as_str()
    );
    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                if let Err(error) = serve(&mut stream, &mut manager, key, setup, &scan) {
                    eprintln!("[WEB-SIM] a connection ended: {error}");
                }
            }
            Err(error) => eprintln!("[WEB-SIM] accept failed: {error}"),
        }
    }
    Ok(())
}

fn device_key() -> DeviceKey {
    match std::env::var("IOT_WEB_KEY") {
        Ok(text) => match <[u8; 8]>::try_from(text.as_bytes()) {
            Ok(text) => DeviceKey::literal(&text),
            Err(_) => {
                eprintln!("[WEB-SIM] IOT_WEB_KEY is not eight characters; using DEMO1234");
                DeviceKey::literal(b"DEMO1234")
            }
        },
        Err(_) => DeviceKey::literal(b"DEMO1234"),
    }
}

fn scan_list() -> ApList {
    let rows = [
        ("home", [0x02, 0, 0, 0, 0x11, 1], 6, -42, true),
        ("guest", [0x02, 0, 0, 0, 0x22, 2], 1, -68, false),
        ("workshop", [0x02, 0, 0, 0, 0x33, 3], 11, -77, true),
    ]
    .map(|(ssid, bssid, channel, rssi, secured)| AccessPoint {
        ssid: Ssid::from_octets(ssid.as_bytes()),
        bssid,
        channel,
        rssi,
        secured,
    });
    let mut list = ApList::from_ranked(&rows);
    list.mark_saved(0b001);
    list
}

fn serve(
    stream: &mut TcpStream,
    manager: &mut DeviceManager,
    key: DeviceKey,
    setup: bool,
    scan: &ApList,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut bytes = [0u8; REQUEST_BYTES];
    let mut filled = 0;
    let request = loop {
        match stream.read(&mut bytes[filled..]) {
            Ok(0) => return Ok(()),
            Ok(read) => filled += read,
            Err(error) => return Err(error),
        }
        match Request::parse(&bytes[..filled]) {
            Ok(request) => break request,
            Err(ParseError::Incomplete) if filled < bytes.len() => {}
            Err(ParseError::Incomplete) => {
                let too_large = iot_core::provision::Response::text(
                    iot_core::provision::Status::BadRequest,
                    "request too large",
                );
                return send(stream, &too_large);
            }
            Err(ParseError::Malformed) => {
                let malformed = iot_core::provision::Response::text(
                    iot_core::provision::Status::BadRequest,
                    "malformed request",
                );
                return send(stream, &malformed);
            }
        }
    };

    let state = WebState::snapshot(manager.state_ref());
    let context = RequestFacts {
        setup,
        key,
        name: b"vanling-sim",
        mac: MAC,
        chip: b"host",
        state: Some(&state),
        scan: Some(scan),
        scan_generation: 1,
        heap_free: 64 * 1024,
        heap_total: 64 * 1024,
        cert: None,
        web: WebConfig::DEFAULT,
        tls: true,
    };
    let mut scratch = [0u8; SCRATCH_BYTES];
    let action = route(&request, &mut scratch, &context);
    println!("[WEB-SIM] {:?} {}", request.method, request.path);
    match action {
        Action::Reply(answer) => {
            if let Some(intent) = answer.intent {
                manager.apply_intent(Intent::Business(intent), &Layout::default());
            }
            if let Some(command) = answer.network {
                println!("[WEB-SIM] network command {command:?}");
            }
            if let Some(control) = answer.control {
                println!("[WEB-SIM] control command {control:?}");
            }
            send(stream, &answer.response)
        }
        Action::Scan(response) => {
            let mut head = [0u8; PIECE_BYTES];
            let Some(len) = response.write_head(&mut head, true) else {
                return Ok(());
            };
            stream.write_all(&head[..len])?;
            let mut piece = [0u8; PIECE_BYTES];
            for next in ScanJson::new(scan) {
                match next {
                    Piece::Static(bytes) => stream.write_all(bytes)?,
                    Piece::Row { ap, saved } => {
                        let Some(len) = scan_json_row(&ap, saved, &mut piece) else {
                            break;
                        };
                        stream.write_all(&piece[..len])?;
                    }
                }
            }
            Ok(())
        }
    }
}

fn send(
    stream: &mut TcpStream,
    response: &iot_core::provision::Response<'_>,
) -> std::io::Result<()> {
    let mut head = [0u8; PIECE_BYTES];
    let Some(len) = response.write_head(&mut head, true) else {
        return Ok(());
    };
    stream.write_all(&head[..len])?;
    stream.write_all(response.body())
}
