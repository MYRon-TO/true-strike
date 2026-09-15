# true-strike

`true-strike` 是一个以 Rust 实现的视觉检查应用。本仓库当前完成 v1 阶段 1：工程边界、固定配置、可测试时间与标识基础设施，以及 iced/Tokio、阻塞执行和固定开发摄像头的技术资格验证。当前 GUI 目标仅考虑 Wayland；阶段 1 尚未实现正式检查业务闭环。

## Nix 开发环境

仓库的 `flake.nix` 面向 `x86_64-linux`，提供 Rust 工具链以及当前开发机所需的系统库：Wayland、libxkbcommon、Vulkan loader、Mesa、clang/libclang、OpenCV 和 SQLite。进入环境：

```bash
nix develop
```

如果父 shell 已有旧的 `LD_LIBRARY_PATH`，它可能使 Nix 自身加载错误的 `libstdc++`。此时从父 shell 直接运行命令应先移除该变量，例如：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
```

`flake.nix` 中的 OpenCV、SQLite、LLVM/clang、`LIBCLANG_PATH`、`CLANG_PATH` 和相关 `LD_LIBRARY_PATH` 配置作为已批准的开发环境能力保留。不过 Rust v1 阶段 1 **没有接入** OpenCV、`rusqlite`、`bardecoder` 或 `imageproc`；它们不在 `Cargo.toml` 的阶段 1 Rust 依赖中。摄像头使用 nokhwa 原生 Linux 后端和其 RGB 解码能力。

## 非 Nix Linux 环境

包名因发行版而异；至少需要安装：

- Rust 2024 edition 可用的 `rustc`、Cargo、rustfmt 和 Clippy；
- `pkg-config`、C/C++ 构建工具、clang 和 libclang；
- Wayland 客户端开发库、libxkbcommon；
- Vulkan loader 和可工作的 Vulkan/Mesa 图形驱动；
- Linux V4L2 设备支持。

若需要复现 Nix shell 的全部开发能力，还需 OpenCV 与 SQLite 开发库，即使阶段 1 Rust crate 尚未链接它们。GUI 必须在可用的 Wayland 会话中运行；确认 `XDG_SESSION_TYPE=wayland`、`WAYLAND_DISPLAY` 已设置，并确保图形驱动允许当前用户创建 Vulkan surface。v1 当前不以 X11 为目标。

## 摄像头与权限

阶段 1 固定资格验证设备为 `/dev/video0`。先检查设备和当前用户权限：

```bash
ls -l /dev/video0
stat /dev/video0
id
getfacl /dev/video0       # 若系统提供 getfacl
v4l2-ctl --device=/dev/video0 --all  # 若系统提供 v4l-utils
```

当前用户必须对设备具有读写权限。通常通过发行版的 `video` 组或登录会话 ACL 授权；修改组成员后需要重新登录。不要用长期以 root 运行应用的方式绕过权限。摄像头探针只接受固定设备，并可重复执行：

```bash
cargo run -p true-strike-tools --features camera-probe --bin camera-probe -- /dev/video0
```

探针会枚举模式、为每个候选检查 30 帧、转换为紧凑 RGB8，并将样本写到 `/tmp/true-strike-camera-probe.ppm`。实际设备资格验证结果见 `docs/plan/v1/exec/01-foundation-verification.md` 和 `data/camera.yaml`。

## 阶段 5 摄像头硬件验收

阶段 5 的命令行验收工具使用正式 Latest Frame Store、Camera Actor 和固定 nokhwa 生产适配。它默认持续采集 10 分钟，以 500 ms 的慢节奏读取最新帧，报告 frame_id 跳跃和当前帧共享引用计数，测量停止耗时，并把最后一帧无损保存为 PPM：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo run -p true-strike-tools --features camera-verification --bin camera-verification
```

`--duration-seconds N` 仅用于缩短本地冒烟运行，不能作为最终硬件验收记录；可用 `--output PATH` 更改默认输出 `/tmp/true-strike-camera-stage5-last.ppm`。最终验收需要用户顺序运行上述默认时长命令两次，并手工查看两次输出及保存图像，确认红、绿、蓝通道、图像方向、停止小于 10 秒，以及首次退出后设备可再次打开。该工具不启动 GUI，构建或自动测试也不会打开 `/dev/video0`；未执行的硬件和图像检查不得视为通过。

## GUI 手工探针

在 Wayland 图形会话的终端中运行：

```bash
cargo run -p true-strike-tools --features iced-probe --bin iced-probe
cargo run --bin true-strike
```

第一个命令验证最新值订阅、可靠一次性响应和独立阻塞执行；第二个命令启动阶段 1 最小应用窗口。这两个可重复运行的探针均属于阶段证据，不是正式业务实现。

## 阶段 1 质量门禁

从普通父 shell 执行推荐使用以下完整命令，以避免继承的动态库路径影响 Nix：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo test -p true-strike-application
env -u LD_LIBRARY_PATH nix develop --command cargo test -p true-strike-bin --lib --features test-support
env -u LD_LIBRARY_PATH nix develop --command cargo test -p true-strike-bin --features test-support --test application_workflow --test color_extraction_workflow --test edit_workflow --test edit_workflow_stage2 --test production_workflow --test shutdown_workflow
git diff --check
```

自动门禁显式列出 bin 的非 GUI targets，不执行 GUI 或 `gui_composition`。后者由用户运行 `cargo test -p true-strike-bin --test gui_composition --features test-support`；实施者只对 GUI targets 执行 check/build。
