+++
title = "HTTP Client and HTTP Test Page Record"
weight = 66
sort_by = "weight"
[extra]
source_file_hash = "c654b7823b46eb4e17c449a340c4ea9594a3dd44"
translated_at = "2026-12-12T10:11:27Z"
+++

<!-- doc-audience: ai -->

# HTTP Client and HTTP Test Page Record

Once a board is on a network it can send HTTP requests: the `Network` page's connected strip is `LEAVE | TEST`, and `TEST` opens the standalone HTTP test page. The page holds an address field, a candidate dropdown, `GET` / `ADD` / `CHECK` / `DEL` buttons, a result line and a result table. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with reproduction, **`[claimed]`** is unreproduced and only recorded.

## The vocabulary is in core, the transport is in the feature

`iot-core::drivers::http` holds only the transport-independent half: `Method` (GET/POST/PUT/PATCH/DELETE/HEAD), `Request` (URL, headers, body), `Response { status, body }`, `Status(u16)`, `HttpError`, and a `Client` trait. Whoever puts bytes on the wire is the feature's business, so a host test drives the whole pipe with a fake `Client`. `[test]` `iot-core` has one each for the method token, the status bounds and request construction; `workers/http_lane.rs` pins `Done { status, bytes }` and `Failed(reason)` with a fake `Client`.

`reqwless` appears only in `runtime/feature/network/http.rs`. The dependency is `default-features = false, features = ["log"]`: this generation does plain HTTP only and leaves `embedded-tls` off, so no TLS handshake path is in the binary (the crate's non-optional dependencies still compile; LTO drops what is never called). `[test]` `moon run iot:check-s3` and `check-c6` cover both targets.

`TcpClient`, `DnsSocket` and `TcpClientState` are all `!Send/!Sync` and can only be built inside the network task; that is also why the app layer holds `Inbox`/`Retained` and not the transport.

## The address is a fixed-size `Url`

The page and the worker pass an address across an inbox, so neither side can carry its own `String`: `iot_core::drivers::http::Url` is `[u8; URL_BYTES]` (64 B) plus a length, `Copy` and allocation-free. `Url::parse` trims surrounding whitespace and accepts only `http://` with a non-empty host that fits the buffer; `https://`, a bare scheme and oversized values all return `None`. `[test]` `a_plain_http_url_survives_trimming_and_case` pins trimming, the case-insensitive scheme and the reject list.

The field is `Field<URL_BYTES>`. `Keyboard` and `keyboard::draw` were hard-wired to `FIELD_BYTES`; this round generalises them to `Keyboard<N>` / `draw<N>`, and `Text::set` lets the dropdown replace the whole draft. `[test]` the host `localpage` suite and the page tests cover both.

## Stack and socket budget

With `embassy-net`'s `dns` feature on, building the stack itself takes one DNS socket, DHCP takes another, and HTTP takes one TCP connection per lane: `SOCKETS = 2 + HTTP_LANES` (6 with four lanes). It was 1 when only DHCP was on. `SETUP_SOCKETS` (2 + page TCP) is unchanged; provisioning builds its own stack.

Each lane's connection slot (`TcpClientState<1, 1024, 1024>`, about 2 KB) and its 1536 B response buffer are leaked on the first command: a board with no page never sends GET, so four lanes cost nothing (the C6's 128 KB heap is untouched). With all four open the S3 pays about 8 KB of slots plus 6 KB of buffers.

`Inbox::publish` gives up the oldest entry when full and counts it; `NetworkSystem` and `HttpSystem` read that count once a frame and log `[WIFI] the worker was behind …` / `[HTTP] …` when it moves. That is the only trace of a command a queue dropped silently.

## Bounds on one request

- Each lane's headers and body share a 1536 B buffer: whatever does not fit is not read, and the reported byte count is what was actually read.
- One request (DNS + connect + read) is wrapped in a 5 s `embassy_time::with_timeout`; a timeout reports `TIME`. Requests carry `Connection: close`, so a stale socket from the previous run is never reused. Six rows on four lanes take at most two waves, so about 10 s worst case.
- Redirects are not followed: `github.com`'s plain-HTTP entry answers `301`, and the row shows `301 …`.
- The address comes from the page: without `IOT_HTTP_URL` the field starts empty; the build-time value only seeds it and never takes a candidate row. A value that is not `http://` is warned about once at boot; the page still starts with an empty field, and the request button marks an unsendable draft as `URL`. `[test]` `only_a_plain_http_url_survives` pins the empty default, whitespace trimming, case-insensitive scheme and the reject list.

## Candidates, runs and the page

- The `Http` worker handle is `[HttpLane; HTTP_LANES]`, one `Inbox<HttpCommand, 2>` + `Retained<Report>` per lane; it hangs off `Network`, so it shares the network worker's task and stack, and the four `lane` futures run concurrently under `join_array`.
- `HttpCommand` is `Get { row, url }` / `Cancel`. Commands no longer travel through `Command`: "send four of them" is not an `Option`, and which rows still need a request follows from the state's edges, so `HttpSystem` derives it in `tick`. `shared/model/command.rs` is down to `Network`.
- `HttpSystem` first takes each lane's report (the report names its row, which is written back before the lane frees), then broadcasts STOP's cancel to every lane, then loops `HttpState::dispatch` to hand the rows still wanted to free lanes. Cancel goes before dispatch, so a STOP and a fresh request in one frame cannot kill each other. Each lane's start frame is stamped at dispatch; `land` only subtracts.
- `HTTP_LANES = 4`: `embassy-net` 0.9.1 hard-codes four concurrent DNS queries (`MAX_QUERIES`, in its `src/lib.rs`), and a fifth name would answer `Dns` before leaving the device; six rows therefore take at most two waves. The lane count is the ceiling, not a timeout-based degradation.
- One row holds one request at a time, so the lane is the identity: a report needs no request id, the command carries the row, and results land in arrival order, each in its own row. A row's next request only goes out after that row landed.
- The gateway is candidate row one: the `Network` worker reads DHCP's `config_v4().gateway`, publishes a `Retained<Option<Ipv4>>`, and `NetworkSystem` writes it into `HttpState`. Without a gateway the row stays empty and `CHECK` is disabled; `GET` still works from the field or another row. The gateway row cannot be deleted or typed over, and a dropped link keeps the last one. A gateway that arrives while a run is live waits for the whole run to land, so an old result is never filed under a new address.
- `PageId::Http` sits right after `Network` in `ALL` (which now matches the menu's display order), so the wire code is still the array index; the menu lists it after `Network` too.
- `HttpState` keeps the candidates, each row's result and this run's bit layers (`want` / `rows` / `lanes`). Three rows are seeded: the empty gateway, `http://detectportal.firefox.com/success.txt` and `http://github.com/`. The two public hosts are only sent when the user taps `GET` / `CHECK`; boot, opening the page and idling make no outbound request. Capacity is six; `ADD` deduplicates and never rewrites the gateway row, replacing the last row when full. Candidates and results live in RAM only, like language and theme.
- The page is `ScrollPage<HttpBody, 1>`: an address `TextField`, a candidate `Combobox`, `GET` / `ADD` / `CHECK` / `DEL` buttons, a result line and a six-row table. The dropdown's selection is computed from "which row equals the field", so a draft that no longer matches its row shows an empty dropdown. `DEL` drops the candidate the field currently matches; it is disabled on the gateway row, without a match, or while a request is in flight.
- `GET` sends only the current field; `GET` and `ADD` are disabled while it is empty. While one request is in flight `GET` becomes `STOP` and the other buttons are disabled, with a spinner on the result line. `ADD` keeps the draft without sending. Success is drawn in the success colour and failure in the danger colour.
- `CHECK` clears the old results and runs every candidate from the gateway down, four at a time with the rest waiting for a free lane; it is disabled while the gateway row is empty. The result line shows `OK answered/total` (`OK 2/6`, growing monotonically across waves and kept after the run until the next one); any `FetchReport::Done` status counts as answered, and only `ERR …` does not. Each table row shows `-`, a spinner, `200 1256B 85ms` or `ERR CONN 5.0s`. During a run `CHECK` becomes `STOP`.
- `STOP` sets the state's `cancel`; `HttpSystem` sends one `Cancel` to each of the four lanes. The worker drops the current future and reports `Failed(Cancelled)`, drawn as `ERR STOP`, and the lane can take the next request immediately. A lane with nothing in flight ignores the cancel.
- Elapsed time is measured per request in the worker: an `Instant` is taken before sending and the answer (or cancel) writes milliseconds into `Report.answer.ms`, so the state layer no longer subtracts frames. Under one second prints whole `ms`, otherwise one decimal of a second (`1.2s`, `5.0s`). The result line and the table carry it; the header badge does not, so it cannot push the board address aside.
- Leaving the page does not cancel a run; results keep arriving and are there on return.
- The header badge still shows the newest report: success `HTTP 200 1256B`, failure `HTTP ERR CONN` (`LINK`/`URL`/`DNS`/`CONN`/`IO`/`BUF`/`TIME`/`TLS`/`STOP`). **This badge lives on the HTTP page only**; the Network page's header used to draw the same report, so a `CHECK` with no address ended in `NoLink` and left `ERR LINK` hanging there. Since 2026-12-12 it is gone from that page (and the Network page's `TEST` appears only when there is an address). `[test]` `format_http` / `format_http_row` / `format_elapsed` pin the formats, the golden pins the whole page; `HttpState`'s tests pin gateway adoption and deduplication, removal shifting, four-lane dispatch and the fifth row waiting, the success tally and its retention after a run, a single request clearing the old tally, out-of-order landing, no re-send after a cancel, a gateway queued mid-run, and the empty-gateway refusal, while `HttpSystem`'s tests pin one frame filling every free lane and STOP broadcasting once.

## Reproduction and measurements

```sh
cd apps/iot
# Run a server on the dev machine (or point at any http:// address)
IOT_HTTP_URL=http://192.168.1.10:3000/ IOT_PORT=<s3> moon run iot:flash-s3
```

With the link up, tap `TEST` on the `Network` page to open the HTTP page. Once DHCP answers, the first row fills with the gateway; pick a candidate or type an address and tap `GET`, then tap it again while the request is in flight to `STOP`. `CHECK` runs every candidate from the gateway down, four at a time, and becomes `STOP` while the run is live. `DEL` removes the candidate the field matches. The serial log shows `[WIFI] gateway …`, `[HTTP] 200 1256 B` or `[HTTP] failed: …`, and the badge appears on the title row.

## Measurements

`[measured]` On 2026-12-08, worktree `d66c8b17` (the uncommitted parallel change and the later interaction fixes), `moon run iot:image` built version `0.1.0-dev.0.20261208.d66c8b1`:

| Board | app partition | ELF | merged.bin |
| --- | --- | --- | --- |
| S3 | 2,371,552 / 6,291,456 B (37.69%) | 3,573,680 B | 16 MiB |
| C6 | 978,720 / 6,291,456 B (15.56%) | 2,680,740 B | 8 MiB |

Both boards were flashed with their own `target/.../release/vanling` via `espflash flash` and reset into boot; the logs are normal and there is no panic. The S3 has a saved network, associates, receives a DHCP address and prints `[WIFI] gateway 192.168.1.1`; the C6 has none, stops at `waiting offline`, and takes the Headless path with no page.

The S3 main stack: boot reports `main stack 82456 B`, matching `nm` (`_stack_end_cpu0 0x3fcd54f8`, `_stack_start_cpu0 0x3fce9710`); floor `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = 57,344`, headroom **25,112 B**; this boot reported `[DISPLAY] stack peak 20632 B of 82456 B`, and core 1 peaked at `3136 B of 12288 B`.

Heap: the S3 reports `[HEAP] 524288 B in PSRAM`; the C6 reports `[HEAP] 131072 B in internal DRAM`. The C6 has no page and never sends GET, so none of the four lanes' slots or buffers were allocated.

`[claimed]` The on-device request was still not run: nobody tapped the panel. The S3 is online, so `Network` → `TEST`, pick a candidate or type an address and tap `GET`, then `CHECK`, would turn four-way concurrency, the fifth row waiting, a real `STOP` and the elapsed times from host tests into a measurement.
