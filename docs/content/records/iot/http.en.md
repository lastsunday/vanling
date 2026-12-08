+++
title = "HTTP Client and HTTP Test Page Record"
weight = 66
sort_by = "weight"
[extra]
source_file_hash = "e1c175eb8ba0ac57d21e609a0b0760daf6810830"
translated_at = "2026-12-08T04:08:46Z"
+++

<!-- doc-audience: ai -->

# HTTP Client and HTTP Test Page Record

Once a board is on a network it can send HTTP requests: the `Network` page's connected strip is `LEAVE | TEST`, and `TEST` opens the standalone HTTP test page. The page holds an address field, a candidate dropdown, `GET` / `ADD` / `CHECK` / `DEL` buttons, a result line and a result table. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with reproduction, **`[claimed]`** is unreproduced and only recorded.

## The vocabulary is in core, the transport is in the feature

`iot-core::drivers::http` holds only the transport-independent half: `Method` (GET/POST/PUT/PATCH/DELETE/HEAD), `Request` (URL, headers, body), `Response { status, body }`, `Status(u16)`, `HttpError`, and a `Client` trait. Whoever puts bytes on the wire is the feature's business, so a host test drives the whole pipe with a fake `Client`. `[test]` `iot-core` has one each for the method token, the status bounds and request construction; `workers/http.rs` pins `Done { status, bytes }` and `Failed(reason)` with a fake `Client`.

`reqwless` appears only in `runtime/feature/network/http.rs`. The dependency is `default-features = false, features = ["log"]`: this generation does plain HTTP only and leaves `embedded-tls` off, so no TLS handshake path is in the binary (the crate's non-optional dependencies still compile; LTO drops what is never called). `[test]` `moon run iot:check-s3` and `check-c6` cover both targets.

`TcpClient`, `DnsSocket` and `TcpClientState` are all `!Send/!Sync` and can only be built inside the network task; that is also why the app layer holds `Inbox`/`Retained` and not the transport.

## The address is a fixed-size `Url`

The page and the worker pass an address across an inbox, so neither side can carry its own `String`: `iot_core::drivers::http::Url` is `[u8; URL_BYTES]` (64 B) plus a length, `Copy` and allocation-free. `Url::parse` trims surrounding whitespace and accepts only `http://` with a non-empty host that fits the buffer; `https://`, a bare scheme and oversized values all return `None`. `[test]` `a_plain_http_url_survives_trimming_and_case` pins trimming, the case-insensitive scheme and the reject list.

The field is `Field<URL_BYTES>`. `Keyboard` and `keyboard::draw` were hard-wired to `FIELD_BYTES`; this round generalises them to `Keyboard<N>` / `draw<N>`, and `Text::set` lets the dropdown replace the whole draft. `[test]` the host `localpage` suite and the page tests cover both.

## Stack and socket budget

With `embassy-net`'s `dns` feature on, building the stack itself takes one DNS socket, DHCP takes another, and the HTTP connection a third: `SOCKETS = 3`. It was 1 when only DHCP was on. `SETUP_SOCKETS` (2 + page TCP) is unchanged; provisioning builds its own stack.

## Bounds on one request

- Headers and body share a 1536 B buffer: whatever does not fit is not read, and the reported byte count is what was actually read.
- One request (DNS + connect + read) is wrapped in a 15 s `embassy_time::with_timeout`; a timeout reports `TIME`. A run is at most six rows, so 90 s worst case.
- Redirects are not followed: `github.com`'s plain-HTTP entry answers `301`, and the row shows `301 …`.
- The address comes from the page: the build-time `IOT_HTTP_URL` overrides the default `http://127.0.0.1:3000/` and only seeds the field; it no longer takes a candidate row. A value that is not `http://` is warned about once at boot; the page still starts from the default, and the request button marks an unsendable draft as `URL`. `[test]` `only_a_plain_http_url_survives` pins the default, whitespace trimming, case-insensitive scheme and the reject list.

## Candidates, runs and the page

- The `Http` worker handle (`Inbox<HttpCommand, 2>` + `Retained<FetchReport>`) hangs off `Network`, so it shares the network worker's task and stack.
- `HttpCommand` is `Get { url: Url }` / `Cancel`; `HttpIntent` is `Get` / `Add` / `Remove` / `CheckAll` / `Stop`. STOP publishes `Cancel`; a worker that sees one while idle ignores it.
- `HttpSystem` stamps the request in flight, then takes the report into `HttpState` each frame. During a run, `apply_http` records the report in the row in flight and answers the next address, which the system hands to the worker: the next row only leaves after the previous report was taken, so requests are strictly serial and `Retained` never overwrites a result.
- The gateway is candidate row one: the `Network` worker reads DHCP's `config_v4().gateway`, publishes a `Retained<Option<Ipv4>>`, and `NetworkSystem` writes it into `HttpState`. Without a gateway the row stays empty and `CHECK` is disabled; `GET` still works from the field or another row. The gateway row cannot be deleted or typed over, and a dropped link keeps the last one. A gateway that arrives while a request is live waits for the report to land, so an old result is never filed under a new address.
- `PageId::Http` is appended to `ALL`, so the wire code is still the array index; the menu lists it after `Network`.
- `HttpState` keeps the candidates, each row's result, the run and the request in flight. Three rows are seeded: the empty gateway, `example.com` and `github.com`. Capacity is six; `ADD` deduplicates and never rewrites the gateway row, replacing the last row when full. Candidates and results live in RAM only, like language and theme.
- The page is `ScrollPage<HttpBody, 1>`: an address `TextField`, a candidate `Combobox`, `GET` / `ADD` / `CHECK` / `DEL` buttons, a result line and a six-row table. The dropdown's selection is computed from "which row equals the field", so a draft that no longer matches its row shows an empty dropdown. `DEL` drops the candidate the field currently matches; it is disabled on the gateway row, without a match, or while a request is in flight.
- `GET` sends only the current field. While one request is in flight `GET` becomes `STOP` and the other buttons are disabled, with a spinner on the result line. `ADD` keeps the draft without sending. Success is drawn in the success colour and failure in the danger colour.
- `CHECK` clears the old results and starts at the gateway row; it is disabled while that row is empty. The result line shows `2/3`, and each table row shows `-`, a spinner, `200 1256B 85ms` or `ERR CONN 15.0s`. During a run `CHECK` becomes `STOP`; the worker drops the current future on `Cancel` and publishes `Failed(Cancelled)`, which lands as `ERR STOP`.
- Elapsed time is measured in the state layer: the frame a request starts records `started_ms`, and the landing frame computes `now - started`. Under one second prints whole `ms`, otherwise one decimal of a second (`1.2s`, `15.0s`). The result line and the table carry it; the header badge does not, so it cannot push the board address aside.
- Leaving the page does not cancel a run; results keep arriving and are there on return.
- The header badge still shows the newest report: success `HTTP 200 1256B`, failure `HTTP ERR CONN` (`LINK`/`URL`/`DNS`/`CONN`/`IO`/`BUF`/`TIME`/`TLS`/`STOP`). `[test]` `format_http` / `format_http_row` / `format_elapsed` pin the formats, the golden pins the whole page, and `HttpState`'s tests pin gateway adoption and deduplication, removal shifting, run order, elapsed time, `STOP` and the empty-gateway refusal.

## Reproduction and measurements

```sh
cd apps/iot
# Run a server on the dev machine (or point at any http:// address)
IOT_HTTP_URL=http://192.168.1.10:3000/ IOT_PORT=<s3> moon run iot:flash-s3
```

With the link up, tap `TEST` on the `Network` page to open the HTTP page. Once DHCP answers, the first row fills with the gateway; pick a candidate or type an address and tap `GET`, then tap it again while the request is in flight to `STOP`. `CHECK` runs every candidate from the gateway down, and becomes `STOP` while the run is live. `DEL` removes the candidate the field matches. The serial log shows `[WIFI] gateway …`, `[HTTP] 200 1256 B` or `[HTTP] failed: …`, and the badge appears on the title row.

## Measurements

`[measured]` On 2026-12-08, `moon run iot:image` (version `0.1.0-dev.0.20261208.79ad5da`):

| Board | app partition | ELF | merged.bin |
| --- | --- | --- | --- |
| S3 | 2,364,384 / 6,291,456 B (37.58%) | 3,567,516 B | 16 MiB |
| C6 | 973,520 / 6,291,456 B (15.47%) | 2,676,172 B | 8 MiB |

Both boards were flashed with their own `target/.../release/vanling` via `espflash flash` and reset into boot; the logs are normal. The S3 has a saved network, associates, receives a DHCP address and prints `[WIFI] gateway …`; the C6 has none, stops at `waiting offline`, and has no page path.

The S3 main stack (`nm` on the ELF: `_stack_end_cpu0 0x3fcd5298`, `_stack_start_cpu0 0x3fce9710`): span **83,064 B**, floor `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = 57,344`, headroom **25,720 B**; this boot reported `[DISPLAY] stack peak 22472 B of 83064 B`. That is 1,440 B below the previous build (`0.20261207.c268ecb`, span 84,504 B).

`[claimed]` The on-device request was still not run: nobody tapped the panel. The S3 is online, so `Network` → `TEST`, pick a candidate or type an address and tap `GET`, then `CHECK`, would turn the success and failure paths from the host fake `Client`, `format_http` / `format_http_row` and the golden into a measurement.
