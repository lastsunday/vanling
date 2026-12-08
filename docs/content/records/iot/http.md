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

`iot-core::drivers::http` 只有与传输无关的那一半：`Method`（GET/POST/PUT/PATCH/DELETE/HEAD）、`Request`（URL、头、体）、`Response { status, body }`、`Status(u16)`、`HttpError`，以及一个 `Client` trait。谁把字节发出去由 feature 决定，所以 host 测试拿一个假 `Client` 就能跑完整条管道。`[测试]` `iot-core` 的 method token、状态边界与请求构造各一条；`workers/http.rs` 用假 `Client` 钉住 `Done { status, bytes }` 与 `Failed(reason)` 两种报告。

`reqwless` 只在 `runtime/feature/network/http.rs` 出现。依赖是 `default-features = false, features = ["log"]`：本轮只做明文 HTTP，不打开 `embedded-tls`，所以二进制里没有 TLS 握手路径（crate 的非可选依赖仍会编译，LTO 剔除未调用项）。`[测试]` `moon run iot:check-s3` 与 `check-c6` 覆盖两个目标。

`TcpClient`、`DnsSocket` 与 `TcpClientState` 都是 `!Send/!Sync`，只能在网络任务里构造；这也是 app 层只持有 `Inbox`/`Retained`、不持有传输的原因。

## 地址是定长的 `Url`

页面和 worker 跨 inbox 传地址，不能各带一个 `String`：`iot_core::drivers::http::Url` 是 `[u8; URL_BYTES]`（64 B）+ 长度，`Copy`、无分配。`Url::parse` 去掉首尾空白，只接受 `http://` 且 host 非空、长度不超限；`https://`、裸 scheme 和超长值都返回 `None`。`[测试]` `a_plain_http_url_survives_trimming_and_case` 钉住去空白、大小写 scheme 与拒绝列表。

地址的输入框是 `Field<URL_BYTES>`。`Keyboard` 与 `keyboard::draw` 原本写死 `FIELD_BYTES`，本轮泛化成 `Keyboard<N>` / `draw<N>`；`Text::set` 供下拉整段替换草稿。`[测试]` host 的 `localpage` 套件与页面测试覆盖。

## 栈与 socket 预算

`embassy-net` 打开 `dns` feature 后，建栈本身占一个 DNS socket，DHCP 再占一个，HTTP 的 TCP 连接第三个：`SOCKETS = 3`。此前只有 DHCP 时是 1。`SETUP_SOCKETS`（2 + 页面 TCP）不变，配网期间另建一个栈。

## 一次请求的边界

- 响应头与体共用 1536 B 缓冲：超出部分读不到，报告里的字节数是实际读到的量。
- 单个请求（DNS + 连接 + 读完）包在 15 s 的 `embassy_time::with_timeout` 里，超时报告 `TIME`。一批最多 6 条，最坏 90 s。
- 不跟随重定向：`github.com` 的明文入口会以 `301` 回来，行内显示 `301 …`。
- 地址从页面来：构建期 `IOT_HTTP_URL` 覆盖缺省 `http://127.0.0.1:3000/`，只作为输入框初值，不再占用候选行。非 `http://` 的值在开机时警告一次，页面仍以缺省值启动，请求按钮把不可发送的草稿标成 `URL`。`[测试]` `only_a_plain_http_url_survives` 钉住缺省、去空白、大小写 scheme 与拒绝列表。

## 候选、批次与页面

- `Http` worker 句柄（`Inbox<HttpCommand, 2>` + `Retained<FetchReport>`）挂在 `Network` 上，和网络 worker 同一个任务、同一个栈。
- `HttpCommand` 是 `Get { url: Url }` / `Cancel`；`HttpIntent` 是 `Get` / `Add` / `Remove` / `CheckAll` / `Stop`。`Cancel` 由 STOP 发出，空闲时被 worker 忽略。
- `HttpSystem` 每帧先给在飞的请求打时间戳，再取走报告写进 `HttpState`。批次里 `apply_http` 把报告记到正在跑的行并返回下一条地址，系统再投给 worker：下一条只在上一条报告被消费后发出，请求严格串行，`Retained` 不会互相覆盖。
- 网关是第一条候选：`Network` worker 从 DHCP 的 `config_v4().gateway` 取到后发布 `Retained<Option<Ipv4>>`，`NetworkSystem` 写进 `HttpState` 第 1 行。没有网关时该行为空、`CHECK` 禁用；`GET` 仍可用输入框或其它候选。网关行不能删、不能手改；断网后保留最后一个网关。请求在飞时到达的新网关会等报告落地后再写入，避免把旧请求的结果记到新地址下。
- `PageId::Http` 追加在 `ALL` 末尾，wire code 仍是数组下标；菜单把它放在 `Network` 之后。
- `HttpState` 保存候选、每行结果、批次和正在跑的请求；开机 3 行：空网关、`example.com`、`github.com`。容量 6，`ADD` 去重且绝不改写网关行，满时替换最后一行。候选与结果只在 RAM，和语言/主题一样不持久化。
- 页面是 `ScrollPage<HttpBody, 1>`：地址 `TextField`、候选 `Combobox`、`GET` / `ADD` / `CHECK` / `DEL` 四个按钮、结果行、6 行结果表。下拉选中由“字段文本等于哪一行”现算，草稿与选中行不一致时下拉显示为空。`DEL` 删除字段当前匹配的候选；网关行、没有匹配或请求在飞时禁用。
- `GET` 只发当前字段；单请求在飞时 `GET` 变成 `STOP`，其余按钮禁用，结果行显示 spinner。`ADD` 保存草稿，不发送。完成后成功用 success 色、失败用 danger 色。
- `CHECK` 清空旧结果，从网关行开始顺序请求；网关为空时禁用。结果行显示 `2/3`，表格逐行显示 `-`、spinner、`200 1256B 85ms` 或 `ERR CONN 15.0s`。`CHECK` 在跑批次时变成 `STOP`，收到 `Cancel` 的 worker 丢弃当前 future 并发布 `Failed(Cancelled)`，行内显示 `ERR STOP`。
- 耗时在状态层计：请求开始的那一帧记 `started_ms`，报告落地时算 `now - started`；`<1 s` 显示整数 `ms`，否则一位小数秒（`1.2s`、`15.0s`）。结果行和表格带耗时，标题行徽标不带，避免挤掉板卡地址。
- 离开页面不取消批次，结果继续回填；回页即可看到。
- 标题行徽标仍是最近一条结果：成功 `HTTP 200 1256B`，失败 `HTTP ERR CONN`（`LINK`/`URL`/`DNS`/`CONN`/`IO`/`BUF`/`TIME`/`TLS`/`STOP`）。`[测试]` `format_http` / `format_http_row` / `format_elapsed` 钉住格式，golden 钉住整页像素，`HttpState` 的单测钉住网关填入与去重、删除移位、批次顺序、耗时、`STOP` 与空网关拒绝。

## 复现与实测

```sh
cd apps/iot
# 开发机起一个服务端（或任意 http:// 地址）
IOT_HTTP_URL=http://192.168.1.10:3000/ IOT_PORT=<s3> moon run iot:flash-s3
```

连上网络后在 `Network` 页点 `TEST` 进入 HTTP 页。拿到 DHCP 后第一行自动填网关；选候选或手输地址点 `GET`，请求在飞时再点一次即 `STOP`。点 `CHECK` 从网关开始顺序跑完全部候选，`CHECK` 在跑的时候同样变成 `STOP`。`DEL` 删除输入框当前匹配的候选。串口出现 `[WIFI] gateway …`、`[HTTP] 200 1256 B` 或 `[HTTP] failed: …`，标题行同步出现徽标。

## 实测

`[实测]` 2026-12-08，`moon run iot:image`（版本 `0.1.0-dev.0.20261208.79ad5da`）：

| 板 | app 分区 | ELF | merged.bin |
| --- | --- | --- | --- |
| S3 | 2,364,384 / 6,291,456 B（37.58%） | 3,567,516 B | 16 MiB |
| C6 | 973,520 / 6,291,456 B（15.47%） | 2,676,172 B | 8 MiB |

两块板都用 `espflash flash` 烧了各自的 `target/.../release/vanling` 并复位启动，启动日志正常。S3 上已保存网络，关联后拿到 DHCP 地址并打印 `[WIFI] gateway …`；C6 没有保存网络，停在 `waiting offline`，也没有页面路径。

S3 主栈（`nm` 读 ELF：`_stack_end_cpu0 0x3fcd5298`、`_stack_start_cpu0 0x3fce9710`）：跨度 **83,064 B**，下限 `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = 57,344`，余量 **25,720 B**；本次启动 `[DISPLAY] stack peak 22472 B of 83064 B`。相对上一版（`0.20261207.c268ecb`，跨度 84,504 B）少 1,440 B。

`[据称]` 真机发请求这一环仍未跑：台架没有人点屏。S3 已经在线，进 `Network` 点 `TEST`，选候选或手输地址后点 `GET`、点 `CHECK`，即可把成功/失败路径从 host 假 `Client`、`format_http` / `format_http_row` 与 golden 的证据补成实测。
