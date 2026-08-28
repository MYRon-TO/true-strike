# 阶段 1 验证记录

## 步骤 3：`/dev/video0` 摄像头探针

验证时间：2026-08-18T06:21:51Z

### 环境与枚举

- 设备：`/dev/video0`（字符设备，当前用户可读写）。
- nokhwa 后端：`Video4Linux`（显式指定，非自动后端）。
- 设备索引：`0`；名称：`LRCP USB2.0: LRCP USB2.0`；描述：`Video4Linux Device @ /dev/video0`。
- 原生枚举得到 37 个候选；完整结构化列表见 `data/camera.yaml`，探针每次运行也按实际排序打印全部候选。
- 排序规则：分辨率像素数降序，再按帧率降序；同像素数、同帧率仅以源格式名称作确定性并列排序，不改变批准的优先级。

### 候选稳定性与选择

启用 nokhwa `decoding` feature 后，37 个枚举候选均连续取得并转换 30 帧。每帧均检查：源缓冲区非空、源格式和尺寸不变、解码尺寸一致、紧凑 RGB8 长度严格等于经 checked 运算得到的 `width × height × 3`。

最终选择排序首位且稳定的模式：

- 源格式：MJPEG
- 分辨率：1280 × 720
- 帧率：30 fps
- 三次最终运行各自采样的第 1 帧和第 30 帧源缓冲区长度：均观察为 1,843,789 字节（不据此声称各轮全部 30 帧的压缩 MJPEG 长度相等；MJPEG 载荷大小无需恒定）
- RGB8 长度：每帧 2,764,800 字节
- 后续固定配置可采用的已验证最大宽高：1280 × 720（本步骤未修改固定配置）

nokhwa `Buffer` 不公开 V4L2 实际源行跨度，故源行跨度记录为 `null`。源通道底层顺序亦不由 SDK 单独公开，记录为 `null`；可观察的源 FourCC 为 MJPEG。转换使用 nokhwa `RgbFormat` 解码契约，输出经长度检查并写为 PPM P6：无 Alpha、无行填充、R/G/B 交错紧凑字节。

### 重复运行与释放

三次要求的顺序运行现均有完整结束证据：`/tmp/camera_probe_final_run1.log`、`run2.log` 与获授权补做的 `run3_retry.log` 均完成全部 37 个候选验证，打印最终选择，调用 `stop_stream` 成功，随后 drop Camera 并正常退出。

调试期间曾有一次并行调用导致 `Device or resource busy`，也曾有一次第三轮长命令被外部中断；验证记录未将它们伪装为成功。获授权补做的第三次运行自然完成，因此最终释放与重复打开门禁通过。

### RGB 布局与已知颜色手工检查

探针保存 `/tmp/true-strike-camera-probe.ppm`，并打印左上、中心、右下三个确定位置的 RGB 样本。将最终 PPM 转为 PNG 仅用于本次观察（未加入仓库）。实际画面中从左到右可清楚辨识绿色方形目标、红色柱状目标和蓝色圆形目标；红色目标显示为红色，蓝色目标显示为蓝色，未见 R/B 明显颠倒。该检查为用户批准的定性检查，不是色彩标定或计量测试。

### 验证命令

- `cargo run --example camera_probe -- /dev/video0`：通过（最终顺序运行 1/3，完整释放）。
- `cargo run --example camera_probe -- /dev/video0`：通过（最终顺序运行 2/3，完整释放）。
- `cargo run --example camera_probe -- /dev/video0`：通过（获授权补做的最终顺序运行 3/3；37 个候选全部验证并完整释放）。
- `cargo check --example camera_probe`：通过（44 units compiled）。
- `cargo clippy --example camera_probe --all-features -- -D warnings`：通过，无 warning。
- `git diff --check`：通过，无输出。
- `git status --short`：已执行；仅见本步骤允许范围内的未暂存修改/新增文件。

### 范围确认

探针仅为独立 example，没有实现 Camera Actor、正式 Frame、运行时 YAML 读取、业务消息或固定配置。nokhwa 仅保留同步 Camera 探针实际使用的 `decoding` 与 `input-native` features；未使用的 `output-threaded` 已移除。

## 步骤 4：应用固定配置与启动校验

- 固定帧上限采用步骤 3 已验证的 `1280 × 720`；运行时不读取 `data/camera.yaml` 或其他外部配置。
- 固定时间参数为：检查执行超时 30 秒，检查取消宽限期 10 秒，Camera 停止、Inspection Worker 关闭和 Inspection Actor 关闭截止各 10 秒。
- 启动入口在日志、GUI 或硬件组合前调用固定配置校验。校验使用 checked 算术，并以稳定 `ConfigError` 枚举报告零值、取消边界和尺寸/内存表示错误。
- 阶段 1 仅完成运行边界和静态约束验证；后续算子资格验证若证明取消延迟要求更严格，必须在对应阶段重新审查 10 秒取消宽限期。
- 单元测试通过显式构造配置覆盖零宽高、五个零时长、取消宽限期超过检查执行超时、像素乘法溢出、`i64` 像素上限和 `255 × width × height` 溢出；并直接测试 RGB checked 乘法溢出与模拟较窄平台索引上限。前置 `255 × pixels` 界限使 RGB 溢出在生产校验中不可达，`PlatformMemoryIndexOverflow` 则取决于目标平台字宽。固定配置同时验证 RGB 字节长度及实际平台 `usize` 转换。

### 验证命令

- `cargo test --lib config::`：通过。
- `cargo check --lib`：通过。
- `cargo check --bin true-strike`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过，无 warning。

## 步骤 5：iced/Tokio/阻塞任务技术验证

- `runtime` 使用 Tokio `watch` 作为有界替换式最新值通道；生产者递增发布，接收端只读取当前最新值，允许合并中间变化。
- 可靠一次性请求使用独立 Tokio `oneshot` 响应通道；探针点击后先显示等待状态，只有 `Task::perform` 收到响应消息后才写入响应值。
- 阻塞工作由命名为 `true-strike-blocking` 的专用 OS 线程执行，通过 `oneshot` 将结果交回异步侧。单元测试记录并断言其线程身份不同于调用线程。
- example 的 `Probe`、消息和交互状态均留在 example；正式 GUI 仅包含最小私有窗口壳，不定义正式 `AppState` 或业务协议。

### 自动验证

- `cargo test --lib runtime::`：通过，3 个测试通过。
- `cargo check --example iced_tokio_probe`：通过。
- `cargo check --bin true-strike`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过，无 warning。
- `cargo fmt --check`：未通过；仅报告既有 `examples/camera_probe.rs` 格式差异。该文件不属于步骤 5 授权范围，本步骤未越权格式化。
- `git diff --check`：通过，无输出。

### 手工验证（已通过）

- 用户批准目标 GUI 环境仅考虑 Wayland；已停止本会话中的 GUI 进程，不再尝试 X11 手工运行。
- `cargo run --example iced_tokio_probe`：用户在 Wayland GUI 环境运行，窗口表现正常；一次性请求返回 73，重复点击后结果保持为 73；阻塞工作未阻塞窗口，返回 99，重复点击后结果保持为 99。
- `cargo run --bin true-strike`：用户在 Wayland GUI 环境运行，窗口无异常。
- 根据新增批准决策，`Cargo.toml` 的 iced feature 已从 `x11` 最小替换为 `wayland`，保留 `tokio`、`wgpu`；`Cargo.lock` 已同步 Wayland 依赖。未保留 X11 后端。

步骤 5 的自动化边界验证与 Wayland GUI 手工验证均已通过。

## 步骤 6：环境说明与阶段收尾

验证时间：2026-08-18（阶段收尾）

### 可复现环境与依赖结论

- 根目录 `README.md` 已记录 Nix 与非 Nix Linux 构建条件、`LD_LIBRARY_PATH` 父 shell 规避方式、Wayland 会话要求、`/dev/video0` 权限与检查命令、两个可重复探针及完整质量门禁命令。
- v1 当前 GUI 目标仅为 Wayland。`flake.nix` 纳入 Wayland、libxkbcommon、Vulkan loader 与 Mesa，并在开发 shell 动态库路径中提供它们。
- 根据新增批准决策，`flake.nix` 保留 OpenCV、SQLite、LLVM/clang、libclang 以及相关 `LD_LIBRARY_PATH`、`LIBCLANG_PATH` 和 `CLANG_PATH` 配置，不按执行计划原始清理文字删除这些开发环境能力。
- Rust v1 阶段 1 未接入 `bardecoder`、`rusqlite`、OpenCV 或 `imageproc`；它们均不在当前 `Cargo.toml` 中。阶段 1 保留的直接 Rust 依赖分别服务于 Wayland GUI/异步集成、原生摄像头与 RGB 解码、阶段 2 严格 JSON 基础、Tokio 运行边界和 tracing 日志。
- `examples/camera_probe.rs` 已按 rustfmt 整理，步骤 5 记录的格式门禁差异已消除。`camera_probe` 与 `iced_tokio_probe` 都是可重复运行且仍有资格验证价值的最小探针，故均保留；未发现其他应删除的临时代码。

### `01-foundation.md` 证据对应

- **实施范围 3.1 工程结构**：`src/lib.rs` 与最小 `src/main.rs` 已分离；`domain`、`config`、`scheme`、`inspection::{core,worker,actor}`、`camera`、`frame_store`、`app_controller`、`gui`、`lifecycle`、`runtime` 和 `tests/support` 职责边界已建立。纯领域测试不启动 GUI、摄像头或文件系统业务依赖。
- **实施范围 3.2 固定配置**：固定上限为经摄像头验证的 1280 × 720，五个时间参数为批准值；启动组合前执行 checked 算术校验，参数不从方案文件读取。步骤 4 记录了各非法构造测试。
- **实施范围 3.3 可测试基础设施**：UTC 与单调时间边界、手动时钟/截止计时器、四类独立顺序标识及溢出路径、紧凑 RGB 小图、临时目录和 UTF-8 文件工具均由自动测试覆盖；并发基础测试不以真实 sleep 裁决。
- **实施范围 3.4 iced/Tokio**：步骤 5 自动证据覆盖 watch 最新值、oneshot 可靠响应和专用阻塞线程；Wayland 手工证据覆盖窗口启动、刷新、交互与关闭。演示消息只存在于 example，没有定义正式 `AppState` 或业务命令。
- **实施范围 3.5 摄像头与图像库**：步骤 3 及 `data/camera.yaml` 记录 Video4Linux 后端、37 个模式、最终 MJPEG 1280 × 720 @ 30 fps、每候选 30 帧稳定性、紧凑 RGB8 转换、SDK 不可观察的源 stride/底层通道顺序、三次顺序释放，以及已知红绿蓝场景确认 R/B 未颠倒。nokhwa 未进入 GUI、Core 或正式 Frame 类型。
- **实施范围 3.6 依赖与构建**：严格 JSON 与测试所需最小 Rust 依赖已存在；Rust crate 未接入条形码、数据库、OpenCV、imageproc；iced 仅启用 Wayland/Tokio/wgpu，nokhwa 仅启用同步原生摄像头探针与 RGB 解码所需的 `input-native`、`decoding`；统一 tracing 初始化已建立；环境复现说明见根 README。
- **自动化测试 4.1**：本步骤全目标 build 证明 library、binary、tests 与 examples 均可构建；20 个自动测试（18 个 library 单元测试、2 个集成测试）覆盖固定配置、时间、标识、运行边界和测试工具。
- **手工验证 4.2**：Wayland iced 与主窗口证据见步骤 5；摄像头完整帧、RGB 已知颜色检查和三次资源释放证据见步骤 3。本步骤未重复硬件或 GUI 手工操作，也未把它们写成新的自动执行结果。
- **交付物 5**：library/binary 工程结构、固定配置与启动校验、时间/标识/测试工具、iced/Tokio 集成边界、摄像头与 RGB 验证记录、阶段范围内的 Rust 依赖清单均已交付。
- **完成标准 6**：工程入口不再是占位代码；纯领域能力可独立测试；GUI、异步、阻塞和摄像头 SDK 集成均有证据；SDK 未越过摄像头探针边界；本节列出的格式、Clippy、测试和构建质量门禁全部通过。

### 阶段 1 最终验收状态

- library 与 binary 可编译，模块边界、固定配置校验、UTC/单调时间隔离、四类生成器顺序与溢出、可控并发测试基础均通过自动验证。
- Wayland iced 窗口启动/刷新/关闭、最新值与可靠响应的独立边界、阻塞工作不占用 GUI/Tokio worker 均有步骤 5 自动与手工证据。
- `/dev/video0` 完整帧、紧凑 RGB8、已知颜色 R/B 检查、三次释放和 `data/camera.yaml` 均有步骤 3 证据。
- Camera SDK 未进入 GUI、Inspection Core 或正式 Frame；未实现阶段 2、正式 Actor、配置格式、算子、检查状态机、生产/编辑界面或完整关机流程。
- 阶段 1 最终格式、Clippy、测试、构建门禁均通过；验证记录只陈述实际执行结果。因此 `01-foundation.md` 自动测试、手工验证、交付物与完成标准证据完整，阶段 1 状态为通过。

### 本步骤验证命令

以下命令均在当前工作树实际执行；Nix 均可执行。父 shell 的旧动态库路径通过批准的 `env -u LD_LIBRARY_PATH` 规避，未使用非 Nix Cargo 结果替代：

- `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check`：通过；仅输出 dirty Git tree 警告，无格式差异。
- `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings`：通过；`true-strike` 检查完成，无 warning。
- `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features`：通过；library 18 项、集成测试 2 项通过，binary 和两个 example 测试目标通过（各 0 项），共 20 项测试、0 失败。
- `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features`：通过；全部目标构建完成。
- `git diff --check`：通过，无输出。

### 偏差、阻塞与残余风险

- 批准偏差：执行计划步骤 6 原文要求删除 OpenCV/SQLite 等未接入 Rust 的系统包；用户新增决策明确要求保留这些包和 LLVM/clang 环境，并纳入已有 Wayland 图形库改动。本步骤按较新的明确决策执行并如实记录。
- 无阻塞项。没有运行阶段 2，没有修改核心规约、阶段计划、`docs/DEV.md` 或 `.gitignore`，也没有提交代码。
- 残余环境风险：Nix flake 固定 `x86_64-linux`；非 Nix 包名、设备 ACL 和 Vulkan/Mesa 驱动可用性依发行版与主机而异；GUI 手工证据仅覆盖用户已验证的 Wayland 环境；摄像头证据绑定当前 `/dev/video0` 硬件和记录时间。OpenCV/SQLite/LLVM 系统能力虽保留，但不代表它们已接入或验证为 Rust 阶段 1 运行依赖。
