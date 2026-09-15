# true-strike

`true-strike` 是 Rust 2024 workspace 中实现的视觉检查桌面应用。当前代码实现 v2.5 的分层边界：规范配置与不可变检查方案、Camera/Inspection Actor、Latest Frame Store、颜色与轮廓算子、编辑辅助、生产预览和 iced GUI。本文描述当前实现，不代表 v2.5 最终发布验收已经完成；GUI 与真实设备项目仍须按维护清单由用户执行。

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
python3 scripts/check_architecture.py
python3 scripts/check_docs.py
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
```

### 非 GUI 回归测试

以下核心 crate 测试彼此独立，可按需单独运行：

```bash
cargo test -p true-strike-domain
cargo test -p true-strike-vision
cargo test -p true-strike-inspection
cargo test -p true-strike-application
```

`true-strike-bin` 的非 GUI 集成测试应显式限定为以下六个 target，避免运行 `gui_composition`：

```bash
cargo test -p true-strike-bin --features test-support --test application_workflow --test color_extraction_workflow --test edit_workflow --test edit_workflow_stage2 --test production_workflow --test shutdown_workflow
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

## 工具

以下命令只校验已提交的轮廓样本清单或既有报告，不打开 GUI、摄像头或 held-out qualification 图像：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```

样本分组、调优纪律和报告维护见 [qualification 文档](docs/qualification/README.md)。摄像头探针、硬件验证和 iced 探针会访问设备或打开窗口，只能按 [GUI/设备手工清单](docs/plan/v2_5_refactor/execution/09_manual_gui_checklist.md)由用户执行；普通构建、检查和文档门禁不会执行它们。

## 验收清单维护

[验收覆盖矩阵](docs/acceptance/v1.md)说明覆盖意图，`tests/acceptance/v1_tests.tsv` 是测试关联的机器清单。测试增删或改名时必须同步清单并运行：

```bash
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
python3 scripts/verify_acceptance_index.py --self-test
```
