# AGENTS.md

专用于 vanling 仓库的 AI 代理指令。优先遵循以下原则（降序）：

1. 保持代码库一致性（风格、模式、架构）
2. 首选已有的 crate/packages，不引入新依赖
3. 所有修改必须通过对应目标的检查：server/UI `cargo check` + `moon run server-ui:typecheck`；IoT `moon run iot:check-s3` + `moon run iot:check-c6` + `moon run iot:check-host`

## 证据纪律

坏读数比没有读数贵：它会变成前提，后面的方案全建在上面。

- **仪器与语境**：先说清这条命令覆盖哪条路径，一次只放一个变量。设备吞吐必须同时报窗口大小、TLS 开关、并发任务、RTT 分布；缺一项只能写 `[据称]`，换了 TLS、时钟或页面的两组数不是对比。
- **时效**：引用 records 前看构建指纹与日期，过期先重测；`[实测]` 不随代码保鲜。
- **量级服从硬界**：与物理或架构界差一个量级（PHY 72 Mbps 读成 1.3 Mbps、240 MHz 上 P-256 签名读成 1.4 s）先怀疑仪器，不写结论。
- **独立仪器**：设备对主机参考（`iperf3`/`ping`），实现对第二个实现（`opus1` 对 `opus-pure`）。可重复 ≠ 有效。
- **机制优先**：代码里读得出的结构缺陷直接修，量级只用来排优先级、定参数；被推翻两次就停下解释，去查上游 issue / release notes / 默认值（静默丢帧常只写在那里，如 esp-hal #6698）。

判据：每个设计决策要能指出它引用的数字过了上面哪几条；过不了就先测。

## 关键命令

| 用途      | 命令                                                                                              |
| --------- | ------------------------------------------------------------------------------------------------- |
| 运行后端  | `moon run server:run`                                                                             |
| 运行前端  | `moon run server-ui:dev`                                                                          |
| 检查 Rust | `cargo check`                                                                                     |
| 检查 TS   | `moon run server-ui:typecheck`                                                                    |
| 运行测试  | `cargo test --package api`（Rust）/ `moon run server-ui:test`（前端）/ `-- <test_name>`（单模型） |
| 格式化    | `cargo fmt --check && cargo clippy -- -D warnings`（pre-commit 已拦）                             |
| IoT 检查  | `moon run iot:check-s3`（真实编 S3 目标）/ `check-c6`（C6 目标）/ `check-host` / `check-features`        |
| IoT 探针  | `moon run iot:probe-camera-s3`（另有 `audio`、`multicore`、`demand`、`aec`），配对 `flash-probe-*` 烧录      |
| IoT 产物  | `moon run iot:image`（ELF + merged.bin，可从 `apps/iot/` 运行）                                     |
| 宿主诊断  | `moon run iot:tool -- log s3 --until panic`（另有 `flash <s3\|c6>`、`reset`、`elf stack\|ram\|symbol\|addr\|disasm`） |

## ❌ Never

- 用非 Edition 2024 的 Rust 语法（`'_` elision、旧式 `impl<T>` bound）
- 提交生成文件（`dist/`、`target/`、`node_modules/`）或手改 `flake.lock`
- 跳过 pre-commit hooks（`--no-verify`）、在 async 代码里用 `span.enter()`
- 自动提交或推送；为让检查通过而放宽断言、缩小范围、降低覆盖或跳过检查
- 把真机标识写进仓库任何位置（文档、代码、注释、夹具）——SSID、口令、BSSID、板卡 MAC 一律用合成值，实测证据只留信道/信号/加密这类不指向谁的数据

## 技术栈

Edition 2024 / Mantine v9 / zod v4 / `@vitejs/plugin-react-oxc` / sherpa-onnx / rig-core / rmcp / Flutter WIP；完整依赖见 `apps/server/Cargo.toml` / `apps/server-ui/package.json`

## 工作方式

- **验证与汇报**: 先确认命令真的检查了改动的模块（S3 以 `check-s3` 为准）；静态量与构建期取值不在任何 check 内，见 `roadmap/cheatsheet.md#blind-spots`。报结论附实际执行的命令与结果，没跑过的不写成通过，未测项归 `docs/content/records/`。
- **宿主工具两处**: 通用命令在 `apps/devtool`，IoT 专属在 `apps/iot/crates/tool`——抓日志 `iot-tool log`、读尾 `devtool tail`、等端口/HTTP/文件 `devtool wait`；不写 `sleep` 轮询，临时脚本不留在仓库。
- **只问阻塞问题**: 规则或证据已解决的直接做；只有阻塞且代价高的选择才问，一次问完并附默认项。
- **写完更新本文件**: 同一错误**复发**时才补，补前删掉过时条目，净行数不增；批量改先备份、每次替换带断言、改完立刻编译。

## 上下文纪律

- **最小读取**: 先用 `rg -n`/`--max-count` 定位再按行读取片段；禁止整文件 `cat`、宽范围 `sed`/`git show`；压缩后信任 checkpoint 摘要，只重读要改的片段。
- **最小输出**: 构建/测试/搜索输出必须过滤或截断（如 `2>&1 | tail -n 80`、只跑相关目标或单个测试）；不把完整日志倒进上下文；大输出落盘只留路径。
- **降档**: 发现上下文异常快速消耗时立即切到上述最小输出模式，并在汇报中说明。
- **压缩计数**: 会话首个动作向 `$HOME/.local/share/opencode/context-compactions.log` 追加 `start <UTC ISO8601> session=<id>`；每次收到 `<conversation-checkpoint>` 后在动作前追加 `<UTC ISO8601> session=<id> compact=<n> since_prev=<duration|first> actions=<工具轮次|?> fast_fill=<yes|no>`（`compact` 从同 session 上一条记录累加，读取只用 `grep 'session=<id>' "$LOG" | tail -n 1`）。首次或间隔 `<10 分钟`、或 `actions ≤ 10` 时记 `fast_fill=yes` 并按降档工作；目录不存在先 `mkdir -p`，只追加不提交。

## 边界

### ✅ Always

- **路由**: `create_routes(state)` → `OpenApiRouter`，经 `create_router` 的 `setup_*` 注册；禁止直接挂载主路由
- **AI 模块**: `XxxManager::init(config).await` 初始化 → `global().default()` 取用；禁止 `new()` 直接实例化
- **日志**: tracing 必带 `component` + `event`，格式 `tracing::info!(component = "x", event = "y", key = %v, "msg")`；行格式 `[<组件> msg] component=x event=y [session_id=…]`；console→`FmtSpan::NONE`、file→`FmtSpan::CLOSE`；禁 `#[instrument]`/`println!()`
- **界面组件**: 改界面前先查现有组件：设备侧看 `apps/iot/crates/ui-core/src/shared/ui/widgets/` 与 `shared/page.rs`，网页侧看 `@mantine/core` 及 `apps/iot-ui/src/components/`、`apps/server-ui/src/components/`；能复用就不自绘或新建，自绘/新建须说明现有组件为何不适用
- **测试**: `apps/server/api/tests/` 按功能分类；每次修改增/改对应测试
- **注释与证据**: 判据是 reviewer 会不会在此提问；不复述名字/类型/值/文件名。`//!` ≤3 行、`///` 一句话、`//` 只写 Why 与当前硬约束，超 3 行的论证搬 `records/`。`# Safety`、`// SAFETY:`、hazard 与已知限制只可收紧、不可删除；不写历史叙事。
- **IoT 分层与服务**: `iot-core → iot-chip-esp → iot-bsp-esp → iot-app`，接线只在 bsp 板模块（`Board::new` 固定引脚、业务零引脚号）；`services/` 只有 Page 与 Service，跨页只走 `BusinessIntent`。见 `iot/architecture.md`
- **IoT 组合与 feature**: 组合点 = bin 板清单（能力 move 注入，缺能力即编译错）；一个软 feature = 一个模块，消费者禁 `#[cfg(feature=...)]`，能力经 trait 注入。见 `iot/features.md`
- **IoT 日志与产物**: 只用 `log` façade，通道由 `iot-chip-esp` 初始化（业务代码禁 `println!`）；`iot:image` 的 ELF + merged.bin 与 CI 同名同版本。见 `iot/flashing.md`
- **API 删除与重命名**: 删除按「是否常规能力 + 未来是否需要」判，调用计数只说明还没走到；下载器加 `--data-dir ../../data` 并从 `apps/server/` 执行，重命名确认旧名无残留再收工

### ⚠️ Ask First

- 添加新 crate / npm package
- 修改 `flake.nix` / `flake.lock`。版本号在 `versions` attrset，平台数据在 `platformData`。升级 moon/sherpa-onnx 请用 `scripts/update-moon.sh` / `scripts/update-sherpa-hashes.sh`
- 新增/回归 IoT 软 feature（非硬件轴的能力/行为开关）——先过 `iot/features.md` 四判据
- 数据库 schema 变更或修改已有迁移
- 删除已有文件或模块
- 为 TODO/roadmap 文档分配或修改优先级：语义依据 `docs/content/roadmap/worksheet.md` 的「优先级说明」；**分辨不清时必须问人类，禁止自行推断**

### Definition of Done

- [ ] `cargo fmt --check && cargo clippy -- -D warnings` 零警告
- [ ] 对应目标的 typecheck 通过（IoT：`check-s3` + `check-c6` + `check-host`）
- [ ] 新增功能有对应测试
- [ ] 无遗留 `console.log`
- [ ] 计划项全部完成，或未完成项已写进 `docs/content/records/`（含阻碍），不在汇报里另开清单

## 硬件

台架上一直接着两块板，**不要假设没有硬件**：`lckfb-szpi-esp32s3` 是产品靶，`esp32c6-devkitc-1` 只有 WS2812 和 Boot 键、产品路径在它上面不存在，两者不可互相代替。**端口名每次插拔都会变，两块都插着时烧录必须带 `IOT_PORT=`**（`IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-s3`），否则 `espflash` 自己挑一个、可能挑到 C6。认板、定位与抓串口见 `docs/content/development/iot/flashing.md`。

## 环境

首次: `curl -sSf -L https://install.lix.systems/lix | sh` → `nix develop`（全功能：Rust + Node + Flutter + Android SDK）。`.envrc` 自动执行 hook + commit template。

## 参考文档

> 深度知识与操作流程见 `docs/content/development/`；卡住时先读对应域，再 `rg` 搜索 + 参照同类测试。

- **server**: `server/architecture.md` — 架构与数据流 / AI Manager / 新增模块路径；`roadmap/worksheet.md` — 唯一的优先级与待办清单（开工入口）；`roadmap/_index.md` — 结构与流程图；`discussions/positioning.md` — 定位与取舍参考
- **iot**: `roadmap/cheatsheet.md` — 常用命令速查 / 端口与复位 / 症状首查；`iot/architecture.md` — 架构与启动流程 / 新增板 / 新增芯片；`iot/features.md` — 软 feature 判据与内聚；`iot/flashing.md` — 台架有哪些板 / 烧录 / 抓串口
- **clients**: `clients/server-ui.md` — 新增页面路径
- **多语文档**: 维护规则见 `development/_index.md`
