+++
title = "HTTP 客户端与 HTTP 测试页记录"
weight = 66
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# HTTP 客户端与 HTTP 测试页记录

`Network` 连接态的工具条是 `LEAVE | TEST`，`TEST` 打开独立的 HTTP 测试页。页里有地址输入、候选下拉、`GET` / `ADD` / `CHECK` / `DEL` 四个按钮、结果行和结果表。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有硬件测量并附复现方式，**`[据称]`** 未复现、仅留痕。

## 词汇在 core，传输在 feature

`iot-core::drivers::http` 只有与传输无关的那一半：`Method`（GET/POST/PUT/PATCH/DELETE/HEAD）、`Request`（URL、头、体）、`Response { status, body }`、`Status(u16)`、`HttpError`，以及一个 `Client` trait。谁把字节发出去由 feature 决定，所以 host 测试拿一个假 `Client` 就能跑完整条管道。`[测试]` `iot-core` 的 method token、状态边界与请求构造各一条；`workers/http_lane.rs` 用假 `Client` 钉住 `Done { status, bytes }` 与 `Failed(reason)` 两种报告。

`reqwless` 只在 `runtime/feature/network/http.rs` 出现。依赖是 `default-features = false, features = ["log"]`：本轮只做明文 HTTP，不打开 `embedded-tls`，所以二进制里没有 TLS 握手路径（crate 的非可选依赖仍会编译，LTO 剔除未调用项）。`[测试]` `moon run iot:check-s3` 与 `check-c6` 覆盖两个目标。

`TcpClient`、`DnsSocket` 与 `TcpClientState` 都是 `!Send/!Sync`，只能在网络任务里构造；这也是 app 层只持有 `Inbox`/`Retained`、不持有传输的原因。

## 地址是定长的 `Url`

页面和 worker 跨 inbox 传地址，不能各带一个 `String`：`iot_core::drivers::http::Url` 是 `[u8; URL_BYTES]`（64 B）+ 长度，`Copy`、无分配。`Url::parse` 去掉首尾空白，只接受 `http://` 且 host 非空、长度不超限；`https://`、裸 scheme 和超长值都返回 `None`。`[测试]` `a_plain_http_url_survives_trimming_and_case` 钉住去空白、大小写 scheme 与拒绝列表。

地址的输入框是 `Field<URL_BYTES>`。`Keyboard` 与 `keyboard::draw` 原本写死 `FIELD_BYTES`，本轮泛化成 `Keyboard<N>` / `draw<N>`；`Text::set` 供下拉整段替换草稿。`[测试]` host 的 `localpage` 套件与页面测试覆盖。

## 栈与 socket 预算

`embassy-net` 打开 `dns` feature 后，建栈本身占一个 DNS socket，DHCP 再占一个，HTTP 每条通道一个 TCP 连接：`SOCKETS = 2 + HTTP_LANES`（4 路时 6）。此前只有 DHCP 时是 1。`SETUP_SOCKETS`（2 + 页面 TCP）不变，配网期间另建一个栈。

每条通道的连接槽（`TcpClientState<1, 1024, 1024>`，约 2 KB）与 1536 B 响应缓冲在收到第一条命令时才 `Box::leak`：没有页面的板不会发 GET，四条通道一分钱不花（C6 的 128 KB 堆因此不参与）。四路全开后 S3 侧约 8 KB 连接槽 + 6 KB 缓冲。

`Inbox::publish` 满了会给最旧的一条让路并计数；`NetworkSystem` 与 `HttpSystem` 每帧读一次，变化时打 `[WIFI] the worker was behind …` / `[HTTP] …`。这是“队列静默丢命令”的唯一痕迹。

## 一次请求的边界

- 每条通道的响应头与体共用 1536 B 缓冲：超出部分读不到，报告里的字节数是实际读到的量。
- 单个请求（DNS + 连接 + 读完）包在 5 s 的 `embassy_time::with_timeout` 里，超时报告 `TIME`；请求带 `Connection: close`，不复用上一次的 socket。6 行候选在 4 条通道上最多两波，最坏约 10 s。
- 不跟随重定向：`github.com` 的明文入口会以 `301` 回来，行内显示 `301 …`。
- 地址从页面来：没有 `IOT_HTTP_URL` 时输入框开机为空；构建期 `IOT_HTTP_URL` 只作为输入框初值，不占候选行。非 `http://` 的值在开机时警告一次，页面仍以空输入框启动，请求按钮把不可发送的草稿标成 `URL`。`[测试]` `only_a_plain_http_url_survives` 钉住空缺省、去空白、大小写 scheme 与拒绝列表。

## 候选、批次与页面

- `Http` worker 句柄是 `[HttpLane; HTTP_LANES]`，每条通道一个 `Inbox<HttpCommand, 2>` + `Retained<Report>`；它挂在 `Network` 上，和网络 worker 同一个任务、同一个栈，四条 `lane` future 用 `join_array` 并发跑。
- `HttpCommand` 是 `Get { row, url }` / `Cancel`。命令不再走 `Command`：一次派几条表达不成一个 `Option`，而“哪些行还要发”已经能从状态边沿读出来，由 `HttpSystem` 在 `tick` 里推导；`shared/model/command.rs` 只剩 `Network`。
- `HttpSystem` 每帧先收各通道报告（报告带行号，写回该行并释放通道），再把 STOP 的取消广播到全部通道，最后循环 `HttpState::dispatch` 把仍待发的行派到空通道。先取消后派发，同一帧里的 STOP 与重发不会互杀。时间戳在派发那一帧按通道记，`land` 只做减法。
- `HTTP_LANES = 4`：`embassy-net` 0.9.1 把并发 DNS 查询写死为 4（`MAX_QUERIES`，见其 `src/lib.rs`），第 5 个域名会在出门前报 `Dns`；6 行候选因此最多两波。通道数就是上限，不靠超时降级。
- 一行同时只有一条请求，通道即身份：报告不需要请求号，行号由命令带出，先回来的先写，乱序落地各归各行。同一行的下一条只在该行落地后才会被派发。
- 网关是第一条候选：`Network` worker 从 DHCP 的 `config_v4().gateway` 取到后发布 `Retained<Option<Ipv4>>`，`NetworkSystem` 写进 `HttpState` 第 1 行。没有网关时该行为空、`CHECK` 禁用；`GET` 仍可用输入框或其它候选。网关行不能删、不能手改；断网后保留最后一个网关。请求在飞时到达的新网关会等这一轮全部落地后再写入，避免把旧请求的结果记到新地址下。
- `PageId::Http` 在 `ALL` 中紧跟 `Network`（`ALL` 与菜单展示顺序一致），wire code 仍是数组下标；菜单也把它放在 `Network` 之后。
- `HttpState` 保存候选、每行结果和这一轮的位掩码（`want` / `rows` / `lanes`）；开机 3 行：空网关、`http://detectportal.firefox.com/success.txt`、`http://github.com/`。两条外链只在用户按 `GET` / `CHECK` 时发出，开机、进页和空闲都不外联。容量 6，`ADD` 去重且绝不改写网关行，满时替换最后一行。候选与结果只在 RAM，和语言/主题一样不持久化。
- 页面是 `ScrollPage<HttpBody, 1>`：地址 `TextField`、候选 `Combobox`、`GET` / `ADD` / `CHECK` / `DEL` 四个按钮、结果行、6 行结果表。下拉选中由“字段文本等于哪一行”现算，草稿与选中行不一致时下拉显示为空。`DEL` 删除字段当前匹配的候选；网关行、没有匹配或请求在飞时禁用。
- `GET` 只发当前字段，字段为空时 `GET` / `ADD` 禁用；单请求在飞时 `GET` 变成 `STOP`，其余按钮禁用，结果行显示 spinner。`ADD` 保存草稿，不发送。完成后成功用 success 色、失败用 danger 色。
- `CHECK` 清空旧结果，从网关行开始跑全部候选，4 条同时发出、其余行等通道空出；网关为空时禁用。结果行显示 `OK 成功数/总数`（`OK 2/6`，跨波次单调增，完成后保留到下一次 run）；`FetchReport::Done` 的任何状态码都算成功，只有 `ERR …` 不算。表格逐行显示 `-`、spinner、`200 1256B 85ms` 或 `ERR CONN 5.0s`。`CHECK` 在跑批次时变成 `STOP`。
- `STOP` 把状态里的 `cancel` 置位，`HttpSystem` 向四条通道各发一条 `Cancel`；worker 丢掉当前 future 并以 `Failed(Cancelled)` 报告，行内显示 `ERR STOP`，该通道立刻能接下一条。没有请求在飞的通道收到 `Cancel` 时忽略。
- 耗时在 worker 里按请求计：发送前取 `Instant`，回答（或取消）后把毫秒写进 `Report.answer.ms`，状态层不再按帧做减法。`<1 s` 显示整数 `ms`，否则一位小数秒（`1.2s`、`5.0s`）。结果行和表格带耗时，标题行徽标不带，避免挤掉板卡地址。
- 离开页面不取消批次，结果继续回填；回页即可看到。
- 标题行徽标仍是最近一条结果：成功 `HTTP 200 1256B`，失败 `HTTP ERR CONN`（`LINK`/`URL`/`DNS`/`CONN`/`IO`/`BUF`/`TIME`/`TLS`/`STOP`）。**这个徽标只在 HTTP 页**；Network 页的标题行原先也画同一份报告，没有地址时 `CHECK` 得到 `NoLink` 后 `ERR LINK` 会一直挂在 Network 页上，2026-12-12 起从那里移走（`Network` 页的 `TEST` 也只在有地址时出现）。`[测试]` `format_http` / `format_http_row` / `format_elapsed` 钉住格式，golden 钉住整页像素；`HttpState` 的单测钉住网关填入与去重、删除移位、4 路派发与第 5 行等待、成功计数与完成后保留、单请求清空旧批次、乱序落地、取消后空行不重发、网关中途到达排队、空网关拒绝，`HttpSystem` 的单测钉住一帧填满空闲通道与 STOP 只广播一次。

## 复现与实测

```sh
cd apps/iot
# 开发机起一个服务端（或任意 http:// 地址）
IOT_HTTP_URL=http://192.168.1.10:3000/ IOT_PORT=<s3> moon run iot:flash-s3
```

连上网络后在 `Network` 页点 `TEST` 进入 HTTP 页。拿到 DHCP 后第一行自动填网关；选候选或手输地址点 `GET`，请求在飞时再点一次即 `STOP`。点 `CHECK` 从网关开始跑全部候选，最多 4 条同时发出，`CHECK` 在跑的时候同样变成 `STOP`。`DEL` 删除输入框当前匹配的候选。串口出现 `[WIFI] gateway …`、`[HTTP] 200 1256 B` 或 `[HTTP] failed: …`，标题行同步出现徽标。

## 实测

`[实测]` 2026-12-08，工作树 `d66c8b17`（未提交的并行改动与后续交互修正），`moon run iot:image` 生成版本 `0.1.0-dev.0.20261208.d66c8b1`：

| 板 | app 分区 | ELF | merged.bin |
| --- | --- | --- | --- |
| S3 | 2,371,552 / 6,291,456 B（37.69%） | 3,573,680 B | 16 MiB |
| C6 | 978,720 / 6,291,456 B（15.56%） | 2,680,740 B | 8 MiB |

两块板各自用 `espflash flash` 烧了 `target/.../release/vanling` 并复位启动，启动日志正常、无 panic。S3 上已保存网络，关联后拿到 DHCP 地址、打印 `[WIFI] gateway 192.168.1.1`；C6 没有保存网络，停在 `waiting offline`，走无页面的 Headless 路径。

S3 主栈：启动日志自报 `main stack 82456 B`，与 `nm` 一致（`_stack_end_cpu0 0x3fcd54f8`、`_stack_start_cpu0 0x3fce9710`）；下限 `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = 57,344`，余量 **25,112 B**；本次启动 `[DISPLAY] stack peak 20632 B of 82456 B`，core 1 峰值 `3136 B of 12288 B`。

堆：S3 启动报 `[HEAP] 524288 B in PSRAM`；C6 报 `[HEAP] 131072 B in internal DRAM`。C6 没有页面、不发 GET，四条通道的连接槽与响应缓冲都没有分配。

`[据称]` 真机发请求这一环仍未跑：台架没有人点屏。S3 已在线，进 `Network` 点 `TEST`，选候选或手输地址点 `GET`、点 `CHECK`，即可把 4 路并发、第 5 行等待、`STOP` 真取消与耗时从 host 测试补成实测。
