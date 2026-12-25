# true-strike

`true-strike` 是 Rust 2024 workspace 中实现的视觉检查桌面应用。v3 面向静止工件：手动触发一次，固定方案各路的最新帧，按通道执行检测，最后给出一个整件结论。各相机独立采集，不保证同步曝光。GUI 与实际设备组合仍需用户验证。

## Workspace 架构

生产依赖方向为 `domain <- vision <- inspection <- application <- gui`，并由外层 crate 组合：

- `true-strike-domain`：运行时无关的 ID、时间、几何、Frame 和执行契约；
- `true-strike-vision`：轮廓模板 codec、预处理、距离和匹配算法；
- `true-strike-inspection`：配置、内置算子描述符、不可变 Plan 和检查运行时；
- `true-strike-application`：用例、App Controller、Camera/Inspection 生命周期和稳定 ports；
- `true-strike-adapters`：生产 V4L 摄像头适配器；
- `true-strike-gui`：只依赖稳定应用/领域边界的 iced 界面；
- `true-strike-bin`：唯一生产 composition root，装配 registry、projector、adapter、应用与 GUI；
- `true-strike-tools`：非生产 qualification、报告检查和探针工具，能力均由 feature 隔离。

详细边界见 [workspace 说明](docs/workspace.md)、[系统架构](docs/core/Architecture.md)和[行为规约](docs/core/Contract.md)。

## 开发环境

`flake.nix` 面向 `x86_64-linux`，提供 Rust、Wayland、libxkbcommon、Vulkan/Mesa、clang/libclang 和 V4L2 所需环境：

```bash
nix develop
```

父 shell 的旧 `LD_LIBRARY_PATH` 可能干扰 Nix；可从普通 shell 使用：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo build --workspace --all-targets --all-features
```

非 Nix Linux 至少需要 Rust 2024 edition 可用的 Cargo/rustfmt/Clippy、C/C++ 构建工具、Wayland 与 libxkbcommon 开发库、Vulkan/Mesa 驱动和 V4L2 支持。GUI 需要可用的 Wayland 图形会话。

## 构建、检查与运行

不会打开 GUI 或真实设备的常用命令：

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --workspace --all-targets --all-features
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
```

### 非窗口回归测试

以下核心 crate 测试彼此独立，可按需单独运行：

```bash
cargo test -p true-strike-domain
cargo test -p true-strike-vision
cargo test -p true-strike-inspection --all-features
cargo test -p true-strike-application --all-features
cargo test -p true-strike-adapters
```

`true-strike-bin` 的库、六个工作流和 `gui_composition` 装配测试使用相机替身，不打开窗口或真实设备：

```bash
cargo test -p true-strike-bin --features test-support --lib
cargo test -p true-strike-bin --features test-support --test application_workflow --test color_extraction_workflow --test edit_workflow --test edit_workflow_stage2 --test production_workflow --test shutdown_workflow
cargo test -p true-strike-bin --features test-support --test gui_composition
```

### 用户执行的全 workspace/GUI 测试

以下完整命令包含全部 target 和 feature，可能涉及 GUI 环境，不属于自动化非 GUI 门禁。用户应在合适的 Wayland 会话中运行，并在要求重复回归时完整运行两次；本文不记录执行结果：

```bash
cargo test --workspace --all-targets --all-features
```

用户在 Wayland 会话中启动生产应用：

```bash
cargo run -p true-strike-bin
```

生产 composition 使用 `true-strike-adapters` 的 `V4lCameraFactory`；生产依赖树不使用 nokhwa。`nokhwa` 只保留在 `true-strike-tools` 的可选 `camera-probe` feature 中，不属于生产摄像头路径。

## 从方案到生产

操作细节见[用户手册](docs/tutorial/user-guide.typ)。可复制[单路颜色方案](tests/fixtures/config/core_documented_v3.json)或[双路端部标记方案](tests/fixtures/config/marked_part_v3.json)，通过“选择方案”打开副本。前者检查 `main` 的颜色是否匹配；后者对 `left`、`right` 的两个“标记”阶段取或，任一路匹配即可合格，但两路都必须成功执行。现场需重新核对 ROI、颜色、光照和规则。

1. **离线编辑**：启动不占用摄像头。主页填写首个通道 ID 和展示名，点“新建”保存 JSON，或“选择方案”，再点“离线编辑”。从导航栏新建通道和阶段，用“判定”面板设置整件规则。初始 `always_pass` 会让执行成功的整件一律合格，生产前务必修改并验证。
2. **看图配对**：从“通道”或未配对的“观察”面板进入设备配对，点“启动预览”辨认画面。点“选择通道”后点“分配此设备”，也可先“选择设备”再“分配到此通道”。通过“换配”调整已分配项。核对本轮分配，点“确认分配”返回编辑，未分配通道离线。“取消配对”保留已提交的通道增删。绑定与布局不写入方案。
3. **验证并保存**：在“观察”的实时画面框选区域，在“阶段”里取样并提交。点“测试本通道”查看本路数据；在“判定”中“提交判定规则”，校验并配齐全部通道，用正反样品“测试完整工件”。在“反馈”中点“查看图像”复核固定帧。校验、测试和保存只用已提交草稿；核对没有未提交输入后“保存”。
4. **整件生产**：“返回主页” → “选择方案” → “生产准备”。为每路分配不同设备，包括无启用阶段的通道，点“确认分配”进入生产。等各路实时画面都显示新工件，点“整件检查（空格）”或按空格，保持静止至完成。核对本次编号，逐路复核固定帧。拒绝或超时后仍显示的“上次结果”不是本件结论；执行失败也无整件结论。
5. **恢复**：首帧未到或检查忙时先等待。打开失败检查节点、权限、占用和 USB 带宽。断流不改变已固定的检查输入；编辑可重进配对重选中断路，生产须返回主页重新配齐全部通道。“刷新设备” → “确认刷新”会停止临时预览、清除暂存分配，保留有效正式绑定。

## 现场记录（用户在 Wayland 环境操作）

按 [R、M、H 清单](docs/plan/v3-1/README.md#验证约定)分开记录离线回归、界面操作和实机验证。可从终端运行 `cargo run -p true-strike-bin >现场.log 2>&1`（每次换文件名），保留默认 INFO 日志及结果截图。每组注明构建、CPU、USB 控制器/集线器接线、相机型号、通道与节点映射、方案修订号、样件预期和光照。

- **采集**：从单路到实际组合逐组启动。按本次进程的 `capture` 中 `opening`、`capture_id`、`device` 关联 `V4L stream started`（MJPG、1280 × 720、`interval_num / interval_den` 等效 1/15 秒）、`capture progress` 和 `capture stopped`。只统计成功采集，不是显示帧数。每路成功帧到达时约每 10 秒报一次累计 `frames`、`elapsed_ms`，停止时另报总数和 `reason`。在全部通道稳定采集的共同时间段内，等每路至少有两条汇总后再统计。按日志时间选取各路最接近起止点的两条记录，注明实际窗口与偏差。同一次打开内 fps = `1000 × Δframes / Δelapsed_ms`。记录不足时延长观察或重新测量。记录打开失败、断流、恢复及重新打开结果。
- **检查**：交替换件，对照“本次结果”编号、固定帧、阶段输出和预期统计错件。`controller inspection` 按进程、`session_id`、`inspection_id` 对应；`elapsed_us` 用单调时钟从 Controller 取出请求开始处理到发布结果，含编辑建计划和取图，不含此前排队及界面绘制。按 `kind`（Test / Production）、`scope`（Channel / Workpiece）和 `outcome` 分组统计样本数、中位数和最大值。`success` 包括正常判为不合格；`failed` 为执行失败。`timeout` 计至收到超时事件，`cancelled` 计至返回主页或关机状态提交，`rejected` 计至决定拒绝并记录原因，无新检查 ID（忙时也不借用在途 ID）。后三类单列，不混入完成耗时。未测组合标注未验证。

## 工具

以下命令只校验已提交的轮廓样本清单或既有报告，不打开 GUI、摄像头或 held-out qualification 图像：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```

样本分组、调优纪律和报告维护见 [qualification 文档](docs/qualification/README.md)。摄像头探针、硬件验证和 iced 探针会访问设备或打开窗口，只能由用户在具备条件时执行；普通构建和检查不会执行它们。

现场单路验证使用生产相机工厂。将示例中的 `/dev/video0` 换成本次选定的节点，并指定新的末帧输出路径：

```bash
cargo run -p true-strike-tools --features camera-verification --bin camera-verification -- --device /dev/video0 --duration-seconds 60 --output last-frame.ppm
```

## 验收清单维护

[验证与现场验收](docs/plan/v3-1/README.md#验证约定)列出集成场景和验证命令，[测试索引](tests/acceptance/v1_tests.tsv)记录验收项对应的测试。测试增删或改名时必须同步清单并运行：

```bash
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
python3 scripts/verify_acceptance_index.py --self-test
```
