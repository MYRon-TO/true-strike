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
