+++
title = "检查任务与缓存记录"
weight = 80
sort_by = "weight"
+++

<!-- doc-audience: ai -->

# 检查任务与缓存记录

`apps/iot` 的验证循环：`moon` 的缓存键由什么组成、哪些任务必须显式点名脚本。**AI 产出，未经人类审阅**，见[上级说明](@/records/_index.md)。

每条判断标注依据：**`[测试]`** 有对应单元测试，**`[实测]`** 有实测数字并附复现方式，**`[据称]`** 未复现、仅留痕。

## moon 的缓存键

`[实测]` `.moon/cache/hashes/<hash>.json` 就是键本身，逐项列出 `command`/`script`、`args`、`env`、`inputEnv`、`outputs`、`toolchains`、`version`，以及 `inputs`——**每个文件一条 sha1**。

- **不写 `inputs` 时默认是「这个项目下的每个文件」**：`check-host` 默认键有 121 条，含 `.gitignore`、`assets/*.mid`、`partitions/*.csv`、`linker/*.x`，另加 `.moon/workspace.yml` 与 `.moon/toolchains.yml`。`apps/iot/moon.yml` **不在**其中（命令文本在 `script` 项，改命令仍失效）。
- **写了 `inputs` 是替换，不是叠加**；只写脚本名会把项目文件整批踢出去。
- 相对路径按项目根解析，`..` 不合法；**以 `/` 开头按仓库根解析**。

`moon.yml` 的 `fileGroups.build-inputs` = `'**/*'` + `'/scripts/iot-xtensa.sh'`。

### 盲点：经仓库根脚本编译的任务

`check-s3` / `check-features` / 七个 `probe-*-s3` 都经 `scripts/iot-xtensa.sh`，而它在项目外 ⇒ 不在默认哈希里 ⇒ **改了分派脚本缓存不失效**：moon 会重放旧结论，或把分派脚本已不再描述的探针 ELF 当完好 `outputs` 留在盘上。

`[实测]` 拿 `check-host` 当靶子验过：基线键 `0973f854`；给脚本追加一行注释后任务真跑、键变 `577401ca`；还原成逐字节相同后键回到 `0973f854` 且命中缓存。⇒ 脚本内容确实进键，键是内容寻址的。

所以这些任务的 `inputs` 现在显式写 `@group(build-inputs)`（`check-features` 另加自己那个脚本）。`check-c6` 不经分派脚本，但它的 `inputs` 就是 `check` 那份清单，一并引用同一个组。

## `check-features` 与 `check-c6`

`[实测]` `check-features` 矩阵 15 个子集（宿主 6 + 裸机 9）：什么都没改重跑 **0.09 s**（重放，输出带 `cached`）；改源码全价 **2m20s**；只改脚本 **35 s**。单个 S3 子集产物热时 **2.48 s**、首次 **14.84 s**——那 ~15 s 是真在编译。`docker run` 起一次 0.45 s，所以两分钟买的是 cargo 工作量，缓存只省「没改也重来」。

`check-c6` 现在是宿主命令（`--bin vanling --bin wifi-probe`）：`riscv32imac-unknown-none-elf` 有预编译 `core`/`alloc`（`rust-toolchain.toml` 的 `targets`），不需要 esp fork 或 `-Z build-std`；C6 固件本来就由宿主 stable 产出；`[实测]` 容器 1m12s → 宿主 1.46 s（产物热）。`check-c6` 后立刻跑 `check` 是 0.19 s，两者共用产物。**S3 仍走容器**：Xtensa 没有预编译 rust-std。

## 被否：8 次 `docker run` 合成 1 次

理由是「每次有固定成本」，**实测推翻**：起一次 0.45 s（5.4 s 是冷容器/冷 VM 读数）⇒ 合成一次最多省 3.5 s，代价是给 `iot-xtensa.sh` 加批量协议（stdin 传命令行、失败归属、离线重试）。不划算。

## 保留的守卫：C6 子集仍经分派脚本

`iot-xtensa.sh` 里 `ESP_HAL_CONFIG_DATA_CACHE_SIZE` 是 S3-only，无条件 export 会炸 C6 构建（esp-config 把对本芯片不生效的选项当未知项直接失败）。这条 gating 原先由 CI 的 `check-c6` 守着；改宿主后**只有 `check-features` 的 C6 子集还在把非 S3 目标交给分派脚本**，所以那个子集特意不改——它是这条 gating 在 CI 里唯一的见证。

## 未决与机器侧

- **`check-s3` 拆产品／探针两条**：收益未量，且会动摇「五个 bin 每次 `check-s3` 都编一遍」这条防腐线（见[本目录首页](@/records/iot/_index.md)「探针」节）。
- **`smoke-host` 开了缓存**（15 s → 0.084 s 重放）：产物是一段日志，重放带 `cached` 标记；要真跑用 `moon run --force`。**tap 不能借按钮**：`HostBoard` 曾用第二颗按钮冒充 Speaker 页的 tap；按钮改成「任何页面都翻页」（`a_button_click_turns_every_page_that_has_one`）后，页面永远收不到 tap；现在假板带合成触摸源（Down→Release 走 `TouchGestures`），与真机面板同一条路径。
- 八套 S3 子集并行需要各自的 target 目录（cargo 对同一目录加锁），磁盘放不下——这是矩阵不能再快的机器侧原因。
