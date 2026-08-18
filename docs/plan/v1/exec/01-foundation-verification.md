# 阶段 1 验证记录

## 步骤 3：`/dev/video0` 摄像头探针

验证时间：2026-08-18T06:08:11Z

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
- 30 帧源缓冲区长度：每次观察为 1,843,789 字节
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

探针仅为独立 example，没有实现 Camera Actor、正式 Frame、运行时 YAML 读取、业务消息或固定配置。`Cargo.toml`/`Cargo.lock` 的唯一依赖调整是启用实际 MJPEG RGB 转换所需的 nokhwa `decoding` feature。

## 步骤 4：应用固定配置与启动校验

- 固定帧上限采用步骤 3 已验证的 `1280 × 720`；运行时不读取 `data/camera.yaml` 或其他外部配置。
- 固定时间参数为：检查执行超时 30 秒，检查取消宽限期 10 秒，Camera 停止、Inspection Worker 关闭和 Inspection Actor 关闭截止各 10 秒。
- 启动入口在日志、GUI 或硬件组合前调用固定配置校验。校验使用 checked 算术，并以稳定 `ConfigError` 枚举报告零值、取消边界和尺寸/内存表示错误。
- 阶段 1 仅完成运行边界和静态约束验证；后续算子资格验证若证明取消延迟要求更严格，必须在对应阶段重新审查 10 秒取消宽限期。
- 单元测试通过显式构造配置覆盖零宽高、五个零时长、取消宽限期超过检查执行超时、像素乘法溢出、`i64` 像素上限和 `255 × width × height` 溢出；固定配置同时验证 RGB 字节长度及平台 `usize` 转换。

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
