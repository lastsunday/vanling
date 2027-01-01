+++
title = "固件安装"
weight = 30
+++

# 固件安装

本页说明如何将 vanling 固件安装到开发板上。也有[浏览器一键安装入口](../../../flasher/index.html)可用。

## 前置条件

- 一块受支持的开发板（esp32c6：`esp32c6-devkitc-1`；esp32s3：`lckfb-szpi-esp32s3`）
- 一个固件产物。发布产物（含 `merged.bin`）来自 CD release（tag `vanling-iot@x.y.z`）；本地则用：
  ```sh
  # 在 apps/iot 下
  moon run build
  espflash save-image --chip esp32c6 --merge \
    --flash-size 8mb --flash-mode dio --flash-freq 40mhz \
    target/riscv32imac-unknown-none-elf/debug/vanling \
    vanling-merged.bin
  ```
  > **8mb 是实测值**（`espflash board-info` 读出来的，实物就是 8 MB），此前写的 `4mb` 与板子对不上。
  > 两块板各自的实测值：**C6 = 8 MB**、**S3 = 16 MB**（`espflash board-info` 的 `Flash size` 行）。

## 台架上有哪些板，各自是什么定位

不要假设没有硬件——台架上一直接着两块。**端口名每次插拔都会变，不能当标识。**

| 板 | 仓库 feature | 定位 |
|---|---|---|
| 立创·实战派 ESP32-S3 | `lckfb-szpi-esp32s3` | **产品靶**：320×240 屏、FT6336 触摸、双麦+喇叭、QMI8658、PCA9557、GC2145 摄像头 |
| ESP32-C6-DevKitC-1 | `esp32c6-devkitc-1` | **冒烟/仿真靶**：只有 WS2812 和 Boot 键。`UnwiredSpeaker`、面板、Audio 页全是 `None`，**产品路径在它上面不存在**，两者不可互相代替 |

已实测的硬件事实（结论与复现见[开发记录](@/records/iot/_index.md)）：

- **摄像头是 GC2145，不是立创 wiki 写的 GC0308**（`sensor id 0x2145`，读窗口 1616×1208 @5:5）
- **AEC 延迟锁得住，消除量仍无读数**：延迟搜索两次实测全程只动一次；固件的 ERLE 计量器在板上从未出过非零数，唯一的 12.3 dB 来自一次已删除、不可复现的离线 dump

## 两块板同时插着时

`espflash` 会自己挑一个端口，**有可能挑错**（`--chip esp32c6` 配 S3 会直接失败）。先认板再烧 —— 认的是 `board-info` 的 `Chip` 行：

```sh
espflash board-info --port /dev/cu.usbmodem14401   # Chip: esp32c6 → C6
espflash board-info --port /dev/cu.usbmodem1422301 # Chip: esp32s3 → S3

IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-echo-s3
```

不设 `IOT_PORT` 时任务行为与从前一致（`espflash` 自己挑），但两块板都插着时必须设。

## 产物本地生成

产物流程在 GitHub Action（`reusable-iot-build.yml`）与本地等价可运行：Action 异常时，可用本地产物替补生成并上传 release 工件。一键命令（在 `apps/iot` 下）：

```sh
moon run iot:image           # 全部板：ELF + merged.bin
moon run iot:image-c6        # 仅 esp32c6-devkitc-1
moon run iot:image-s3        # 仅 lckfb-szpi-esp32s3
```

> s3 的 Xtensa 构建经 `scripts/iot-xtensa.sh` 按环境分发：espup `esp` 1.100.0.0 工具链齐备（CI/发布）时原生编译；否则用本地 `vanling/xtensa:esp32s3_1.100.0.0` 镜像，首次由 `moon run iot:xtensa-image` 构建（10–20 分钟，之后复用）。同一版本工具链，产物字节一致。Intel Mac 上 1.100.0.0 没有 `x86_64-apple-darwin` 资产，espup 必然 404，devShell 会跳过它。
>
> 1.99.0.0 目前不可用：`check` 能过，但链接时 `__pre_init` 报 `dangerous relocation: l32r`（GCC 15.2 与 16.2 都复现），esp-hal 1.2.2 / xtensa-lx-rt 0.23.0 尚未跟上这次 codegen 变化。

> 依赖缓存：容器按 `-Z build-std` 解析 esp 工具链自带的 `library/Cargo.lock`（含 memchr 2.7.6 等与项目 `Cargo.lock` 不同的版本）。离线缓存不全时，首次构建会自动在线引导补齐一次（日志提示 `bootstrapping once online`），此后构建保持 `--offline`、字节一致，无需手工预热。

`iot:image` 依赖各板的 `build-*` 任务，产物写入仓库根 `dist/`，命名与 CI 逐字符一致：

| 产物        | 命名                                              |
| ----------- | ------------------------------------------------- |
| ELF         | `vanling-iot-<board>-<version>-<target>.elf`      |
| 整片镜像    | `vanling-iot-<board>-<version>-merged.bin`        |

`version` 经 `scripts/version.sh`（读取 `apps/iot/Cargo.toml`）生成，与 CI 的 `DEV_VERSION`（`iot-dev-release.yml`）同源，本地为 `x.y.z-dev.<run>.<date>.<sha>`。

## 单一设备安装

### 1. 浏览器直刷（推荐）

打开 [Vanling 固件安装器](../../../flasher/index.html)（Chrome / Edge 桌面版）：
1. 拖入 `merged.bin`
2. 检查解析出的目标芯片与版本信息
3. USB 连接开发板
4. 点「连接设备」，确认芯片比对通过后点「写入固件」

浏览器直刷基于 WebSerial 与 esptool-js，无需安装任何本地工具。

### 2. ESP Flash Download Tool（GUI）

- Windows：Espressif 官方 [ESP Flash Download Tool](https://www.espressif.com/en/support/download/other-tools)
- 地址填写与 `save-image --merge` 相同：整片镜像写 `0x0`
- SPI 参数按板选：C6 8 MB、S3 16 MB，DIO / 40 MHz（与产物头部写的一致）

### 3. esptool 命令行

```sh
python -m esptool --chip esp32c6 write_flash 0x0 vanling-merged.bin
```

`merged.bin` 已是整片镜像，只需写 `0x0` 一个地址。

## 批量安装

- 逐台并行运行 esptool（同一 PC 多 USB 口）：
  ```sh
  for p in /dev/ttyUSB{0..3}; do
    python -m esptool --port "$p" --baud 921600 write_flash 0x0 vanling-merged.bin &
  done; wait
  ```
- 工厂模式：烧录器支持 CRC32/数据校验，可接入治具流水线；esptool 自带 `mass_mfg`（只读工厂镜像批量烧录模板）可配置 MAC/序列号变量。

## 调试用（开发者）

```sh
# apps/iot 下直接编译并烧录（espflash 在 devShell 提供）
moon run flash
# 或手动
cargo build && espflash flash target/.../vanling
espflash monitor   # console 内带回车重启
```

`espflash monitor` 需要真 tty（picocom 在这台机器上认不出自己的参数）。macOS 的 `script -q <log> <cmd>` 会给它一个 pty 并顺带录一份，所以 monitor 要包在 `script` 里跑。

> `[实测，2026-10-15 更正]` **不要让人去按 RESET 键，也不要「烧录完立刻抓」**（后者是我早先的错误结论）。
>
> 这块板子走**原生 USB**（USB-Serial/JTAG），DTR/RTS 触发的是 *core reset*，**不重新采样 strapping 引脚**，所以任何软件复位都必然落回 `boot:0x23 (DOWNLOAD(USB/UART0))`，刷完根本起不来应用。esptool 的 ESP32-S3 文档（*Leaving Download Mode in USB-Serial/JTAG Mode*）给了出路：`-a watchdog-reset` 劫持 RTC WDT 做一次**真正的系统复位**，strapping 重新采样，于是正常启动（ROM 打 `boot:0x2b (SPI_FAST_FLASH_BOOT)`）。
>
> 抓完整开机日志（先接上、再复位，不丢任何一行）：
>
> ```sh
> espflash flash --chip esp32s3 --flash-size 16mb \
>   --partition-table partitions/lckfb-szpi-esp32s3.csv \
>   --port /dev/cu.usbmodem1422301 -a watchdog-reset target/.../wifi-probe
>
> ({ sleep 4; printf '\\x12'; sleep 30; } | script -q -t 35 /tmp/boot.log \
>    espflash monitor --chip esp32s3 --port /dev/cu.usbmodem1422301 -a no-reset) >/dev/null 2>&1
> ```
>
> 那个 `printf '\\x12'` 是 monitor 里的 `CTRL+R Reset chip`，从同一个 pty 喂进去 = 已接上 + 立即复位；它比烧录时那次复位晚几秒，所以 ROM 第一行也在日志里。`script` 给 monitor 一个 pty 并顺手录一份，加 `> /tmp/x.log` 存盘，别用管道刷屏。

> `[实测，2026-11-01]` 偶尔 watchdog 复位之后 USB-Serial/JTAG 不再枚举：串口**一个字节都没有**（开机日志只剩半行 `esp_image: segment …`），网络也不通，看上去像镜像挂了。**把同一份镜像再烧一次就恢复**，不用重新构建。分辨办法就是这个：重烧同一份能出声 = 枚举问题；仍然静音 = 才去看镜像（同一轮里另一次静音是 core 1 的启动代码写坏了，重烧三次都没用）。

> `[实测，2026-11-23]` 没有 tty 的 shell 里不必再包 `script` 喂 `CTRL+R`：`espflash monitor --non-interactive` 不走 TUI，直接把串口印到 stdout（所以能进文件），配合 `-a hard-reset` 一次抓完；C6 同理（它不支持 watchdog reset）。
>
> ```sh
> espflash monitor --chip esp32s3 --port /dev/cu.usbmodem1442301 \
>   --non-interactive --after hard-reset > boot.log
> ```
>
> `script -q <log> <cmd>` 这条路在 **stdout 不是 tty** 时一个串口字节都不落盘：monitor 收得到（进程一直读写着串口），但只往真正的终端里画，于是日志文件里只剩 espflash 自己的几行元信息。照上面那条旧配方抓日志时若看到文件只有 10 行，先怀疑这一点，不是板子没启动。

> `[实测，2026-12-14]` 上面两条收进 `iot-tool`：自己持有端口、复位、三种条件先到先收——`--until <文本>` 见到即退（大小写不敏感，没见到算失败）、`--idle <n>`（默认 5 s）静默即退、`--secs` 只是硬上限。所以抓一次崩溃是 2 s 而不是等满 20 s：`moon run iot:tool -- log s3 --until panic`；抓开机用 `--until "boot page"`。`--grep <文本>` 再把控制台压到匹配行（`--until` 命中的那行仍会显示），文件里始终是全量——要看的东西别用 `grep` 二次翻文件。到点一定收掉——不会再有 `cat` 占着端口、`espflash reset` 挂住、复位落进下载模式这一串。它按板子选复位（S3 watchdog、C6 DTR）。要**一边跑流量一边看日志**仍用 `cat`，原因见下一条。

> `[实测，2026-12-13]` **要一边跑流量一边看日志，就别用 `espflash monitor`**：它进 `Using flash stub` 之后有时把应用停在那里（串口再没有任何一行、网络也整个不通），于是"这个板子丢包 100%"其实是芯片没在跑。同一个 console 用 `cat /dev/cu.usbmodem1442301 > /tmp/live.log` 直接读，不碰芯片，日志与网络可以同时要。

`[实测]` **C6 是反过来的**：它**不需要** `-a watchdog-reset`，普通 DTR 复位就正常启动，ROM 打 `rst:0x15 (USB_UART_HPSYS),boot:0x1c (SPI_FAST_FLASH_BOOT)`。espflash 会直接拒绝这个选项（`The esp32c6 does not support watchdog reset`），所以 `flash-probe-*-c6` 的任务里不能带它 —— 带了会在最后一步失败，前面的烧录照样写完。

## 构建失败先看 Docker，再看别的

S3 的构建走 `scripts/iot-xtensa.sh`：先试本机 esp 工具链，不全则回退容器。本机那份通常是不全的（`~/.espressif` 下只有 `xtensa-esp-elf` 的 gcc，缺 `bin/cargo` 与 `lib/rustlib/src/rust/library`，`has_native_esp` 因此判否），所以实际构建**依赖 Docker 守护进程**。

> `[实测]` 守护进程挂掉时的报错是 `docker: request returned 500 Internal Server Error ... /docker.sock/_ping`，退出码 125，**不是**任何编译错误。`open -a Docker` 在这种 shell 里经常起不来（进程都没有），`docker desktop start` 才是可靠的那条；`open` 成功时等 `com.docker.backend` 出现即可。
>
> 它的危险之处在于**构建失败后旧二进制仍在**，`espflash flash` 会若无其事地把上一次的镜像刷进板子。退出码被 `grep '^error'` 一过滤就什么都看不见，于是连测三轮才发现。**每次烧录前用 `strings <elf> | grep <新加的日志字面量>` 确认产物是新的**，不要只看命令退出码。

## 启动页与 bench 镜像

`IOT_BOOT_PAGE`（`.cargo/config.toml`，不设时 `menu`，无屏板子退回 `input`）决定固件开机停在哪一页 —— `menu` / `input` / `attitude` / `audio` / `speaker` / `camera` / `network` / `env` / `text` / `widgets`，非法值退回 `input`。它是 `option_env!`，在**编译时**展开，所以要经 Docker 构建时得转发给容器（`scripts/iot-xtensa.sh` 的 `FORWARDED_ENV`）；`moon run iot:build-s3-camera` 把它设成 `camera`，对应 `moon run iot:flash-s3-camera`。`network` 没有对应的 moon 任务，同一条命令手写：

```sh
cd apps/iot
IOT_BOOT_PAGE=network bash ../../scripts/iot-xtensa.sh build --release \
  -p iot-app --bin vanling --target xtensa-esp32s3-none-elf -Z build-std=core,alloc \
  --no-default-features --features lckfb-szpi-esp32s3,console-auto
```

`[实测]` 这一版**不带构建时凭据**，所以设备停在 `setup` 一直扫；`moon run iot:flash-s3` 会重新构建产品镜像并把 `target/xtensa-esp32s3-none-elf/release/vanling` 覆盖回去。开机日志里有一行 `[INPUT] page is now Network`（每页都打，带实际页名），所以「这一版真的停在那页」不用猜。

`IOT_LANG=en|zh|zh-hant` 走同一套 `option_env!` 与 `const fn`，落成 `const LANG`；开机日志 `[IOT] words in En` / `[IOT] words in ZhHans` / `[IOT] words in ZhHant` 是它生效的证据。三种语言的字面量本来都在二进制里（运行期还能切换），所以只能看这行日志，grep 中文串证明不了构建期选择。

`IOT_THEME=dark|light` 同样在构建期落成 `const THEME`，只决定开机调色板；运行期菜单里可随时切换。开机日志 `[IOT] words in En, theme Light` 是它生效的证据，非法值退回 `dark` 并打一条警告。

`IOT_HTTP_URL` 只作为 HTTP 测试页输入框的构建期初值，不占候选行；不设时输入框为空，候选只有开机预设（网关、Firefox、GitHub）。只认 `http://`：`https://` 或不带 scheme 的值会在开机时警告一次，页面仍以空输入框启动，请求时把不可发送的草稿标成 `URL`。细节见 [HTTP 客户端记录](@/records/iot/http.md)。

`[实测]` **启动页只能在构建期解析**，运行时连字符串都不许碰。曾经在启动时解析（`option_env!` 的 `&'static str` 经 `trim().to_ascii_lowercase()` 变成 `String` 再查表），只要构建带了 `IOT_BOOT_PAGE`，主任务的水位就从 42,392 B 涨到 46,728 B、连接那一刻的栈用掉 27,745 B（不带变量时 23,409 B），随后在 `[WIFI] … joining` 之后必崩：`StoreProhibited`/`LoadProhibited` 死在电台 blob 自己的 `free`/`event_post` 里，而不是栈检查报错。现在 `boot_page()` 读的是 `const BOOT_PAGE`（`const fn` 做大小写与去空白比较），`IOT_BOOT_PAGE=attitude` 的构建与产品构建逐项同值（`main stack 65,976 B`、峰值 `42,392 B`）并正常拿到地址。越界为什么落在电台任务上，见 `records/iot/hardware-constraints.md` 那一节；约束本身不依赖机制：**bench 镜像与产品镜像必须在同一张栈预算里，启动页在构建期落成常量就是它的前提。**

> `[实测]` 这两个任务**不能**共用一个产物路径。`build-s3-camera` 与 `build-s3` 曾都声明 `target/.../release/vanling`，而 `flash-s3` 和 `scripts/iot-image.sh` 都读那个文件 —— 谁最后跑谁决定刷进去的是什么，moon 命中缓存时不会把自己的写回去，于是"烧产品固件"实际烧的是 camera 固件。现在 bench 构建前后保存/还原产品镜像，另存 `vanling-camera`，两个镜像并存。

> `[实测]` `option_env!` 确实被 cargo 指纹跟踪：同一份源码只改 `IOT_BOOT_PAGE` 就会重编，两个产物字节不同。因此上面的问题只是共享路径，不是缓存键 —— 不需要 `touch` 源文件。

## 设备网页

固件里带一份静态 SPA（源码在 `apps/iot-ui/`，`dist/` 在构建时编进镜像）。访问分两种：

- **局域网**：设备连上网络后，服务随关联存活。串口日志 `[WIFI] Connected, address a.b.c.d` 给出地址（面板的 Network 页也显示），浏览器打开 `http://a.b.c.d/` 或 `https://a.b.c.d/`（按下方访问配置）。除 `GET /api/v1/hello` 外，所有 `/api/v1/*` 都要 `X-Device-Key`；SPA 会提示输入 key。控制台是多设备的：设备清单（地址 + key）存浏览器本地，可手动加入任意设备；形态 1 的远程设备状态、动作、媒体与 `describe`/`manifest` 全走 `/ws`（按视图 `sub` 字段名列表，首帧全量、之后 `diff`），远程镜像与场景分别走 `/ws/mirror`、`/ws/scene`（连接后的首条 `hello` 内带 key，按与 `/ws` 相同的模型校验，key 不入 URL），本地 Setup/KeyGate/Scan/Cert 仍用同源 REST。设备在 `describe` 里给出身份与由 `roles`/`backed` 和板卡 feature 生成的 manifest，页面按 manifest 导航，未知模块或版本不匹配降级为通用面板。
- **配网热点**：S3 的产品档默认在面板里配网（`SetupHost::Panel`），要在 Network 页切到 AP 才会开热点；C6 默认就是 AP。热点地址是 `http://192.168.4.1/`，页面直接进配网向导，`POST /api/v1/session` 会免 key 给出当前那把，配网页再把它存进设备。

接入局域网后的访问方式在配网页设置（`GET/POST /api/v1/web`，仅 setup 且要带 key）：`http`（80 端口）、`https`（443 端口）与 `redirect`（80 自动跳转到 HTTPS），默认三者全开，HTTP 与 HTTPS 不能同时关，`redirect` 需两者都开。开启跳转时 80 只做轻量跳转器（其余 301 到 `https://<host><path>`），但仍放行明文 `GET /ca.der`；HTTP 与 HTTPS 同时开且不跳转时两端都提供完整页面；仅 HTTP 只有 80；仅 HTTPS 只有 443、不监听 80。无 TLS 构建强制 HTTP-only；配网热点本身始终是纯 HTTP。配置写进 `creds` 单版本 1 的记录，下次连接生效。

浏览器信任设备 CA 前可先从 `http://<ip>/ca.der`（或跳转模式下的 80 端口）取得 CA DER，也可打开 `https://<ip>/ca.der`；80 关闭时只能从 HTTPS 或预装取得。

`key` 是设备上的持久口令：每次启动先读 `creds`，已有 key 直接沿用且永不覆盖；记录里没有 key（包括旧固件留下的零 key）时，启动立即生成一把并写进 `creds`，所以重启与 ELF 固件更新（如 `moon run iot:flash-s3`）都保持同一把 key；只有写盘失败才退化为本次启动有效并在串口告警。配网页也可用 `POST /api/v1/key` 改成自选 8 位（A–Z / 2–7）。注意整片写 `merged.bin` 到 `0x0` 会清空 `creds`，设备下次启动会生成并保存一把新 key。串口开机日志始终有一行：

```text
[WEB] device key ABCD2345
```

丢了 key 就进 setup AP 的配网页看或改，或复位后看串口这行；S3 面板 Server 页的 `KEY` 行是同一把。旧的无 JS 配网页已删除，页面只由 SPA 提供；产品构建缺 `apps/iot-ui/dist` 会直接失败（`IOT_WEB_REQUIRED`），裸 `cargo check` 与 `web-sim` 仍可在无 SPA 下编译，页面路径答 `503`。

不带 `Accept-Encoding: gzip` 的客户端对静态文件会得到 `406`：默认构建只放 gzip，省 flash。要同时放原始副本用于调试，构建时设 `IOT_WEB_ENCODING=both`；`none` 则只放未压缩。都在 `build.rs` 里读，属于构建期输入。

不开板也能走同一套路由：`moon run iot:web-sim` 在 `127.0.0.1:8099` 起宿主服务，key 默认 `DEMO1234`（`IOT_WEB_KEY` 可改），`IOT_WEB_SETUP=1` 模拟配网热点，扫描列表是合成的。它复用固件的 `web::route` 与 `DeviceManager`，所以页面、鉴权与动作都能先在浏览器里验。

改页面时另开 `moon run iot-ui:dev`（Vite，固定 `host: 'localhost'`、端口 4201，`/api` 代理只指向 `web-sim`）；不开放通配 CORS，也不用 proxy 绕 CORS。dev 下默认不探测同源 `/api/v1/hello`（没起 `web-sim` 时 `http://localhost:4201/api/v1/hello` 返回 502，它也不是真机接口），也不把 `localhost:4201` 当成设备；要联调模拟器或配网页，先 `moon run iot:web-sim`，再用 `VITE_WEB_SIM=1 moon run iot-ui:dev` 启动，此时启动探测与本地 Setup/KeyGate/Scan/Cert 才走 `/api` 代理。要调试真实设备，可在 dev 下设 `VITE_DEVICE_ADDRESS=<设备 IP 或域名>` 预填添加弹窗的默认地址（仅 `import.meta.env.DEV` 读取并归一化，key 仍由 UI 输入），打开 `http://localhost:4201` 后逐台手动添加多台真机，各自保存地址与 key 并建立独立的 `ws://<ip>/ws` 或 `wss://<ip>/ws` 会话（HTTPS 设备需先信任设备 CA，见上）；远程状态、动作、媒体与 `describe`/`manifest` 都走 `/ws`，同源 REST 只用于设备自带页面与本地 Setup。`http://localhost` 是 loopback 源，不触发 Local Network Access；从非 localhost 页面访问私网/回环设备时，控制台按地址空间查询 `local-network` / `loopback-network` 权限，`prompt` 需用户点击授权、`denied` 给出修复提示，并在卡片/工作台/添加弹窗提示。`VITE_DEVICE_ADDRESS` 不保存 key、不写进配置或环境变量的提交版本。`apps/iot-ui/dist` 是构建产物，由根 `.gitignore` 排除；固件构建前 `iot-ui:build` 会自动生成它。

页面自己的测试：`moon run iot-ui:test`（vitest + jsdom，两条入口的启动、多设备/WS 会话/manifest/图表数据与姿态/环形缓冲，以及 Web 配置、dev 地址与 LNA 门控）与 `moon run iot-ui-e2e:e2e`（Playwright，首次下载 Chromium，在 `vite preview` 上跑同一组启动）。

无屏且没有保存过网络的板子（例如 C6）不会自己开配网热点，链路直接停在离线等待，所以页面打不开；给它编译期凭据（`IOT_WIFI_SSID` / `IOT_WIFI_PSK`），或先在带屏设备上配好网络。

## 固件构成

发布产物的 `merged.bin`（`save-image --merge`）为整片 Flash 镜像：

| 段        | 地址       | 说明                           |
| --------- | ---------- | ------------------------------ |
| bootloader| `0x0`      | 二级引导程序，固定脚本产物     |
| partition | `0x8000`   | 分区表                         |
| app       | 见分区表   | vanling 应用 + 数据            |

> 布局以产出 bin 时实际分区表为准；安装时整片写 `0x0` 即可，不必单个段分别写。

> **整片镜像会清空设备侧凭据与数据**：`merged.bin` 从 `0x0` 覆盖整片 Flash，抹掉 `creds`（Wi-Fi、设备 key/SERVER KEY、CA 标量、日志设置）及 flash 分区（含 flash 回退录音）；TF 卡上的文件不受影响。刷完后设备会生成并保存一把新 key，浏览器里保存的旧 key 随之失效，需要重新读取并更新。日常更新用 ELF 的 `flash-*` 任务，只写应用区，保留 `creds`、现有 key 与数据分区。

**分区表由本仓库提供**：`apps/iot/partitions/<board>.csv`，`flash-*` 与 `scripts/iot-image.sh`
都显式传 `--partition-table`。两处必须指向同一张表 —— 镜像任务与烧录任务各写一份时，谁最后跑决定设备上是什么布局，而两边都编译通过。

两张表都不是默认布局，各有原因（详见各 CSV 内的注释与
[Wi-Fi 实现记录](@/records/iot/wifi.md)）：

- **factory 6 MB**（espflash 默认 1 MB）：S3 链接了 Wi-Fi 驱动的预编译 blob，固件放不进 1 MB；C6 取同样的槽位大小，给点阵表与后续页面留余量。物理容量 C6 是 8 MB、S3 是 16 MB，所以合并镜像与烧录必须分别带 `--flash-size 8mb` / `16mb` —— espflash 默认按 4 MB 算，装不下 6 MB 分区。
- **`phy_init` 4 KB**：驱动首次启动把射频标定写在这里，两块板都保留。Xtensa 的恢复钩子实现为 `todo!()`，但实测 `esp_wifi_init` 不 panic、扫描正常，所以没有去掉它。
- **整片镜像重刷会覆盖 `nvs`/`creds`**：任一台板写 `merged.bin` 到 `0x0` 都会清掉已保存的网络、设备 key 与日志设置，刷完要重新配 Wi-Fi 并更新浏览器 key；ELF 更新（`flash-s3` 等）不动 `creds`。

## 浏览器安装原理

安装器页面是完全静态的（托管于 GitHub Pages）。`docs/static/flasher/` 内含：

- `index.html` + `main.js`：自解析镜像头（magic `0xE9`、chip ID、flash 参数、段表、XOR 交叉校验、app 描述符 `0xABCD5432`）。
- `vendor/esptool-js@0.6.0.bundle.js`：Espressif 官方 WebSerial 烧录内核（Apache-2.0）。

不受 OTA（联网升级）影响：安装器解决首次刷入与整机还原，OTA 解决后续增量升级。