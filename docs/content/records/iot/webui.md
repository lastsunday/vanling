+++
title = "设备网页实现记录"
weight = 67
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 设备网页实现记录

设备自带一份静态 SPA：浏览器是显示方，设备只发语义事实与动作结果。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有实测数字并附复现方式，**`[据称]`** 未复现、仅留痕。

## 为什么不把页面画给浏览器

`FrameSnapshot` 与 `PageSnapshot` 是设备内的帧事实（相机帧、输入草稿、重绘节流），发出去就是远程显示，不是 WebUI。网页只读 `WebState`：页面、链路、表面角色与能力、灯、背光、glow、音频、播放、静音、健康计数与丢弃计数；动作按设备已有的 `BusinessIntent`/`NetworkCommand` 落地，所以面板与网页走同一条业务路径。`[测试]` `WebState::json` 的长度与字段有单测，`app::web` 的路由测试钉住鉴权、静态回退与动作翻译。

## 控制台的信息架构

控制台在 `apps/iot-ui/`，是多设备去中心化的：设备清单（地址 + key，可选标签与卡片顺序）存浏览器 `localStorage['vanling.devices']`，旧的 `vanling.device-key` 迁为同源设备，任意地址 + key 都可手动加入，不集成 `apps/server`。哈希路由 `#/device/<address>/<selection>`；首页标题「控制中心」不设页头说明，有设备时右下角 `Affix` 悬浮添加按钮（移动端让开底部导航与安全区），空状态保留居中添加入口。设备列表改为单列通栏卡片（状态、名称/地址、芯片/固件、拖拽手柄与 ⋯ 菜单：编辑/前移/后移/移除；不再按宽度分 2–4 列），编辑设备弹窗的设备密钥用 `PasswordInput` 默认隐藏并可切换显示/隐藏，标签留空保存会清除旧标签，折叠摘要按能力显示遥测（应用堆占用条与曲线、RSSI 与音频电平曲线、运行时间、HTTP 请求、动作计数、丢弃意图、当前页面；单列 Grid、`minmax(0,1fr)` 列宽与显式图表高度，网格内积木互不重叠）、六轴（横滚/俯仰/相对偏航、加速度/陀螺仪与复用 `AttitudeScene` 的紧凑 3D 板卡）和活跃任务（紧凑行：任务名与停止按钮；文件播放显示文件名、状态徽标、细进度条、已播/总时长与停止；播放静音与摄像头帧率按能力显示；卡片头部只保留任务计数徽标与弹出列表，不再画任务波形或电平曲线），无对应硬件的区域不占位；摘要只订阅 `SUMMARY_FIELDS`。卡片头部不再放快捷入口，提示音、静音与设备音量只留在媒体音源区，不在摘要重复。点标题按钮原地展开为标签工作台（概览与控制、显示与灯光、媒体、姿态、系统与网络，及未知 manifest 的通用模块，只显示 manifest 中存在的模块；展开态摘要常驻在工作台上方，收起只卸载内联工作台并保留当前标签；展开集合存 `localStorage['vanling.device-expanded']`，可同时展开多张）。独立设备页的概览保留活跃任务块（`DeviceControls`，紧凑任务行与停止）、完整遥测与按身份/网络/运行/角色与能力分组的 `DeviceFacts`（证书、密钥与 API 列表仍在 System 页）；卡片展开态隐藏与摘要重复的遥测，只保留状态/能力/活动与 `DeviceFacts`；模块入口不再跳路由，改为在标签页中复用原页面组件；标签工作台可「放大工作台」到 `min(1280px, 96vw)` × 90vh 弹窗（移动端全屏），关闭弹窗不跳路由、不停止任务、保留当前标签；「打开完整控制台」才进入原 `#/device/...` 路由并保留侧栏与深链接。`DeviceCard`（展开态）与 `DeviceWorkspace` 懒加载，矩阵详情与卡片共用控件/任务/六轴/设备信息组件。卡片排序用原生 HTML5 拖拽（仅手柄启动，落点高亮）或菜单前移/后移（兼顾键盘与触屏），写回 `vanling.devices` 并跨标签页同步，`deviceStore.move/place` 校验地址后原位交换/移动到目标槽位。单设备页用 AppShell（桌面左侧栏、手机底部导航/抽屉，小范围局部切换用 SegmentedControl），页头保留返回、告警与连接等待；设备页页头收敛为标题（语义 `h1`）、连接状态与地址，重复的芯片/固件/MAC 行与时间戳移除（manifest 不兼容时保留回退信息，明细交给 `DeviceFacts`）。顶栏左侧为品牌，中部提供搜索式触发入口（桌面显示搜索框与 `Ctrl/Cmd+K` 快捷键提示、移动端为图标，打开现有 `CommandPalette`）、设备状态摘要按钮（在线/总数、需关注数与活跃任务数，活跃任务徽标即使为 0 也常显占位，点击打开设备矩阵）与设置弹窗（明暗、五套配色与语言开关）；另有懒加载的设备矩阵弹窗（`min(1600px, 96vw)` × 92vh，移动端全屏；顶部设备数/在线/离线/活跃任务/已勾选统计，搜索、状态与能力筛选、可排序表头、固定表头与设备列；列为勾选框/设备/状态/网络/资源/任务进度/六轴/操作结果/行内快捷操作）。行勾选用于批量操作，行内快捷按钮只作用于该行；批量工具栏按播放、灯光、任务分组，只作用于当前可见的已勾选项，未选时禁用，逐设备反馈并显示汇总，筛选或选择变化清空旧反馈并裁剪不可见行的勾选；右侧详情栏展示同源快捷控制、任务、六轴与完整设备信息，支持编辑/移除与在当前弹窗内打开设备工作台，返回时保留搜索、筛选、排序与勾选。批量动作复用 `deviceActions.ts` 与客户端 `DeviceSession`，不改后端、不引 CORS。侧栏按物联网语义分组：概览 / 感知 / 控制 / 媒体 / 连接 / 系统。视觉采用五套扁平语义主题：默认石墨遥测（`graphite`），另可选 Catppuccin 柔雾（`catppuccin`）、Nord 极地冷灰（`nord`）、ISA-101 工业灰（`isa101`）与密集控制台（`unifi`）；通过 `html[data-deck-theme]` 与 `data-mantine-color-scheme` 组合切换明暗，配色写 `localStorage['vanling.palette']` 并由 `index.html` 预置。样式只用 `--deck-*` 语义 token、1px 边框与单层阴影，无 `backdrop-filter`/发光/渐变，并尊重 `prefers-reduced-motion`。

远程设备的状态、动作、媒体、设备信息与 manifest 全部走 `/ws`，远程模式没有 REST 动作回退；本地 Setup/KeyGate/Scan/Cert 仍用同源 REST（`/api/v1/session`、`/api/v1/scan`、`/api/v1/cert`、`/api/v1/hello`）。`DeviceConnection` 持一条控制 socket 和 `/ws/video`；`DeviceSession`（React 之外的 store，浏览器环形缓冲保留趋势历史）按设备地址复用，并用 `BroadcastChannel` 让同地址多标签页共用一个 leader socket：其它标签页经 channel 转发动作/媒体/字段请求，leader 取请求字段并集发 `sub`，非 leader 卸载或 `pagehide` 发 `gone` 后重算并集。`sub` 发的是字段名列表（逗号分隔），设了掩码后的首帧 `state` 仍是全量，后续 `diff` 只带变化且被订阅的顶层字段到 `d`，客户端浅合并。视图按需用 `session.setFields` 订阅字段，字段请求按 owner 保存并跨标签页取并集，owner 卸载时只撤销自己的请求；`DeviceSession` 构造器的初始 owner 请求是空数组而不是 `null`，首次显式 `setFields` 前 `effective` 仍为 `null`（订阅全部，不发 `fields:""`），`fieldsRequested` 让之后的并集（含空集）照常发送；卡片摘要只订阅 `SUMMARY_FIELDS`，工作台只订阅当前标签页字段，矩阵为每台设备（含被筛选隐藏的行）登记摘要字段请求，概览与未知 manifest 订阅全部；`MediaController` 按设备地址常驻媒体任务，订阅 `/ws` 与 `/ws/video` 的二进制回调并转交 `MediaSession.handleBinary`，dispose 时退订；离开页面只解绑 canvas/preview，仅显式停止、移除设备、断线、`pagehide` 或 dispose 时发 `audio:false` + `closeVideo` 并停止播放，页面提示关闭标签页会中断浏览器侧供流。`DeviceConnection` 只在 `verifyKey` 时承认 `1000/1000` 关闭，其余关闭一律交给重连/失联。

模块导航由 `describe` 回传的 manifest 驱动（`api:"/api/v1/manifest"` 是语义标识，不是 HTTP 路由；`version:1`；每个 `modules[]` 含 `type`/`instance`/`version`/`fields`/`groups`/`actions` 与可选 `assets`）。`system`/`network`/`display`/`lights`/`motion`/`audio`/`playback`/`camera`/`recording` 映射到已知视图（`playback` 与 `recording` 归入 `audio`，`recording` 模块带 `fields:["recordings"]` 与动作 `recording`）；工作台把视图合并为五标签：`display`/`rgb` → 显示与灯光，`audio`/`camera` → 媒体（对应子页），`network`/`system` → 系统与网络，`overview`/`attitude` 保留；侧栏与 `#/device/<address>/<selection>` 深链接仍使用细粒度视图，旧 `state`/`media`/`playback` 继续归一为 `attitude`/`audio`；未知模块类型或版本/API 不匹配时保留模块但降级为通用面板（`GenericModule` 按 `fields` 只读渲染，过滤未知字段名）；没有 manifest 时按 `roles`/`backed` 合成同一份模块列表。设备仍按**表面**与**能力**显示，而不是按产品名。

- **显示**（`Display`）只调屏幕背光，只有 `SurfaceRole::Screen` 才出现；没有屏幕的设备（C6）没有这个视图。
- **RGB** 管两种颜色表面：屏幕的**辉光**（`glow`，`scope`/`pattern`/`period`/`hue`/`peak`）与灯珠的**自身光**（`lamp`，`off`/`solid`/`breath` 加亮度、色相、周期、效果）。`S3` 只有屏幕（只出辉光卡），`C6` 只有 `SurfaceRole::Lamp`（只出灯珠卡）。背光与颜色是两条独立路径：背光只改屏幕亮度，屏幕颜色只由辉光决定；灯珠不参与屏幕绘制。
- **概览**（`Overview`）：独立设备页只保留活跃任务块（`DeviceControls`，紧凑任务行与停止）、只读遥测（当前页面、应用堆空闲/最低/总量、HTTP 请求、动作计数、丢弃意图、运行时间、CPU）、一行网络摘要与链路（SSID/地址/MAC/信道/RSSI/加密/已保存）、能力徽章、各表面当前状态与活动（音频/播放相位与静音状态），以及 `DeviceFacts` 分组明细（身份、网络、运行、角色/能力；证书、密钥与 API 列表仍在 System 页）；卡片展开态隐藏与摘要重复的遥测，仅保留状态/能力/活动与 `DeviceFacts`；不出现录音/播放写动作，提示音/静音/音量不在概览重复，堆、信号与电平用 `Sparkline` 绘制浏览器环形缓冲趋势。
- **姿态**（`attitude`，`motion` 模块）显示最近一次触摸坐标（`input`）、六轴数值（`motion.accel`/`gyro`）、零依赖的 CSS 3D 长方体开发板姿态图（`matrix3d`，四元数 slerp 过渡，SVG 世界轴/板卡轴与 `FRONT` 标注；偏航标成「相对」并提示无磁力计时会漂移，暂不引 three.js），以及横滚/俯仰/相对偏航历史（`TimeSeries`，可暂停、切时间窗、按像素列 min/max 降采样）。`AttitudeScene` 同时用于摘要紧凑态（128px 高）与完整姿态页（`attitude-scene` 默认收缩到 190px，姿态分区内 150px），共享 `matrix3d`、四元数 slerp 与 `prefers-reduced-motion` 行为。唯一板卡坐标系：X 沿长边向右（USB 端）、Y 沿短边向下、Z 从正面朝外、原点未定义；旧「USB 在顶部」措辞与实物（长边水平、USB 在右）冲突，模型按实物把 USB 画在右侧面。固件 `roll = atan2(ay, az)`、`pitch = atan2(ax, hypot(ay, az))`、`yaw` 来自陀螺 Z 积分，均为传感器轴；QMI8658A 在 PCB 上相对 datasheet 顶视图逆时针 90°，传感器 `X/Y/Z` 映射为板卡 `−Y/−X/+Z`，共轭后 UI 四元数为 `Rz(−yaw)·Rx(−pitch)·Ry(roll)`，SVG 用 Y 向下的斜投影 `[x−0.62z, y+0.62z]` 统一投影世界轴与板卡轴。`[实测]` S3 已知姿态倾斜采样（每姿态约 2 s，accel 原始计数 / tilt 为十分之一度）：平放 `[24,52,1013]`/`[29,13,133]`；USB 右短边抬起 `[24,-497,827]`/`[-310,14,134]`；左短边抬起 `[2,347,980]`/`[195,1,128]`；远端长边抬起 `[646,-28,788]`/`[-20,393,150]`；近端长边抬起 `[-438,45,891]`/`[29,-262,89]`。roll 符号随 `ay`、pitch 符号随 `ax`，与上述映射及 `attitude.spec.ts` 方向断言一致；yaw 是陀螺 Z 积分，翻动时回漂、静置缓慢漂移。
- **媒体**在卡片内拆成三个分区：`media-playback`（播放与音源，仅按 `BACKED.playback` 门控）把设备喇叭并入音源区头部——音源标题、静音徽标、音量弹层与 `+` 同行，不再有独立喇叭面板或内置提示音条目；`+` 菜单按需添加缺失的文件音源、本机麦克风音源与提示音音源；提示音音源卡本体是一排五个触发按钮（`tap`/`notice`/`warn`/`error`/`rise`），点击发 `{"op":"playback","action":"play","sound":…}`（旧 `next` 动作已删除，`sweep` 不出现，离线或缺少播放能力时禁用，不再有 `+` 子菜单）；文件音源默认显示，添加麦克风音源不请求权限，首次开启送麦才请求浏览器麦克风；音源卡头部统一为拖拽手柄 + 折叠箭头 + 上移/下移按钮 + 移除按钮（麦克风卡还保留高级弹层，无 `⋮` 菜单），顺序按设备存 `localStorage['vanling.media-sources']`，折叠按设备独立存 `localStorage['vanling.media-source-collapsed']` 并在移除音源时清理；移除音源立即停止并释放对应任务（移除文件会清空已选文件），`frameMs`/`liveBitrate` 放在麦克风音源卡，`fileBitrate`/`fileBatch` 留在文件音源卡；`media-mic`（设备麦克风，按音频或录音能力门控）把设备麦克风与设备录音都按文件播放的 `.audio-player` 版式排：主卡 `.audio-player-row` 是麦克风图标块 + 「设备麦克风」标题 + 合并副标题（监听/空闲状态 · 帧长/码率 · `state.level LSB`）+ 行内图标操作（收听/停止切换、开始/停止录音、浏览器音量高级弹层、电平说明问号），不再有独立开关；收听动作经 `media.audio` 联动 `AudioIntent`（显式停止发 `audio:false`），收听时用输出后的 `AnalyserNode` 画 24 段实时频谱，未收听时保留同尺寸 `.audio-player-waveform` 暗色基线（不再用进度条式 `.mic-meter`、旧录音机面板或 190px 时序图），电平说明收进问号图标弹层，点击才显示，旧 `.media-level-row`/`.mic-live-dot` 与常驻说明文本删除；有音频能力时不再显示「设备录音」标题区，录音列表图标放进设备麦克风操作组（主行操作组变窄时按文件播放同款 ResizeObserver 阈值把浏览器音量与电平说明收进「⋯」菜单/子页，保留收听、录音与录音列表主图标）；列表图标点击在卡片下方内联展开保存提示、录音中锁定提示、空状态与播放器行，再次点击收起，收起不中断播放、下载保存逻辑常驻且重开保留高亮，播放中列表图标高亮；打开列表时发送 `recording refresh`，固件重扫录音存储后经 `recordings` 差分回推；分页栏在列表顶部，显示「共 N 条 · 第 X/Y 页」、上一页/下一页按钮（首末页禁用）与每页条数选项（默认 4，可选 8），切页与收起再展开保留当前页、每页条数与播放高亮，删除或刷新导致当前页越界时自动回退；只有录音能力时不显示收听/电平区，在「设备录音」标题行保留录音列表图标与录音按钮，用同一图标切换下方内联列表；每条录音同为播放器行（图标块 + `Recording N` 与时长/大小摘要 + 本机播放（耳机图标）/设备播放（喇叭图标）/下载/删除图标），播放行以 `data-playing=local|device` 高亮，下载进度显示在行下信息行；设备播放只与设备麦克风收听/录音互斥：`setListening(true)` 先停设备录音播放，`startRecording()` 先停设备录音播放但保留收听（收听与录音可并存），录音中设备播放按钮禁用并提示，`playRecording` 在设备播放前先停收听且切换录音时替换当前播放，切换本机播放会停设备播放；本机播放是浏览器侧输出，不触碰设备采集/录音/播放，可与收听、录音并存；首播优先复用下载缓存或拼接中的下载流，按固件帧格式 `[u16 BE len][Opus][4 字节对齐]` 拆包后经 WebCodecs `AudioDecoder` 解码进浏览器 `AudioContext`，结束或停止回调清 `localRecordingPlayback`，录音被删/断线/释放时清缓存与播放；`deviceRecordingPlayback`/`localRecordingPlayback` 纳入 `activeMediaTasks`；旧采集相位开关与旧 `.mic-recorder-panel`/`.mic-recorder-dot` 样式删除；活跃任务投影在收听中隐藏旧的 `recording` 相位，避免重复显示；`media-video`（按摄像头能力门控）把设备摄像头（设备 → 本机）与本机摄像头（本机 → 设备）作为方向区分的统一视频源，去掉独立的「视频源」标题，默认只显示开关行，打开哪一路才挂载并显示画面，全部关闭时隐藏帧率选择，共用帧率仍不变，并去掉重复说明文案；旧分区 ID（`media-prompt`/`media-capture`/`media-recordings`/`media-device-camera`/`media-browser-camera`）经 `SECTION_ALIASES` 迁移到新 ID；显示分区只调背光，不再重复显示当前页面。媒体任务由设备级常驻控制器持有，活跃任务由卡片、概览与矩阵详情共用的紧凑任务列表列出并可就地停止；离开页面只解绑 canvas/preview，不释放任务。姿态分区默认只显示 3D 板卡与横滚/俯仰/相对偏航，高级数据（加速度、陀螺仪、倾角、触摸点）与姿态历史折叠；历史一次只画一个指标（横滚/俯仰/相对偏航分段切换），只有相对偏航显示漂移说明。
- **网络连接**（`system-network`，按 `network` 视图门控）列链路卡片（SSID、地址、MAC、是否已保存）、`forget` 与 `leave`；`leave` 在 `connected` 与 `connecting` 都能点，与面板 `is_leavable()` 一致。标题行不画最近一次 HTTP 结果，也不列「配网宿主」行：前者只属于 HTTP 测试页，后者是面板的诊断信息，不是链路事实；扫描/配网说明 Alert 已删除。
- **系统**（`system`）按顺序显示设备参数、设备密钥、设备证书三张卡，摘要列堆的空闲/最低/总量、HTTP 请求、动作计数、丢弃意图、密钥状态、证书与 API 列表；**接口**（`system-api`）单独显示 API 端点与设备/地址/页面标签，两者按 `system` 视图门控。卡片分区栏按 网络连接 → 系统 → 接口 排列；旧 `system-device`/`system-cert` 经 `SECTION_ALIASES` 迁移并去重到 `system`；语言开关只在顶栏设置弹窗与密钥页/配网页出现（侧栏底部与 System 页不再重复），配色与明暗也在顶栏设置弹窗切换。
- **基本信息**（`basic-info`）在卡片内默认固定：顶部 “Now” 行依次显示当前页面、运行时间（仅时长）与来自 `snapshot.updatedAt` 的相对更新时间（共享 5s 时钟，不按卡片建定时器），整行 `flex-wrap` 并在宽度不足时换行、页面名省略；网络独立一行（无 `BACKED.network` 时整行隐藏）显示 SSID、链路阶段徽标、dBm、良好/一般/较弱文字与 5 格信号质量条（`rssi=null` 时显示 `—` 且全空）；健康指标格依次为应用堆（已用/总量、占用条 `role="progressbar"`、最低空闲注记与迷你柱状趋势，≥85%/≥95% 显示偏高/紧张文字与告警色）、HTTP 请求（`health.served`，只统计 HTTP 请求与 `/ws` 握手）、动作计数（`health.actions`，由固件在 `apply_business` 累计用户/页面/Web 动作）、丢弃意图（`state.dropped`，独立计数格，>0 标警示），音频电平仅在音频活动（收听/录音/`state.audio=1`）时出现并以 10 段 VU 分段柱按历史峰值归一化显示；指标网格 `repeat(auto-fit, minmax(96px, 1fr))` 按卡片宽度塌陷；能力徽标（紧凑、弱化样式）回到卡片左下角，排在指标格之后并左对齐；芯片/固件只在卡片头部显示，MAC/CPU/信道等留在 `system` 分区与 `DeviceFacts`；新地址默认 `pinned: ['basic-info']`，已显式保存为空列表的偏好保持不变。
- `[实测，2026-12-20 基本信息优化]` `moon run iot-ui:typecheck` 通过；`moon run iot-ui:test`（23 文件 166 用例，含新增 `basicInfo.spec.tsx` 16 例、`layout.spec.ts` 默认固定/显式空/损坏回退，以及旧固件缺少 `health.actions` 时按 `0` 解析的连接兼容用例）通过；`moon run iot-ui:build`（19 个 gzip 文件 299,862 B，预算 327,680 B；首屏 80,812 B，预算 184,320 B）通过；固件动作计数与 `ws.rs` 清理边界由 `cargo test -p iot-app --lib --no-default-features --features host,localpage`（1072 项全通过）、`moon run iot:check-host`/`check-s3`/`check-c6` 与 `cargo fmt --check` 验证。
- `[实测，2026-12-20 系统分区拆分]` `moon run iot-ui:typecheck` 通过；`moon run iot-ui:test`（24 文件 175 用例，含 `sections.spec.ts` 网络/接口独立与 `network`/`system` 视图门控、旧 `system-device`/`system-cert` 迁移，`layout.spec.ts` 旧 ID 去重，以及新增 `systemPanel.spec.tsx` 五卡顺序、分区独立渲染与无扫描说明）通过；`moon run iot-ui:build`（18 个 gzip 文件 299,339 B，预算 327,680 B；setup entry 5,000 B gzip，预算 8,192 B；首屏 82,766 B gzip，预算 184,320 B）通过；真机浏览器未复测。
- `[测试]` `iot-ui:typecheck` 覆盖新契约与新页面；`iot-ui:test` 覆盖 endpoint/devices/ring/attitude/manifest/connection/session 等单测与两条入口启动，新增 sections/layout/mediaPanel/mediaController/attitudePanel/addDeviceModal/deviceControls 用例覆盖分区合并、旧 ID 迁移、音源增删与折叠持久化、头部箭头排序、待启动取消、提示音卡五个触发按钮、频谱接口空态、录音图标按钮、视频按需挂载与帧率显隐、姿态折叠与单指标历史、显示分区去掉当前页面、空标签清除与密钥 `PasswordInput` 默认隐藏、卡片无快捷控制且保留紧凑活跃任务、顶栏搜索/状态/设置与设备页精简页头；`web-sim` 上 `lamp`/`glow`/越界 `400` 与 `state` 回读逐条跑过。`[实测]` 2026-12-20 精简版：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（20 文件 118 用例）与 `moon run iot-ui:build`（18 个 gzip 文件 291,312 B，预算 327,680 B）通过；`[实测]` 2026-12-20 录音列表刷新与顶部分页：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（20 文件 128 用例，含打开列表触发 `recording refresh`、顶部工具栏、每页 4/8 切换、收起重开保留页与每页条数）与 `moon run iot-ui:build`（18 个 gzip 文件 293,980 B，预算 327,680 B）通过；`cargo test -p iot-app --lib --no-default-features --features host,localpage recording`（24 项，含 refresh 意图、路由映射与重扫回写）通过。`[实测]` 2026-12-20 录音列表分页：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（20 文件 126 用例，含每页 4 条、页码统计、边界禁用、收起重开保页与播放高亮）与 `moon run iot-ui:build`（18 个 gzip 文件 293,805 B，预算 327,680 B）通过。`[实测]` 2026-12-20 本机播放与互斥规则：`moon run iot-ui:typecheck` 通过，`moon run iot-ui:test`（20 文件 125 用例，含录音播放互斥/本机播放缓存与解码/录音列表内联展开收起与收起后播放保持/窄屏音量与电平说明收进更多菜单/电平并入副标题与问号说明/行内双目标高亮与录音中禁用）通过，`moon run iot-ui:build`（18 个 gzip 文件 293,427 B，预算 327,680 B）通过，`IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3` 重编并烧录 S3（应用区 4,782,672/6,291,456 B，76.02%），串口启动到 `running at 240 MHz` 与 `Connected`、无 panic，真机浏览器内的本机播放/互斥交互未逐项复测；`moon run iot:test`、`moon run iot:test-nopage`（265 项）、`moon run iot:smoke-host`、`moon run iot:check-host`、`moon run iot:check-s3`、`moon run iot:check-c6`、`moon run iot:lint-host`、`moon run iot:lint-smoke`、`moon run iot:lint`、`cargo fmt --check` 与 `moon run docs:check-translation` 通过；`IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3` 重编 S3 产品镜像并烧录成功（应用区 4,780,560/6,291,456 B，75.98%），watchdog 复位后串口启动到 `running at 240 MHz` 与 `Connected`、无 panic；真机经局域网 `POST /api/v1/action` 切到 `speaker` 页并回读 `page.code=4`，`playback play notice` 与静音开/关均 200，串口依次打印 `[PLAY] Notice`、`[PLAY] mute 1`、`[PLAY] mute 0`；缺 `sound`、`sweep` 与旧 `next` 均 400。频谱 AnalyserNode、拖拽排序、折叠交互与物理触摸按压未在真机浏览器/面板逐项复测。`[实测]` 2026-12-20 Web 配置、直连与 LNA：`cargo test -p iot-core`（661 通过）与 `cargo test -p iot-app --lib --no-default-features --features host,localpage`、`moon run iot:check-s3`/`check-c6`/`check-host`/`lint`/`lint-host`/`lint-smoke` 通过；`moon run iot-ui:typecheck`、`npx vitest run`（21 文件 138 用例）与 `moon run iot-ui:build`（18 gzip 文件 297,720 B，预算 327,680 B；setup entry 5,000 B gzip，预算 8,192 B；first screen 82,003 B gzip，预算 184,320 B）通过。`moon run iot:image` 生成双板 `vanling-iot-*-0.1.0-dev.0.20261220.3f15abf` 镜像（S3 应用区 4,801,424/6,291,456 B，76.32%；C6 3,176,592/6,291,456 B，50.49%），C6 与 S3 烧录均成功：C6 串口启动到 `Headless`/`waiting offline`、`running at 160 MHz`，无 panic；S3 人工写入承载一个台架网络的单版本 1 记录后串口启动到 `[CREDS] 1 saved network`、`running at 240 MHz`、`Connected`，无 panic，HTTPS `GET /api/v1/hello` 与带 key 的 `/api/v1/cert` 均 200。再在板上分别以 `web` 位默认（三开）、HTTP-only、HTTPS-only、HTTP+HTTPS 不跳转重启验证：默认 80 的 `/` 与 `/api/v1/state` 均 301 到 `https://…`、80 的 `GET /ca.der` 明文 340 B 且 200、443 的 `/api/v1/hello` 与带 key 的 `/api/v1/state` 200；HTTP-only 在 80 上 `/`（517 B gzip）、`/api/v1/hello`、带 key 的 `/api/v1/state` 与 340 B `/ca.der` 均 200 且 443 拒连；HTTPS-only 在 443 上 `/`、`/api/v1/hello` 与 340 B `/ca.der` 均 200 且 80 拒连；HTTP+HTTPS 不跳转时 80/443 的完整 `/` 与 `/hello` 均 200；LAN（STA）上带 key 的 `GET/POST /api/v1/web` 均 403（无 key 401）。Setup AP 的 `/api/v1/web` GET/POST 仍由宿主路由测试覆盖；真机 Setup 浏览器交互、LNA 权限弹窗与 `VITE_DEVICE_ADDRESS` 直连页面交互未在真机浏览器复测。`[实测]` 2026-12-20 dev 同源探测开关：dev 下默认跳过启动 `fetchHello()` 与本地 Setup/KeyGate 探测，仅 `VITE_WEB_SIM=1` 时探测，成品构建保持探测；`moon run iot-ui:typecheck`、`npx vitest run`（21 文件 140 用例，含 `hostProbeEnabled` 与启动跳过/模拟器两条路径）与 `moon run iot-ui:build`（18 gzip 文件 297,738 B，预算 327,680 B；setup entry 5,000 B gzip，预算 8,192 B；first screen 82,025 B gzip，预算 184,320 B）通过。真机浏览器内的默认 dev 页面与多设备手动添加交互未在浏览器复测。`[实测]` 2026-12-20 控制台精简与顶栏重组：`moon run iot-ui:typecheck`、`moon run iot-ui:test`（22 文件 146 用例，含卡片无快捷控制、紧凑任务行无波形/电平曲线、顶栏搜索/状态/设置与设备页精简页头）与 `moon run iot-ui:build`（19 个 gzip 文件 297,829 B，预算 327,680 B；setup entry 5,000 B gzip，预算 8,192 B；首屏 79,334 B gzip，预算 184,320 B）通过。

绝对控制是这一轮新增的：面板与网页的步进动作（`Cycle`/`Step`/`Bright`…）没法承载网页滑块，所以 `LightAction::Configure(LightConfig)` 与 `LightingIntent::Configure(GlowConfig)` 一次写完整组值，避免半套生效。`Solid` 落地为 `LightState::Solid`（色相取满饱和）；`Breath` 保留效果自己的饱和度，由页面给色相、周期与峰值，`Police` 在 `group_len != 2` 时回退到红蓝两组。`[测试]` `an_absolute_setting_lands_on_the_named_mode`、`a_lamp_setting_is_absolute_and_keeps_its_effect`、`a_glow_setting_carries_milliseconds` 与 `out_of_range_lamp_and_glow_values_are_refused` 钉住落地与校验。

## 一个服务器，两种宿主

`runtime/feature/network/web.rs` 的 `serve<const N, const TX>` 同时服务 setup AP 与 STA：

- AP：`PAGE_SOCKETS = 13`（S3；C6 为 3），`setup = true`，纯 HTTP、`HTTP_PORT`（80），可开 session、可读扫描列表。setup 服务在配网页所在的生命周期里。
- STA：`STA_PAGE_SOCKETS = 6`（S3；C6 为 3），`setup = false`，扫描接口答 `503`。服务 future 在 `link::hold` 里随关联存活，用 `Box::pin` 压到堆上；关联结束即 drop，不常驻。端口与是否 TLS 由 `Site::Station(WebConfig)`（`tls::effective_web(watch.web())`，无 TLS 构建强制 `HTTP_ONLY`）决定，最多两个监听：`http && https && !redirect` 时偶索引 443（TLS）、奇索引 80（明文完整页面）；其余情况单类监听，`https` 开则 443（TLS），否则 80（明文）。`web.http && web.https && web.redirect` 时 `tls::station_page` 让 443 的完整页面与 80 的轻量跳转器并行：80 上 `GET /ca.der` 明文返回 CA DER，其余路径答 301 到 `https://<host><path>`（`Host` 头去端口优先，缺省用当前 IPv4 地址）。默认 `WebConfig::DEFAULT` 是三者全开；HTTP 与 HTTPS 不能同时关，`redirect` 只在两者都开时成立（`WebConfig::resolve`）。
- 两个数都按「同时有几条连接要接」定：Chrome 对同一 host 最多开 6 条 HTTP/1.1 连接，手机再加连通性探测与 portal WebView，而 smoltcp 没有 accept backlog——没有 socket 接 SYN 时接口层直接 `rst_reply`。`[实测]` 旧版链路干净时 6 条并发取入口 6/6、8 条 6/8、12 条 5/12（失败均为 `Could not connect`）。2026-12-11 手机连上 AP 后 Chrome 报 `ERR_EMPTY_RESPONSE`：除了把连接寿命缩回旧版量级（见下），AP 档提到 13（esp-idf 的 captive portal 示例同为 13，默认 `httpd` 是 7）；STA 档仍取 6。
- **C6 的堆在片内，S3 的在 PSRAM**：C6 的 `PRODUCT_HEAP_BYTES` 是 128 KiB（`DRAM_HEAP_BYTES` 同值），3 条 STA page socket 连同请求缓冲约 38 KB；S3 的 512 KiB 在 8 MB PSRAM 里，13 条约 125 KB 不占片内（按 4 段实测每条 14 KB 减去 3 段估算，未复测）。C6 的堆与主栈同抢片内 SRAM：主栈因此只有 ~155 KiB，靠 `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = 57,344 B` 的链接期下限兜住。`[实测]` 64 KiB 时 C6 一关联 Wi-Fi 就复位：`Box::pin(web::serve::<3, 4 段>)` 的收发缓冲 21,900 B 加三条连接的请求缓冲，一笔 37,760 B，`memory allocation of 37760 bytes failed`；128 KiB 后同一笔成功——挂载前自报 99,456 B 空闲，挂载后 `/api/v1/hello` 的 `heap` 是 61,840 B，同一块板经 LAN 取 159,658 B 的 `app.js` 用 3.4 s（46.6 KB/s）。
- 加 socket 不修链路：`[实测]` 连续几轮 6 条并发取 160 KB，链路变差时会把设备踢下线（串口 `[WIFI] no address for 3 windows; leaving and associating again`、`left "bench-net": NoAccessPointFound at -128 dBm`，SSID 为合成名），页面侧只剩 `an answer overran` / `an answer stopped … ConnectionReset`；并发大文件先查 `ping` 与 AP，再怀疑上限。
- `[实测]` 2026-12-12 同一镜像两次配网页：好窗口首屏 3,687 B 用 641 ms（≈5.7 KB/s），27 s 内只有 1 条 DHCP；坏窗口 10 s 只走 1,460–2,920 B（≈0.15–0.3 KB/s），手机每 25–40 s 重发 DHCP REQUEST。同一版固件在两个窗口差 20–40 倍，所以页面失败先量吞吐与 DHCP 间隔，不要先改并发数。
- 每个 socket 各有自己的 accept → answer 循环，`join_array` 合在一起：一个在答复时，其余仍在 listen。一个连接最多答 `KEEP_ALIVE_REQUESTS = 8` 条请求（`Request::keep_alive`），回收靠读超时而不是 cap；客户端要求 `close`、扫描流与提交页只答一条。`embassy-net` 的 `read`/`write` 自身没有超时，所以读用 `embassy_time::with_timeout` 包住：AP 档首请求 10 s，STA 档 3 s（`[实测]` 1 s 会在并发突发时把已经连上的请求关掉，`curl` 报 `Empty reply from server`），后续空闲 2 s（长于 SPA 的 1.2 s `/state` 轮询，轮询复用自己的 socket）；到期走 `close::settle` 的 FIN，不发 RST。AP 档放宽是因为 Chrome 在地址栏打字时就预连接、导航时才复用那条 socket：`[实测]` 请求在 accept 后 2.9 s 才到，3 s 到期关掉的正是它，手机随后报 `ERR_EMPTY_RESPONSE`。**socket 不设 `smoltcp::set_timeout`**：它按「收到任何报文」的 `remote_last_ts` 计时，空闲连接同样到期 abort 并发 RST；`[实测]` 预连接在 accept 后 9,997 ms 被自己置 `Closed`，慢窗口里 3,687 B 的答复走不完 10 s 就变成 `ERR_CONNECTION_RESET`。对端停 ACK 由整段答复外的 `ANSWER_BUDGET` 兜住。发送缓冲按宿主给：AP `PAGE_TX_BYTES = 1 × 1,460`（配网页单文档约 5,000 B），STA `STA_TX_BYTES = 4 × 1,460`（160 KB bundle）；接收 `PAGE_RX_BYTES = 1,460`。扫描仍是流式写出（`PIECE_BYTES` 行缓冲），每个 HTTP 请求的 JSON 序列化用 `SCRATCH_BYTES = 1_024`（`/ws` 控制 lane 另有自己的暂存，见下）。`[实测]` 页面开着时 `/state` 轮询 1.2 s 一次；旧实现每答一条就关，一分钟约 50 次握手，现在同一条连接用到空闲超时或 8 条上限。
- `[实测]` 串行服务配 keep-alive 会把后面的连接卡死：答复后等 2 s 的循环里没有 socket 在 listen，新 SYN 被丢掉，`curl` 报 `Could not connect`，等监听恢复时客户端已放弃，设备再读到 `ConnectionReset`。8 次连续请求里 5 次失败。这条只否定「单循环 + keep-alive」；每个 socket 各有一条循环后，keep-alive 只占住自己那条连接，不再挡别人。
- `[实测]` 丢过 SYN-ACK 的握手会把 socket 留在 smoltcp 的 `SynReceived`：重传的 SYN 被忽略，`listen` 只对 `Closed`/`TimeWait` 生效，于是 `listen` 返回 `InvalidState`。循环现在把不在 `Listen|Closed|TimeWait` 的 socket 先 `abort` 再重新 `listen`；`ARM_WINDOW = 4 s` 兜住一直不完成的握手。
- 答复写完用 `close::settle` 收尾：已在 `Listen|Closed|TimeWait` 的 socket 直接返回——被 `ANSWER_BUDGET` abort 过的连接已经是 `Closed`，再 `flush` 会白等到预算耗尽。正常连接 `close()` + `flush()` 之后等对端 FIN：`flush` 的预算 `DRAIN_BUDGET = 1 s`（smoltcp 里还有没被 ACK 的字节时 abort 就是截断答复；旧值 10 s 让一条完不成的连接占住槽位太久）；FIN 再等 `FIN_BUDGET = 500 ms`，仍停在没走完 FIN 交换的状态才 `abort`，并留一条 `no FIN from the peer` 的 debug 日志。`[实测]` 旧实现 100 ms 后无条件 `abort()`，链路慢时最后几段还没被 ACK 就发 RST，答复表现为被截断。
- `[实测]` 3 s 的读超时留在整段答复上同样会截断大文件：smoltcp 的 `set_timeout` 只要对端 3 s 内没有任何报文就把连接置 `Closed`（发送缓冲是否还有数据无关），下一次 `write` 报 `ConnectionReset`。串口抓到 `[WEB] an answer stopped 37499 B short: ConnectionReset`，`app-*.js` 停在 37–85 KB。放到 10 s 后同一文件连续 5 次都完整（160 KB，0.48–0.63 s，250–330 KB/s），10 s 也覆盖休眠手机 5 s 以上的段间等待；但同一个 10 s 会把空闲到期的预连接判死，所以最终只在整段答复外套 `ANSWER_BUDGET = 30 s`，socket 本身不设超时（见上）。
- `[实测]` 还有一类卡死读超时看不见：对端把窗口压到 0 后继续回 ACK，`flush`/`write` 永远等窗口更新。同轮 6 并发取 bundle 时有 3 条停在 21–118 KB 直到 60 s 客户端超时，串口没有任何告警。现在每条请求包在 `ANSWER_BUDGET = 30 s` 里，到期 `abort` 并放弃这条连接；之后 6 并发 bundle 两轮 12/12 完整。
- `SOCKETS = 2 + HTTP_LANES + STA_PAGE_SOCKETS`（S3 12，C6 9），`SETUP_SOCKETS = 3 + PAGE_SOCKETS`（S3 16，C6 6）；socket 缓冲在 `Box::pin` 的 future 里（堆），setup 与 STA 两档不会同时驻留。`[实测]` S3 6 条（发送 4 段）时空闲堆 359,716 B，8 条时 331,740 B，即每条 page socket（含请求缓冲）约 14 KB；AP 档 13 条、发送 1 段约 125 KB。`[测试]` `check-s3` / `check-c6` 覆盖两种芯片的编译与 socket 常量。
- 每条请求留一条 debug 日志：方法、路径、状态、实际写出字节（头 + 体）、总耗时、`request in N ms`（请求读到的时刻）、keep/close 与对端地址；连接侧另有 `accepted from <ip:port>`、`no request within … on the connection from …`、`the peer closed before sending a request`、`the connection settled` 与 `settle` 的 abort。`[实测]` 默认 `IOT_LOG_LEVEL=INFO` 的镜像上看不到这些行（串口只有 `[WEB] device key`），排查连接问题要按 `IOT_LOG_LEVEL=debug` 构建；warn 级的 `an answer overran` / `an answer stopped N B short` 仍默认可见。`[实测]` 2026-12-11 首次配网页失败的时间线：`accepted` → 3 s 无请求 → FIN/reset，同时另一条连接 `Get /` 在 5.4 s 的段间停顿后被手机 RST，重连后 863 ms 完整。
- **AP 档只能在面板上验**：setup 热点由面板进入配网页时打开，没有从 LAN 侧切过去的路由；`curl`/手机要打 AP 档必须先在设备上点一下。本轮并发实测都在 STA 档完成，AP 档只随配网流程走过路由与鉴权测试（`web-sim` + `app::web`），没有重复并发压测。

## 路由与授权

| 路径 | 方法 | 授权 | 说明 |
| --- | --- | --- | --- |
| `/`（含 `/index.html`） | GET | 无 | LAN：控制台 SPA 入口；setup：`setup.html`（脚本内联单文档，当前 5,000 B gzip，预算 8,192 B，一个请求） |
| 未知的非 `/assets/*` GET | GET | 无 | setup：`302` 到 `BASE_URL`；LAN：回落到 SPA 入口（hash 路由在浏览器里换页） |
| `/assets/*` | GET | 无 | 资源表查找；按 `Accept-Encoding` 选 gzip 或原始副本 |
| `/api/v1/hello` | GET | 无 | 名字、MAC、`setup`、`key`、`fw`、`chip`、`heap`（当前空闲）、`heapTotal`（本镜像堆总量）；页面据此决定进配网还是控制台 |
| `/api/v1/session` | POST | 无（仅 setup） | 返回当前 key；LAN 上 `403` |
| `/api/v1/key` | POST | key（仅 setup） | `{"key":"ABCD2345"}`，8 位 A–Z/2–7；内存立即生效、`creds` 随后写 |
| `/api/v1/web` | GET/POST | key（仅 setup） | GET：`{"http","https","redirect","tls"}`（`tls` 是构建能力，无 TLS 构建回报 `HTTP_ONLY`）；POST：三个布尔 `http`/`https`/`redirect`，经 `WebConfig::resolve` 校验（HTTP 与 HTTPS 至少开一个，`redirect` 需 HTTP 且 HTTPS），无 TLS 构建只接受 `HTTP_ONLY`。改的是 STA 监听方式并写进 `creds` |
| `/api/v1/state` | GET | key | `WebState` 文档；快照未发布时 `503` |
| `/api/v1/scan` | GET | key（仅 setup） | 扫描列表 + `X-Scan-Generation` |
| `/api/v1/cert` | GET | key | 证书信息 JSON（指纹、有效期与自定义域名）；无 TLS 构建答 `503` |
| `/api/v1/action` | POST | key | JSON 对象，`op` 为 `light`/`lamp`/`lighting`/`glow`/`page`/`audio`/`playback`/`recording`/`settings`/`network` |
| `/ca.der` | GET | 无 | 直接返回当前 CA 的 DER（`application/x-x509-ca-cert`，不经 `route`）；STA 80 端口跳转器同样放行 `GET /ca.der` 明文返回 |
| `/ws`、`/ws/video` | GET（Upgrade） | 连接后 5 s 内首条文本 `hello` 校验 key | 控制/音频与视频两条 WebSocket lane，见 HTTPS/WebSocket 记录 |
| `/portal`、`/scan`、`/rescan`、`/submit`、`/done`、`/favicon.svg` | — | — | 旧无 JS 配网页，2026-12-10 删除；这些路径现在落到 SPA 入口（setup 下走 302），配网 join 走 `/api/v1/action` |

配网页的两个入口（`apps/iot-ui/src/setup/main.ts` 原生 DOM 与 `pages/Setup.tsx` React）都在加载后读 `GET /api/v1/web`、用 `POST /api/v1/web` 保存：三个开关分别是 HTTP(80)、HTTPS(443) 与 HTTP→HTTPS 跳转；默认 `WebConfig::DEFAULT` 三者全开，HTTP 与 HTTPS 至少留一个，关闭任一时跳转自动关掉（`updateWeb` 与 `webRedirect` 禁用条件同规则）；无 TLS 构建禁用开关并显示说明，跳转关闭时不显示额外提示。保存成功提示“接入局域网后生效”，保存值随 `creds` 的单版本 1 记录持久化。

配网弹窗按官方 captive portal 示例（`esp-idf/examples/protocols/http_server/captive_portal`）的其余两件：DNS 把任何 A 查询答成 `192.168.4.1`，setup 模式对 bundle 未命中的 GET 一律 `302` 到 `BASE_URL`，且 body 非空——示例注释写明 iOS 只给跳转、不带内容不会弹。**DHCP option 114 不发**：RFC 8908 要求 capport API 是带可信证书的 https，本机给不出；Android 的 `DEFAULT_REQUESTED_PARAMS` 也不请求它，iOS 收到 `http://192.168.4.1/` 只会拿去试一个不存在的接口（`CAPTIVE_API = None`，`[测试]` `the_setup_lease_names_no_captive_api`）。探测的是别人的地址（`/generate_204`、`/hotspot-detect.html`、`/connecttest.txt` …），由这条 catch-all 一并接住，不必逐个枚举。302 落在 `setup.html` 上：那是独立入口，脚本内联在同一个文档里，首屏一个请求（当前 5,000 B gzip，预算 8,192 B）。只有 gzip 副本的构建对不带 `Accept-Encoding` 的探测本会回 `406`，但 302 在编码判定之前，所以弹窗不依赖 gzip。Android 不自动开浏览器，只发「登录到网络」通知；通知由 302/探测页触发，不依赖 option 114（Android 11 起能读 114，但默认不请求）。iOS 由 CNA 打开。`[测试]` `the_setup_host_redirects_a_captive_probe` 钉住状态、`Location` 与 body，`the_setup_host_serves_the_setup_entry` 钉住 setup 的 `/` 就是小页，`the_station_serves_the_spa_for_unknown_paths` 钉住 LAN 侧仍回 SPA。

配网 join 走 `POST /api/v1/action`：`web.rs` 先写完答复并 `close::settle`，再投 `NetworkCommand::Join`，等 2 s 后 park。命令若在答复前投，`select` 立刻解析、AP 栈与页面 future 一起消失，socket 里还没上介质的字节随之丢失，手机只看到半截 200。

未授权的 `/api` 一律 `401`，静态文件从不校验；只有 gzip 副本的构建对不接受 gzip 的客户端答 `406`，不发送不可用的页面。key 是 8 个 base32 字符，比较按字符常量时间。开机先读 `creds` 里配网页存的那把，没有才用 5 字节硬件随机数；两种都打 `[WEB] device key …`。配网页用 `POST /api/v1/key` 换一把（仅 setup 主机、要带当前 key），写盘失败只影响下次开机。`[测试]` `web::key` 与 `web::asset` 各自覆盖编码、比较、gzip 选择与 404/406。

`/api/v1/state` 的契约（网页与固件之间的内部接口，字段改动要两边一起改）：

- `roles`：每个表面槽一位，`0` 未接 / `1` 屏幕 / `2` 灯珠，与 `lights` 同序；`backed`：能力位掩码，motion `1`、audio `2`、playback `4`、camera `8`、network `16`、recording `32`。网页只看这两位决定画什么，不看芯片名。
- `link` 增加 `channel` / `rssi` / `secured`，无 AP 时三者都是 `null`。
- `glow` 从数字变成对象 `{scope, pattern, period, hue, peak}`（scope `0` 关 / `1` 本页 / `2` 所有页；pattern 是效果码）。
- `lights[]` 增加 `effect` 与 `period`（呼吸时有效，其余为 `0`）。
- `health` 是 `{heapFree, heapMin, clock, uptime, served, actions}`：`clock` 来自 Governor 实际落下的 MHz（`ClockSink::mhz`，默认 `0` 表示不会报），`uptime` 秒数不进 `DeviceState`，由协调器每帧用 `now_ms / 1000` 写进发布副本；`heapMin` 是**每次上报取最小**的采样值（`0` 视为未设置），不是分配器水位；`served` 只统计 HTTP 请求与 `/ws` 握手；`actions` 来自 `DeviceState.actions`，在 `DeviceManager::apply_business` 用 `BusinessIntent::is_action` 分类后 `wrapping_add(1)`，计入 `Navigation`（排除 `SplashOver`）、`Network`（排除 `NoCopy`）、`Http`、`Web::SetServing`/`Key`（排除 `Stats`）、`Audio`、`Playback::Play`/`SetMuted`（排除 worker 回报 `Started`/`Finished`/`Ready`/`Refused`）、`Recording`（排除断线清理 `SessionStop`/`SessionStopPlay`）、`Menu`、`Settings`、`Clipboard`、`Lighting` 与 `Light`，不计全部 `Link` 报告；UI 对尚未上报 `actions` 的旧固件把该字段按 `0` 解析，避免整帧状态校验失败而一直停在“连接中”。
- `recordings` 是 `[{id, ms, bytes}]`，默认 `[]`，最多 8 项；订阅字段名 `recordings` 对应 `FIELD_RECORDINGS = 1 << 16`，字段掩码因此全部展宽为 `u32`，全量/差分都按整组输出。
- `STATE_BYTES = 1_536` 是文档缓冲上限；最坏情况（32 字节全引号 SSID、所有数字取最大、两个表面满字段、8 条录音）写出 1,301 B。HTTP 请求的 JSON 暂存取 `SCRATCH_BYTES = STATE_BYTES`（1,536 B），装得下最坏 state 与 hello/session；`/ws` 控制 lane 另用 `FRAME_HEAD + max(STATE_MSG_BYTES, MANIFEST_MSG_BYTES) = 1_604 B` 暂存完整 state/diff/manifest（`STATE_MSG_BYTES = 1_600`，manifest 上限 `1_536`），并静态断言足够放下一帧下载头 + 1,024 B 录音负载。`[测试]` `the_worst_case_state_still_fits_the_buffer` 与 `a_document_that_does_not_fit_is_refused_rather_than_truncated` 钉住上限与拒绝语义。

`lamp` 与 `glow` 是网页滑块的绝对写：`lamp` 一次带 `mode`（`off`/`solid`/`breath`）、`brightness`、`hue`、`period`（500–5000 ms）与 `effect`（效果码 0–11）；`glow` 带 `scope`、`pattern`、`period`、`hue`、`peak`。越界一律 `400`，不做夹取——滑块能发出来的值就是契约。`[测试]` `out_of_range_lamp_and_glow_values_are_refused` 覆盖亮度 256、周期 499/5001、未知模式、效果码 12、scope 3。

## 已保存录音的后端

录音分区：S3 的 `recordings` 分区 2 MB = 8 × 256 KB 槽，C6 为 256 KB = 1 槽（见 `partitions/*.csv`）。每槽起始 4 KB 元数据（`VLR1` v1、槽状态、帧数、时长、字节数、序号），负载从 `PAYLOAD_OFFSET = 4096` 开始；负载是连续帧 `[u16 BE len][4 字节对齐的 Opus 包]`，单包上限 `MAX_FRAME_BYTES = 1_276`，写入按 4 KB 暂存刷盘。`Store` 最新在前列出已完成槽，打开时忽略上次未收尾的 active 槽，录满时环形覆盖最旧的已完成槽；停止时 0 帧的录音丢弃，删除拒绝正在写入的 active 槽。`[测试]` `iot-core` 驱动测试覆盖槽布局、重开持久化、满槽覆盖、零帧丢弃与坏帧。

模型与命令：`DeviceState.recording` 是 `RecordingState {active, playing, items}`，最多 `MAX_RECORDINGS = 8` 条摘要 `{id, ms, bytes}`；`RecordingIntent` 有 `Start`/`Stop`/`Play(id)`/`StopPlay`/`Delete(id)`/`Download(id)` 以及供控制会话退出清理的内部 `SessionStop`/`SessionStopPlay`（复用 `Stop`/`StopPlay` 的状态迁移但不计入动作计数），`RecordingService` 在无录音分区、未激活、未在播放或未知 id 时拒绝动作，只在有效时发 `RecordingCommand`（`Start`/`Stop`/`Play`/`StopPlay`/`Delete`），`Download` 不发命令只返回下载 id。`RecordingSystem` 独占 `Command::Recording`，调用 `RecordingHub` 的 `start/stop/delete/recording(s)` 并把列表变化、开始失败、播放结束回写 `DeviceManager`（`apply_recordings`、`recording_start_failed`、`recording_stopped`、`recording_playback_finished`）；删除正在播放的录音会同时关闭播放通道。

网页契约：`backed` 位 5（`32`）表示板上有可用的录音存储（`Backed.recording`，由运行时是否拿到分区决定）；manifest 仅在该位置位时发出 `{"type":"recording","instance":0,"version":"1.0","fields":["recordings"],"groups":["media"],"actions":["recording"]}`，UI 把它映射到 `audio` 视图并把 `recordings` 纳入音频页字段。state 的 `recordings` 默认 `[]`，每项 `{id,ms,bytes}`，最多 8 项；订阅掩码改为 `u32` 并加入 `recordings`（`FIELD_RECORDINGS = 1 << 16`），全量/差分都按整组输出，尾随槽位清零保证差分稳定。

动作 `op:"recording"`：`start` / `stop` / `refresh` / `stopPlay` 不带 id，`play` / `delete` / `download` 带 `id`（0–255，越界 `400`）。`download` 在 `/ws` 控制 lane 先回普通 ack，再同步流式发送二进制帧：`[0x16, version=1, id u8, total u32 BE, offset u32 BE, payload...]`，每块最多 1,024 B 负载，最后发一帧空负载且 `offset = total`；任一块写入失败即结束连接。UI 忽略长度小于 11 或 lane/version 不符的帧，按 offset 拼接收齐后在结束帧完成下载。控制 lane 断开或会话结束时，固件在退出路径投递内部清理意图 `RecordingIntent::SessionStop` 与 `SessionStopPlay`（无任务时幂等，且不计入动作计数），并关闭该会话的实时/文件语音通道、释放 `WANT_MIC`。UI 的 `deviceRecording` 是本地控制器状态（start/stop 时切换），与由 `op:"audio"` 驱动的 `state.audio === 1` 采集任务分开；`stopAll` 只在本地有录音/播放任务时发 `recording stop` / `stopPlay`，也只释放它自己开过的音频 lane。

采集与并发：媒体驱动新增 `WANT_RECORDING = 8`，与 `WANT_MIC` 独立；BSP 音频输入门在任一需求置位时开启采集。`VoiceSystem::encode` 在实时麦克风或录音激活时每 tick 编码整 20 ms 帧：只有 `WANT_MIC` 置位才推实时出站包，录音激活时每帧追加到 `RecordingHub`（20 ms/帧），因此仅录音不打开实时 lane，实时与录音共用一次编码。追加失败（满/错）立即停止 hub、释放 `WANT_RECORDING`、同步部分录音摘要并清除 `active`。已保存录音的播放走独立混音通道 `playback::open_playback_channel`（`Mixer` 共 8 通道），`RecordingSystem` 在协调器 tick 中从 `RecordingHub` 读帧、用共享的 `voice::Decoder` 解码并预填 4 帧（320 采样）PCM 到该通道，不关闭也不复用实时/文件通道；协调器 `active` 判据包含录音播放，停靠页面下也继续推进。`stopPlay`、删除正在播放的录音、控制 lane 断开与会话结束都会关闭该通道；自然播完或失败关闭通道并回写播放结束。`[测试]` 宿主 fixture 用 0xFF 填充的 RAM 区域构造同一 `Store`，覆盖仅录音不推实时包、实时+录音同编码、满槽失败清理、独立通道播放与断开清理（`recording_only_capture_persists_frames_without_opening_the_live_lane`、`live_and_recording_share_one_encode_and_only_live_sends_packets`、`a_full_store_stops_capture_and_reports_the_partial_recording`、`a_disconnect_stops_capture_and_playback_while_session_channels_stay_open` 等）。

## 开发调试直连与 Local Network Access

- 开发服务器（`moon run iot-ui:dev`）固定 `host: 'localhost'`、端口 4201；`/api` 代理只指向 `web-sim`（`http://127.0.0.1:8099`）。dev 下默认跳过启动时的同源 `fetchHello()` 与本机 Setup/KeyGate 探测，不把 `localhost:4201` 当设备，也不会因 `web-sim` 未启动而请求 `/api/v1/hello` 得到 502；只有显式 `VITE_WEB_SIM=1` 时才探测同源设备/模拟器（配合 `moon run iot:web-sim`）。远程设备不开放通配 CORS，也不靠 Vite proxy 绕 CORS：状态、动作、媒体与 `describe`/`manifest` 全部走 `/ws`（以及 `/ws/video`），同源 REST 只用于设备自带页面与本地 Setup/KeyGate/Scan/Cert。
- 真机直连：dev 下可选设置 `VITE_DEVICE_ADDRESS=<ip 或 host>`（仅 `import.meta.env.DEV` 经 `devDeviceAddress()` 读取并归一化为添加弹窗的默认地址；不限制设备数量，key 仍逐台由 UI 输入，不写进配置或环境变量）。打开 `http://localhost:4201` 后可逐台手动添加多台真机，每台保存自己的地址与 key 并通过 `DeviceSession` 建立独立连接：HTTP 设备用 `ws://<ip>/ws`，HTTPS 设备用 `wss://<ip>/ws`（需先信任设备 CA，可在 80 端口开放 HTTP 或跳转模式下从 `GET /ca.der` 取得）。
- LNA 权限门控（`src/localNetwork.ts` + `src/session.ts`）：按 `public`/`local`/`loopback` 地址空间判定，仅当页面源比目标更公开时要求权限（目标 `local` 用 `local-network`，目标 `loopback` 用 `loopback-network`）。`navigator.permissions.query` 包在 try/catch 里，无 API 或未知权限名回退 `prompt`，并监听 `change`。`prompt` 时禁止页面加载后自动连接，须由用户手势点击“授权并连接”才 `claim()`；`denied` 显示修复指引并随权限变化重试；权限状态进 `SyncSnapshot`，经 `BroadcastChannel` 跨标签页同步，`LocalAccessNotice` 在 `DeviceCard`/`DeviceWorkspace`/`DevicePage`/`AddDeviceModal` 中提示。
- 浏览器 API 边界：WebSocket 没有 `{targetAddressSpace}` 选项（它只用于 `fetch`）；HTTPS 页面加载 `ws://` 的混合内容豁免仅限私网/回环 IP 字面量、`localhost` 与 `.local`，自定义非 `.local` 域名必须 `wss://`。设备端不新增 WS Origin 校验，保留连接后首条 `hello` 校验 key 与 `AUTH_WINDOW` 窗口。
- 远程设备继续以 `describe`/`manifest` 为信息源而不是先取 `hello`（同源 `fetchHello()` 只在成品设备页或 `VITE_WEB_SIM=1` 模拟器模式启动时执行）；远程 `cert`/`scan` 仍降级或后续补 WS。

## 静态资源怎么进固件

`apps/iot-ui/` 是独立 moon 项目（React + Mantine，i18n 内置，hash 路由，双入口）：

- `vite.config.ts` 有两个入口：`index.html`（控制台）与 `setup.html`（配网页，`src/setup/main.ts` 只用原生 DOM，不引 React/Mantine/zod/i18next）。控制台的产物名带内容哈希（`assets/app-<hash>.js`、`assets/app-<hash>.css`），页面组件（`Media`/`State`/`Rgb`/`System` 等）用 React `lazy()` 按需拆成懒加载 chunk，以缩短 S3 上 TLS 慢窗口的首屏；配网页的入口脚本由 `inline-setup` 插件在 `generateBundle` 里写进 `<script type="module">` 并删掉那个 chunk——配网页必须一次到齐，文档到了而脚本丢了就是空白页。两个 HTML 里的 `crossorigin` 都去掉（无 CORS 时浏览器不会带它取同源文件）。`cssCodeSplit` 必须开着，否则配网页会带上控制台的 Mantine CSS；`modulePreload.polyfill = false` 避免多出请求。
- `scripts/gzip-dist.mjs` 只用 `node:zlib` 生成 `.gz`；`scripts/check-dist.mjs` 检查控制台入口引用的条目存在且带哈希、配网页不引任何 `/assets/*`（内联脚本只有一个块且不许有 `import`，否则它会去取一个共享 chunk）、无 sourcemap、配网页整个文档不超过 8 KiB gzip、所有 JS chunk（最多 20 个）都带哈希且有 `.gz`、gzip 总量不超过 `IOT_WEB_BUDGET`（默认 320 KiB），并核对控制台首屏（`index.html` + 入口引用的 CSS 与 entry JS）不超过 `IOT_WEB_FIRST_BUDGET`（默认 180 KiB），以及 `src/mantine.css` 覆盖 `src/` 里每个 `@mantine/core` 组件——按组件引样式时漏一个不会报错，只会少画。旧的「控制台只能有一个 JS chunk」约束已放宽为入口 + 懒加载 chunk 图检查。**首屏口径评估（2026-12-18 v2）**：`check-dist` 只计 `index.html` + CSS + entry JS（当前 162,861 B gzip）；`index.html` 另有 7 个 `modulepreload` 共享 chunk（`defineProperty` 38,863、`CloseButton` 23,512、`Modal` 7,506、`InputBase` 3,696、`Stack` 2,353、`AttitudeScene` 1,733、`rolldown-runtime` 368，共 78,031 B），浏览器首屏实际请求 240,892 B，超过 184,320 B 预算 56,572 B。差额来自入口静态依赖的 React/Mantine/校验基线，本轮保留现有门禁口径并把差额记入本节，不把共享 chunk 当作懒加载；后续需拆入口静态依赖（如懒加载 Drawer/Modal/Tooltip 与页面）后再把 `modulepreload` 纳入首屏门禁。
- `schemas.ts` 用 `zod/mini`（`z.extend`、`z._default`、`z.optional`、`z.int().check(z.gte(0))`）代替完整 `zod`，把 schema 校验压进独立共享 chunk（入口与懒加载页共用时被 `modulepreload`）；不引任何图表库（`Sparkline`/`TimeSeries` 为轻量自绘 SVG/Canvas），姿态图用 CSS `matrix3d` 与手写四元数。
- `src/mantine.css` 只 `@import` 在用的组件（`@mantine/core/styles.css` 会把全部组件打进来）。依赖要先于被依赖者（`UnstyledButton` 在 `Button` 前、`Input` 在 `PasswordInput` 前）；`TextInput` 自身没有样式文件，样式全在 `Input`。色相条用 `HueSlider`，样式在 `ColorPicker.css`（没有独立的 `ColorSlider.css`）——漏引时只剩一根没有彩虹的滑轨，`check-dist` 的组件扫描会把它点出来。
- 语言开关由 `components/LanguageSwitch.tsx` 提供，密钥页、配网页与顶栏设置弹窗共用同一组件（侧栏底部与 System 页不再重复）；选中项写 `localStorage['vanling.lang']`，首次访问按 `navigator.language` 决定，所以不必先输 key 才能换语言。它只改浏览器页面，不改设备面板语言（面板语言走 `settings` intent）。
- `build.rs` 扫 `dist/` 生成 `OUT_DIR/web_assets.rs`，`include_bytes!` 进固件；`IOT_WEB_ENCODING=gzip`（默认）只收 `.gz`，`both` 同时收原始与 gzip，`none` 只收原始。没有 `dist/` 时 `WEB = None`，页面路径答 `503`；产品构建设 `IOT_WEB_REQUIRED=1`，缺 `dist/` 直接编译失败。
- `IOT_WEB_ENCODING` 已加入 `scripts/iot-xtensa.sh` 的 `FORWARDED_ENV`，否则 Docker 构建会静默退回默认值。
- `[实测]` Docker 只挂载 `apps/iot`，`dist/` 不在其中。`scripts/iot-xtensa.sh` 因此另把 `apps/iot-ui/dist` 挂到 `/iot-ui/dist`；漏掉这条时 `build.rs` 找不到产物、`WEB = None`，镜像会**静默退回旧 `/portal`**（本轮已踩一次）；2026-12-10 起产品构建设 `IOT_WEB_REQUIRED=1`，同样的漏挂会让构建直接失败。`strings <elf> | grep /assets/app-` 是确认 SPA 真在镜像里的办法。

`[实测]` `moon run iot-ui:build`（2026-12-12，五个标签、辉光/灯珠分页后）：

```text
dist/index.html              414 B -> gzip   274 B
dist/setup.html            9,609 B -> gzip 4,026 B
dist/assets/app-<hash>.css 131,624 B -> gzip 16,020 B
dist/assets/app-<hash>.js  544,814 B -> gzip 162,441 B
4 gzip files, 182,761 B (budget 245,760 B)
iot-ui: setup entry 4,026 B gzip (budget 8,192 B)
```

配网页从「index + CSS + 160 KB JS」变成「4,026 B 一个文档」，是 182,761 B 的 1/45；2 KB/s 的首屏从 90 s 降到 2 s，16 dBm 下 0.2 s。控制台那份是 178,735 B，只在 LAN 上取。全量 `@mantine/core/styles.css` 那一版是 `363,448 B -> gzip 40,023 B`、合计 `200,226 B`；按组件引后首屏少 24,626 B（gzip）。也就是 SPA 在 flash 里约 177 KiB；未压缩副本约 679 KB，所以默认不双份存放。

`[实测]` 2026-12-12 两条入口都有启动测试：`moon run iot-ui:test`（vitest + jsdom，3 个文件 7 个用例）覆盖控制台入口登录门与五个标签、配网页入口的扫描列表，以及 `api` 的 401/503/`X-Device-Key`/畸形响应；`moon run iot-ui-e2e:e2e` 在 `vite preview` 上用 Chromium 跑同两条入口，2/2 通过且 `pageerror` 为空。`iot-ui:test` 随 `moon ci` 的 affected 任务执行；只改 `apps/iot-ui/**` 的合入也会命中 `iot-dev-release.yml` 的 filter 并发布 dev 固件。

`[实测]` 2026-12-18 控制中心 v2 收口后 `moon run iot-ui:build`（21 个 gzip 文件，预算 327,680 B）：

```text
dist/index.html                 1,198 B -> gzip     572 B
dist/setup.html                 9,609 B -> gzip   4,026 B
dist/assets/app-*.css         225,649 B -> gzip  27,782 B
dist/assets/app-*.js          452,797 B -> gzip 134,507 B
dist/assets/defineProperty-*.js 122,531 B -> gzip  38,863 B   （modulepreload 共享）
dist/assets/CloseButton-*.js   69,515 B -> gzip  23,512 B   （modulepreload 共享）
dist/assets/Modal-*.js         21,321 B -> gzip   7,506 B   （modulepreload 共享）
dist/assets/InputBase-*.js     11,966 B -> gzip   3,696 B   （modulepreload 共享）
dist/assets/Stack-*.js          6,917 B -> gzip   2,353 B   （modulepreload 共享）
dist/assets/AttitudeScene-*.js  4,175 B -> gzip   1,733 B   （modulepreload 共享）
dist/assets/Media-*.js         36,049 B -> gzip  10,812 B   （懒加载）
dist/assets/DeviceMatrix-*.js  28,759 B -> gzip   8,745 B   （懒加载）
dist/assets/DeviceWorkspace-*.js 23,793 B -> gzip 6,584 B   （懒加载）
dist/assets/DeviceFacts-*.js    6,067 B -> gzip   2,060 B   （懒加载）
dist/assets/TimeSeries/State/System/CommandPalette/InlineInput/Anchor/rolldown-runtime 等其余 chunk
21 gzip files, 279,526 B (budget 327,680 B)
iot-ui: first screen 162,861 B gzip (budget 184,320 B；含 modulepreload 为 240,892 B)
iot-ui: setup entry 4,026 B gzip (budget 8,192 B)
```

总量余量 48,154 B，首屏口径余量 21,459 B（含 `modulepreload` 的初始请求超出 56,572 B，见上节首屏口径评估）；新增 UI 代码或依赖前先看这两档预算。配网页仍是 4,026 B 单文档。`[实测]` 同轮 `moon run iot-ui:test`：15 个文件 103 个用例通过（含主题 token/对比度/去装饰、CSS 弹窗宽度覆盖 Mantine flex 模态尺寸、跨标签字段并集与 `BroadcastChannel` 隔离、媒体控制器生命周期、PCM 包络、卡片摘要/任务进度与六轴/设备信息、摘要快捷栏能力门控与动作/滑块/任务停止反馈、离线媒体入口、工作台五标签与旧 selection 映射、通用模块堆叠、矩阵搜索筛选排序/详情快捷控制/批量互动/工作台返回保留状态）；`moon run iot-ui-e2e:e2e` 2/2 通过。v2 重构同时修了三处根因：`DeviceSession` 初始 owner 占位改为空数组并记录首次显式订阅，避免别处挂载矩阵或摘要前收到多余的 `sub fields:""`；`DeviceWorkspace.fieldsForTab('overview')` 固定返回 `KNOWN_FIELDS`，保证独立概览与展开概览字段完整；`DeviceWorkspace` 在大弹窗/卡片里改为懒加载且 `Sense` 保持 `lazy`/`Suspense`，控制台总 JS chunk 留在 20 个上限内。

`[实测，2026-12-18 修复轮]` 重构后先修两个实机缺陷：`MediaController` 构造器漏注册 `session.onBinary`/`onVideoBinary`，`/ws` 与 `/ws/video` 的二进制帧到不了 `MediaSession`（设备摄像头/音频无效），现注册并转交、dispose 退订，`[测试]` `routes both socket lanes into the session decoder until dispose` 钉住两条回调与退订，`moon run iot-ui:test` 14 文件 88 用例、`typecheck` 与 `iot-ui-e2e:e2e` 2/2 通过；S3 烧录后 Playwright 打开 Camera 页，设备摄像头画布 `320×240`、合法像素 `68,799/76,800` 且 1.2 s 前后亮度总和变化（持续新帧），随后浏览器摄像头只推设备流 `13.54 s / 13` 帧、预览 `320×240 readyState=4`，期间独立 Node HTTPS 探针每 500 ms 取 `/api/v1/state` 得 30/30 个 200（中位 310 ms、最大 1,915 ms；探针全程 62 次里 6 次超时都在页面打开/首屏握手阶段，未落在仅浏览器上行窗口），两路同开后关闭并重开设备摄像头 1.2 s 内仍收到新帧，无 `pageerror`/`console.error`、串口无 panic；缺陷 2 的固件根因与修复见 `camera.md`。

`[实测，2026-12-18]` S3 真机浏览器验收（旧一轮）：五套配色与明暗切换/刷新保持、`index.html` 预置、侧栏分组与 manifest 视图顺序、概览只读（0 个动作控件）与一行网络摘要、媒体三子页保持挂载/离页释放、姿态板卡 `120×72×14` 与 `matrix3d`/世界轴/板卡轴、无 `backdrop-filter`/渐变/单层阴影、`prefers-reduced-motion` 均经 Playwright 断言。C6 同镜像的 `index.html` + CSS + 入口 + 5 个引用 chunk（共 8 个请求，单连接串行）响应逐字节与 `dist` 的 gzip 与解压内容一致且无 panic；但**浏览器首屏未完成**：两条并行 TLS 请求 `/` 即触发 `memory allocation of 1216 bytes failed` 并复位（Playwright 首屏同样在握手阶段 `memory allocation of 8448 bytes failed`）。该限制来自 C6 的 184 KiB 堆与每连接 TLS 缓冲，C6 本轮真机结论止于烧录、单连接资源与 `/ws` 探针，不写成浏览器通过。

`[实测，2026-12-18 控制中心轮]` 烧录本轮镜像后，S3 经局域网在 Playwright（1440×950、中文）验收：副标题为「控制中心」，设备页无 `.view-title` 与顶部说明，已有设备时右下角出现 `.device-add-fab`，卡片摘要态无 `.device-card-remove`；点主区域展开后 `data-expanded=true` 且 `grid-column: 1/-1`，面板显示静音/亮灯/关灯、屏幕背光与设备信息，关灯后 `/api/v1/state` 的 `glow.scope` 变为 `0`，再亮灯恢复并产生新的 scope 值；菜单项为编辑/前移/后移/移除设备；矩阵表格显示设备行与操作结果列，未勾选时批量按钮禁用、勾选后启用、清除选择回到 0；悬浮按钮打开添加弹窗，收起后展开面板消失，全程无 `pageerror`/`console.error`。C6 本轮烧录后串口启动到 `Connected` 无 panic，单连接顺序取 `/`、CSS、入口与 7 个 `modulepreload` 共享 chunk 共 10 个响应均与 `dist` 的 gzip 解压内容逐字节一致，裸 TLS `/ws` 探针得到 `101 Switching Protocols` 与 `ready`；C6 浏览器首屏本轮未验，仍受 184 KiB 堆与每连接 TLS 缓冲限制。

`[实测，2026-12-18 控制中心 v2 首版]`（8 标签布局随后被下条五标签收口取代，矩阵与初始摘要结论仍有效） 重建镜像并重新识别端口后双板烧录：S3（`IOT_PORT=… moon run iot:flash-s3`）应用区 `4,739,760/6,291,456 B`（75.34%），C6（`moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv --port …`）`3,120,704/6,291,456 B`（49.60%）；串口启动分别打印 `running at 240 MHz` / `running at 160 MHz` 并到达 `Connected`，无 panic。S3 经局域网在 Playwright（1440×950、英文、忽略自签证书）验收：摘要态显示 Telemetry、Active tasks、Six axes、Audio level 与在线状态；点卡片展开后标签为 Overview/Display/Lighting/Audio/Camera/Attitude/Network/System，切换 Display 不改变 hash；「放大工作台」为 `1280×855` 弹窗且保留当前标签，关闭后标签仍为 Display、hash 不变；概览快捷控制关灯/亮灯使 `/api/v1/state` 的 `glow.scope` 从 `1 -> 0 -> 2`，收起卡片回到摘要；设备矩阵为 `1382×874` 弹窗，表头含 DEVICE/STATUS/NETWORK/RESOURCES/TASK PROGRESS/SIX AXES/RESULT/QUICK ACTIONS，勾选后批量关灯/亮灯同样使 scope `2 -> 0 -> 2` 并得到行内 `SENT` 与 `Action summary SENT × 1`；搜索无结果时隐藏行勾选被裁剪且旧反馈清除，恢复搜索后应用状态/能力筛选与排序，详情栏显示快捷控制、六轴、设备信息（含 `Identity`/`Runtime`）及快捷操作，在弹窗内打开工作台后返回仍保留搜索词、状态筛选、能力筛选与行勾选；运行时样式审计无 `backdrop-filter`/gradient/animation，全程无 `pageerror`/`console.error`。C6 本轮结论止于烧录与串口启动无 panic，浏览器首屏未验（仍受 184 KiB 堆与每连接 TLS 缓冲限制）。

`[实测，2026-12-18 控制中心 v2 收口]` 仅重建并烧录 S3 当前镜像（应用区 `4,740,832/6,291,456 B`，75.35%；串口启动到 `Connected`，无 panic），C6 未重烧，其结论仍为上一版烧录与串口启动。S3 经局域网以 Playwright（1280×900、英文，另切 900 与 390 宽验证）验收：摘要遥测在 1280/900/390 三个宽度下 4 个指标块与遥测/下方双栏/快捷栏三段互不重叠、无指标子项越界；紧凑 3D 板卡高 128 px 且 `.attitude-stage` 计算样式为 `matrix3d(...)`；快捷栏显示 Play a prompt tone / Mute / Lights on / Lights off / Open audio / Open camera 与 1 条滑杆（S3 只有屏幕表面 `roles=[1,0]`，不显示灯珠亮度滑块，灯珠亮度滑块由单测覆盖），关灯将 `glow.scope` 置 0 后亮灯恢复，提示音/静音切换与按钮文案/反馈正常，按键盘提交背光滑块使 `backlight` 从 100 变 99，`Open audio` 展开至 Media/Audio 子页，`Open camera` 展开至 Media/Camera 子页并启动设备摄像头，收起后快捷栏 `Stop tasks` 出现并停止任务且反馈 stopped；展开后摘要仍只有一份，标签精确为 Overview & controls / Display & lighting / Media / Attitude / System & network（无通用模块），内联切标签不改 hash，Overview 展开态隐藏与摘要重复的遥测（无 `.overview-link`/`.metric-panel`/`.summary-telemetry`）和 `.device-controls`、保留 `DeviceFacts` 与状态/能力/活动，Attitude 页为非紧凑 `.attitude-scene` 并显示六轴与历史；「Enlarge workspace」弹窗保留当前标签，在弹窗切到 Attitude 后关闭仍保留该标签与摘要；独立页 `overview` 保留完整概览（`.device-controls`、`.overview-link`、4 个 `.metric-panel`、`.facts-grid`）且侧栏保留 6 分组 Overview/Sense/Control/Media/Link/System；旧 selection `display`/`rgb` → Display & lighting，`audio`/`camera` → Media/Audio 与 Media/Camera，`network`/`system` → System & network 均逐项验证；运行时样式审计过滤 Mantine 自带 `.m_*`/`data-*` 规则后 244 条应用规则无 `backdrop-filter`/gradient/`@keyframes`/animation/`empty-radar`，全元素计算样式同样无 backdrop/gradient/animation（Mantine 依赖自带的 overlay/loader 规则存在但未命中计算样式），全程无 `pageerror`/`console.error`；验收改变的背光、辉光与静音均恢复原值。

配网页自己的顺序是 `hello` → `POST /session` → `POST /api/v1/key`（把当前 key 存进 `creds`）→ `GET /scan`：列表在 AP 起来之前就扫好并发在 `Network::scan` 槽里，打开页面不再扫描。只有按钮才 `rescan`：页面先记下 `X-Scan-Generation`，发完命令每 600 ms 取 `GET /scan`（至多 25 次），代次**前进**才换列表——只看第一次 200 会拿到上一轮。一次扫描会把电台借走 0.65–1.0 s，所以轮询可能拿到网络层失败而不只是 `503`：页面把两种都当重试，用尽 25 轮才报「设备没有响应」。提交 join 后页面每秒读一次 `GET /state` 看 `link.setup` 与 `link.phase`：设备离开热点（请求失败或 `setup` 变假）就停，仍在热点且相位 `failed`、或 20 s 仍守着热点，就把「正在加入」清掉并提示口令。

`/assets/*` 答 `Cache-Control: public, max-age=31536000, immutable`：名字带内容哈希，升级固件只会换 URL，浏览器不必回问。入口 `/`（以及回退到它的未知路径）仍答 `no-store`，`index.html` 每次都重新取，才不会让旧 HTML 指向已不存在的旧哈希。`[测试]` `web::asset` 断言 `/assets/` 是 `Immutable`、入口是 `NoStore`；`/favicon.ico` 答 `204`。

## 面板上的 Server 页

`PageId::Server`（`ALL[8]`，菜单 Devices 组、`Http` 之后；`ALL` 现在与菜单展示顺序一致，`Splash` 仍是跳过的瞬态）是本机服务的状态面板，不走 `ScrollPage`：`ScrollPage::descriptor()` 固定 `Repaint::PageOrOverlay`，而 `page_moved` 不比较 `server`/`link`，统计和地址变了不会重绘。它用 `PageDescriptor::with_repaints(Repaint::When(server_moved))`，判据是 `page` / `lang` / `theme` / `server` / `link` / `pages.server_page`。普通页没有 `ScrollPage` 的代答，必须自己实现 `on_target`：用 `gesture::claim` 把命中的 tag 翻成 `GestureIntent` 再交给 `handle_event`，否则按钮和密钥框只画不收点击。

- 行：`IP`、`PORT`（`iot_core::web::HTTP_PORT`）、`MODE`（`STA` / `AP` / `OFF`）、`MAC`、`KEY`、`REQ`、`HEAP`、`WEB`。没有地址或 MAC 时打 `-`。
- `KEY` 与串口打印的是同一把：开机先用 `Store::key()`，没有再 `new_device_key()`；`Wiring.key` → `Boot.key` → `DeviceState.server.key`。配网页换 key 后 worker 发 `WebIntent::Key`，这一行当场改。`PasswordField` 默认 8 颗弹点，框宽 24 个字符，点一下显形，离开页面复位；显形开关是页面私有状态，经 `PageSnapshot.server_page.revealed` 给绘制层。
- `WEB` 是开/关加一个按钮：`WebIntent::SetServing(!serving)` → `DeviceState.server.serving` → 协调器每帧发布的 `WebState.serving`。worker 在 `serve_socket` 循环顶读到关，就 abort 非 `Closed` 的 socket 并每 250 ms 轮询；正在回答的那一题会先答完。重新打开后恢复 listen，不需要重启。
- `REQ` 是自开机累计的已答请求数（一条请求一条：keep-alive 下同一连接可有多条，含 malformed 的 `400`）；`HEAP` 是**上次回答或上次链路报告时**的空闲堆字节，STA 关联存续时链路每 2 s 报告一次，所以空闲时它也会刷新。worker 用 `WebIntent::Stats { served, heap_free }` 发绝对值，满总线丢一条只会让面板老一帧。
- `[测试]` `services/server` 的页面/服务测试覆盖显形锁存、离页复位、开关取反与 `Stats` 覆盖；`services/tests.rs` 的黄金表按 `ALL` 顺序加了 `server` 两行（菜单因多一个入口两行也重算）。

面板第一轮反馈修了四处：按钮换页顺序改为与菜单展示一致（`Http` / `Server` 在 `ALL` 和枚举里都排在 `Network` 之后、`Env` 之前，`Splash` 仍是跳过的瞬态，新增 `the_grid_and_the_button_walk_one_order` 钉住）；标题从 `WEB SERVER` 改成 `SERVER`（中文 `服务器` / `伺服器`）；`KEY` 框从 16 个字符加宽到 24 个字符；`KEY` 与启停按钮原来只画不收点击，根因是普通页没有 `ScrollPage` 的默认 `on_target`，补上后 tap 才经 `gesture::claim` 进 `handle_event`，同时重绘判据补 `pages.server_page`，否则显形锁存变了也不会重绘。`[测试]` `the_services_path_flips_the_switch_and_shows_the_key` 走 `Services::on_input → apply → snapshot` 全链，`the_server_page_paints_the_key_it_is_given_and_the_switch_it_offers` 断言显形和关服务各改变像素。

## 面板 GLOW 页的两块

灯页面在 `services/lighting/mod.rs`：同一页现在用 `Section` 标题分成 **Display**（辉光：范围、图案、周期、色相、峰值，加一句图案说明）与 **Backlight**（背光滑块）两块，与网页的「显示 / RGB」对应。两张标题都用已有的 `Msg::SectionGlow` / `Msg::SectionBacklight`，没有新增文案。顺序是辉光在前、背光在后：背光滑块原来夹在峰值之后、说明之上，说明一度读起来像在讲背光。
`[测试]` 手势测试按 `layout.rect`/`center_on` 找控件，不写死 y，所以分块后不破；黄金表里 `lighting` 两行按预期像素变化重算（`PAGE_GOLDEN_UPDATE=1`）。

## 宿主模拟器

`web-sim`（`crates/app/src/bin/web-sim.rs`）用 `std::net::TcpListener` 在 `127.0.0.1:8099` 起同一套 `web::route`，状态来自真的 `DeviceManager`，扫描列表是合成的。默认 key `DEMO1234`，`IOT_WEB_SETUP=1` 模拟配网热点；`moon run iot:web-sim` 启动。它让 SPA、鉴权与动作在不开板时就能回归，也是 Vite 开发代理的后端。

## 实测

`[实测]` `moon run iot:image`（2026-12-10，6 个 STA socket + 按组件引样式后）链接通过静态栈断言：`_stack_start_cpu0 − _stack_end_cpu0 = 81,912 B`，下限 `57,344 B`，余量 **24,568 B**。量法：`nm -n target/xtensa-esp32s3-none-elf/release/vanling | grep _stack_`；串口同时打印 `main stack 81912 B`，`stack peak 22424 B of 81912 B`。socket 缓冲随 `Box::pin` 在堆上，所以多 3 条只吃堆。

`[实测]` 烧录 S3（`espflash flash --chip esp32s3 --flash-size 16mb --partition-table partitions/lckfb-szpi-esp32s3.csv`，2026-12-10），应用区 `2,593,072/6,291,456 B`（41.22%），串口打印 `[WEB] device key …`（合成示例 `ABCD2345`），落地 `Menu`。关联后它答了 `hello` / `state` / `/`（gzip 200、无 gzip 406）/ `/portal`（17,489 B）。这一轮早些时候台架窗口很差（`ping` 12 个包只回 5 个，RTT 0.6–0.95 s，`app-*.js` 停在 8–33 KB）；修好写超时后同一台架 5/5 完整。下表里这一轮没复测的动作仍取 2026-12-09 那版实测；标识已换成合成值：

```text
GET /api/v1/hello  -> {"name":"vanling-cdef","mac":"02:1F:88:AB:CD:EF","setup":false,"key":true,"heap":397700}
GET /api/v1/state  -> 200（带 X-Device-Key），字段与 WebState 一致
GET /  gzip        -> 200, Content-Length: 276, Content-Encoding: gzip, Cache-Control: no-store
GET /  no gzip     -> 406, "this build carries only gzip; ..."
GET /assets/app-<hash>.js   -> 200, 159,927 B, Cache-Control: public, max-age=31536000, immutable
GET /assets/app-<hash>.css -> 200, gzip
GET /portal        -> 200, 17,489 B, Cache-Control: no-store
GET /api/v1/state  -> 401（无 key）
POST /api/v1/action {"op":"light","instance":0,"action":"toggle"} -> 200
POST /api/v1/action {"op":"lighting","control":7,"pct":80}        -> 200（state 里 backlight=80）
```

注：`GET /portal` 一行是 2026-12-10 删除前的实测，该路由现在回 SPA 入口。

`[实测]` 2026-12-12 控制台重构后双板烧录（S3 `IOT_PORT=` + `iot:flash-s3`，C6 `espflash flash --chip esp32c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv -a hard-reset`）：S3 应用区 `2,606,480/6,291,456 B`（41.43%），C6 `1,196,176/6,291,456 B`（19.01%）。串口关键行：两块都打印 `[WEB] device key …`；S3 `[CLOCK] running at 240 MHz`；C6 `[CLOCK] asked for Fast, this part reached Normal` + `running at 160 MHz`——`health.clock` 报的就是这个实际档位。两块都在 LAN 上取到 `/`（gzip 200、`text/html; charset=utf-8`）与 `app-<hash>.js`（161,330 B gzip）：

```text
GET /api/v1/hello -> {"name":"vanling-cdef","mac":"02:1F:88:AB:CD:EF","setup":false,"key":true,"fw":"0.1.0","chip":"ESP32-S3","heap":356128,"heapTotal":524288}
GET /api/v1/state -> 200（带 X-Device-Key）：roles=[1,0]、backed=31、glow={"scope":1,"pattern":1,"period":3000,"hue":28,"peak":255}、health={"heapFree":356128,"heapMin":356080,"clock":240,"uptime":18,"served":8}
POST /api/v1/action {"op":"glow","scope":1,"pattern":1,"period":2600,"hue":40,"peak":210} -> 200（state 里 glow 同步）
POST /api/v1/action {"op":"lighting","control":7,"pct":55} -> 200（state 里 backlight=55）
```

C6 同一版：`hello` 报 `chip":"ESP32-C6"`、`heapTotal":131072`；`state` 的 `roles=[2,0]`、`backed=16`、`clock=160`；`lamp` 写 `instance=0`、`mode=2/brightness=180/hue=170` 得 200，`state` 里 `mode=2/brightness=180/hue=170`。C6 没有屏幕，所以网页只出 RGB 页（灯珠卡）与概览，没有 Display 页；这正是 `roles`/`backed` 过滤在真机上的样子。

`[实测]` 台架两块板都连着时端口号随插拔变化：本轮 C6 是 `cu.usbmodem14201`、S3 是 `cu.usbmodem1442301`，先用 `espflash board-info --port …` 认芯片再烧。S3 的 `moon run iot:flash-s3` 不挂 monitor，烧完直接复位；C6 的 `moon run iot:flash` 带 `--monitor`，验串口时改用 `espflash monitor --non-interactive` 并在 14 s 后手动结束。
`[实测，2026-12-19 录音后端]` 本轮门禁：`cargo fmt --check && cargo clippy -- -D warnings` 通过；`moon run iot:check-features` 全部 ok（host 六个 feature、bare-metal 各能力、S3/C6 的 wifi 组合与 host/host,localpage）；`moon run iot:test` 为 `iot-core` 661 + AEC 集成 10 通过、`iot-app` `host,localpage` 1058 通过（0 failed），`moon run iot:test-nopage` 264 通过、`moon run iot:test-bsp` 111 通过；`moon run iot:check-host`、`moon run iot:check-c6`、`moon run iot:check-s3` 通过；`moon run iot-ui:typecheck && moon run iot-ui:test` 15 文件 107 用例通过；`moon run iot:smoke-host` 与 `moon run docs:check-translation` 通过。`moon run iot:image` 生成两板产物：S3 `vanling-iot-lckfb-szpi-esp32s3-0.1.0-dev.0.20261219.6182de4-{xtensa-esp32s3-none-elf.elf,merged.bin}`，应用区 `4,771,872/6,291,456 B`（75.85%）；C6 `vanling-iot-esp32c6-devkitc-1-0.1.0-dev.0.20261219.6182de4-{riscv32imac-unknown-none-elf.elf,merged.bin}`，`3,152,288/6,291,456 B`（50.10%）；合并镜像内 `recordings` 分区位于 offset `0x612000`、长度 `0x200000`（2 MB）。`IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3` 烧录并 watchdog 复位成功，串口启动打印 `[REC] 8 recording slots ready`、`running at 240 MHz` 并到达 `Connected`，无 panic。真机经局域网校验：`GET /api/v1/state` 的 `backed` 为 `63`（含录音位 32），`recordings` 初始为 `[]`；`POST /api/v1/action {"op":"recording","action":"start"}` 后等待约 1.2 s 再发 `stop`，state 返回 `recordings:[{"id":0,"ms":1580,"bytes":5068}]`；`delete id 0` 后回到 `[]`。下载帧流与 UI 端到端未在真机浏览器重复验收，芯片结论止于上述烧录、串口与动作回读。

## 台架验收的成本

`[实测]` 2026-12-11 这一轮从改代码到双板验收，时间主要不在代码上：S3 走 xtensa docker 镜像时每次全量重编 8–10 分钟（注释、socket 常量、`IOT_LOG_LEVEL` 都算构建输入），换一次 socket 数就是一轮；同一台架的 Mac↔AP 链路会在几分钟内从 0 % 摆到 20 % 丢包，坏窗口里 6 并发取入口的 0/6 与固件无关；每版固件都要重新烧录并等一个干净窗口。

所以验收按这个顺序：路由、鉴权与动作先用 `web-sim`/宿主测试验，板上只烧候选与终版两次；并发压测前先 `ping -c 10 <AP>`，有丢包就等，不把坏窗口的失败写成结论；探针一次跑完入口、bundle、keep-alive、6 并发、设备 ping 与串口尾部——逐条手敲会漏 `--compressed`，而缺它时设备按设计回 `406`，很容易误判成固件故障。

## 无线与吞吐

`[实测]` STA 关联后与 setup AP 起来后都做两件事：`set_power_saving(PowerSaveMode::None)`（驱动默认已是 `None`，仍显式关）与 `set_max_tx_power(16 dBm)`。`esp-radio` 默认只发 5 dBm，本台上每个回复都丢；16 dBm 是驱动注释里认证失败（约 65）以下的安全值。AP 路径此前漏了这两步：2026-12-11「没连过路由器、直接进 setup AP」的 S3 给手机取页只有 1–2 KB/s，现在两条路径共用 `tune_link()`。`LISTEN_INTERVAL` 从 10 改成 1：本机市电供电，没有省电收益。两处都是台架实测的因果不明项——同一版固件在同一信道会从「ping 40/40、state 40/40」摆到「ping 0/30、160 KB 传到一半停」，RSSI 始终 −48…−58 dBm，Mac↔路由器全程 0 % 丢包，所以别把这段当成稳定性的证明。

`[实测]` 发送缓冲决定 bundle 速率：单段（1,460 B）时 13 KB/s（160 KB 要 12 s），四段 35–46 KB/s；八段反而乱序。对端延迟 ACK 决定节奏，所以再大的缓冲不换来提速。干净窗口里同一个 160 KB bundle 用 0.48–0.63 s（250–330 KB/s），末次验收（AP ping 0 % 丢包）却是 4.45 s / 1.97 s（36/81 KB/s）；坏窗口 7–22 s——先看链路，再怀疑缓冲。配网 AP 只发一个配网文档（当前 5,000 B gzip），所以它的 13 条 socket 用单段（C6 3 条）；STA 仍用四段、6 条（C6 3 条），浏览器首屏取 index + CSS + JS 用 3 条。`[实测]` 配网首屏当前是 5,000 B gzip 一个请求（脚本内联）；176 KB 的 bundle 只在 LAN 上出现。

`[实测]` 同一台架几分钟后也会出现单条新连接被 RST（SYN/SYN-ACK 丢失，`curl` 直接 `(56)`、收到 0 B），串行 10 次里 1 次；这与 socket 上限无关——6 条并发请求在同一窗口里仍能全部完成。判断先看 `ping` 与串口，再怀疑代码。

`[实测]` 工作区 `embassy-net` 打开 `auto-icmp-echo-reply` 后设备能回 ping，这是排查链路时最快的信号；不开时设备在线也不回 ICMP。它不参与 HTTP。

`[实测]` C6（`espflash flash --chip esp32c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv`，应用区 `1,169,168/6,291,456 B`，18.58%）启动打印 `[WEB] device key …`，`strings` 里有 `/assets/app-`。但这块板是无屏 Headless 且没有保存过网络，`link` 直接 `park`（`[WIFI] no page surface and no saved network; waiting offline`），所以**页面此时不可达**；要么在编译期给 `IOT_WIFI_SSID`/`IOT_WIFI_PSK`，要么先在带屏设备上配网——无屏板不会自己开配网热点。

`[实测]` 本轮先踩到两个静默回退，都已修：Docker 未挂 `dist` 时 `WEB = None`（见上）；`index.html` 的 `Content-Type` 曾因路由是 `/` 而落成 `application/octet-stream`（`build.rs` 现按 `/index.html` 取类型），`web` 路由测试里钉住 `text/html; charset=utf-8`。
