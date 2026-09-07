# 阶段 7：Workspace、适配器与工具隔离

## 1. 阶段目标

在模块依赖已单向化后，以 Cargo crate 强制主要边界，隔离 GUI、V4L、探针和 qualification 依赖，并收敛正式公共 API。

## 2. 已批准 workspace 结构

采用七个生产 crate 加一个非生产工具 crate：

| Crate | 逻辑内容 | 允许的直接依赖 |
| --- | --- | --- |
| `true-strike-domain` | `domain`、`execution_contracts` | 通用第三方库最小集 |
| `true-strike-vision` | `vision_shape`，不含 qualification | `true-strike-domain` |
| `true-strike-inspection` | `scheme_config`、`builtin_operators`、`inspection_plan`、`inspection_runtime` | domain、vision |
| `true-strike-application` | `application`、`runtime_components`、`config`（AppConfig 与 deadline policy） | domain、inspection |
| `true-strike-adapters` | `camera_v4l`、JPEG decode | domain、application 的 camera contracts |
| `true-strike-gui` | iced GUI | domain、application |
| `true-strike-bin` | bootstrap、main、logging、组合层 authoring/presentation adapters | application、adapters、inspection、gui |
| `true-strike-tools` | qualification、报告检查、camera/iced probes | 按工具显式依赖；不得被生产 crate 依赖 |

### 合并边界说明

- `execution_contracts` 与 `domain` 同 crate，但保持同级逻辑模块；模块依赖检查禁止 `domain` 反向依赖执行契约。
- 配置、内置算子、Plan 和 Runtime 同属 inspection crate；Cargo 负责阻止外层反向依赖，阶段 1 的模块检查继续约束其内部方向。
- application 与 runtime components 同 crate；camera contracts 必须位于 adapter 可依赖的稳定子模块，具体 V4L 实现不进入该 crate。
- 当前顶层 `src/config.rs` 在阶段 2 删除重复 Frame 宽高后，于本阶段迁入 `true-strike-application::config`；Frame limits 与 `ValidatedFrameLimits` 已归 domain，bootstrap 只构造并注入 application config。
- 不再为每个逻辑模块机械创建 crate。若上述合并导致纯配置/核心测试必须链接 GUI、V4L 或工具依赖，则视为设计失败并重规划，而不是继续增加 feature 掩盖。

## 3. 已批准依赖与工具决策

1. 生产 V4L 实现改名为 `V4lCameraFactory`；v2.5 保留明确 `#[deprecated]` 的 `NokhwaCameraFactory` 类型别名，仅用于源兼容，不再暗示 nokhwa 实现。
2. `nokhwa` 只属于 `true-strike-tools` 的 camera probe，可选 feature 为 `camera-probe`。
3. `v4l` 与外部 `image` JPEG feature 只属于 `true-strike-adapters`。
4. `iced`、`rfd` 只属于 GUI；tools 的 iced probe 使用自身可选依赖/feature。
5. `shape::qualification`、`qualification_runtime` 和 `sha2` 迁入 tools；生产 library 不再 `pub mod` 导出。
6. `base64`、`crc32fast` 留在 vision，因为正式 Shape codec/template 使用它们。
7. `runtime::run_blocking` 迁入生产 runtime component；latest-value/sample producer/reliable-request 等探针接口迁入 tools。
8. 工具 binary 使用 `required-features`；生产目标的 `cargo tree` 不得包含 `nokhwa`、`sha2` 或 qualification 专用依赖。

## 4. 工作单元

### WU7.1 建立 workspace 骨架并迁移 domain/vision

**执行顺序：** CP5 后首先执行。

**目标/结果：** 建立可逐步编译的 workspace，并先迁移无上层依赖的 crate。

**范围：**

- 根 `Cargo.toml` 改为 workspace 清单；
- 创建八个 package 目录和最小 manifest；
- 先迁移 `true-strike-domain`、`true-strike-vision`；
- 保持原模块 re-export 仅作为受控过渡，避免双份源码；
- 将共享第三方依赖放入 `[workspace.dependencies]`，各 crate 显式选择。

**相关文件：**

- 根 `Cargo.toml`、`Cargo.lock`；
- `src/domain/`、阶段 2 的 `execution_contracts/`；
- `src/shape/` 中生产算法；
- 计划新增的 crate manifests 与 `lib.rs`。

**排除：**

- 不复制类型或源码；
- 不迁移 qualification；
- 不通过 path hack 绕过 crate API。

**依赖：** CP5。

**验证命令：**

```bash
cargo check -p true-strike-domain --all-targets
cargo test -p true-strike-domain
cargo check -p true-strike-vision --all-targets
cargo test -p true-strike-vision
cargo tree -p true-strike-domain
cargo tree -p true-strike-vision
```

**验收条件：**

- domain/vision 可独立编译测试；
- 两者依赖树不含 iced、wgpu、rfd、v4l、nokhwa、qualification；
- vision 只依赖 domain crate；
- 无重复类型权威。

### WU7.2 迁移 inspection crate

**执行顺序：** WU7.1 后执行。

**目标/结果：** 配置、内置算子、Plan 和 Runtime 在 crate 内保持阶段 4 的单向模块规则。

**范围：**

- 迁移 `scheme_config`、`builtin_operators`、`inspection_plan`、`inspection_runtime`；
- 最小化公开模块，只公开跨 crate 必需的 config、descriptor、plan input、runtime port；
- 将具体算子实现和 Registry 构建细节默认私有；
- 迁移对应单元/集成测试。

**相关文件：** 阶段 4 形成的四个逻辑模块、原 `tests/config_*`、`tests/inspection_*`、`tests/production_workflow.rs` 的相关测试。

**排除：**

- 不恢复旧循环；
- 不通过公开内部 builder 让 tools 绕过边界；
- 不改变 Plan/Runtime 行为。

**依赖：** WU7.1。

**验证命令：**

```bash
cargo test -p true-strike-inspection scheme_config
cargo test -p true-strike-inspection inspection_plan
cargo test -p true-strike-inspection inspection_runtime
cargo tree -p true-strike-inspection
```

**验收条件：**

- inspection crate 只依赖 domain/vision 生产 crate；
- 纯配置和 inspection core 测试不链接 GUI、V4L 或 tools；
- 模块依赖检查继续阻止配置域反向依赖具体算子/runtime。

### WU7.3 迁移 application 与 runtime components

**执行顺序：** WU7.2 后执行。

**目标/结果：** 应用用例、状态和 runtime components 不依赖具体设备适配或 GUI。

**范围：**

- 迁移 App Controller、状态、snapshot、authoring/presentation ports；
- 迁移 camera contracts/actor、Frame Store、Scheme Manager 和生产 blocking executor；
- 收敛对外公开的 `ApplicationPort`、launcher contract 和 camera contracts；
- 迁移非 GUI 应用、编辑、生产、关机测试。

**相关文件：**

- 原 `src/app_controller/`、`src/camera/{actor,adapter,fake,message}.rs`、`src/frame_store.rs`、`src/scheme/manager.rs`；
- `src/runtime.rs::run_blocking`；
- `tests/application_workflow.rs`、`edit_workflow*`、`production_workflow.rs`、`shutdown_workflow.rs`。

**排除：**

- 不迁移 `camera/nokhwa_adapter.rs`；
- 不公开资源 shutdown handles 给 GUI；
- 不改变状态机或组件所有权。

**依赖：** WU7.2。

**验证命令：**

```bash
cargo test -p true-strike-application
cargo tree -p true-strike-application
```

**验收条件：**

- application crate 依赖树不含 GUI、v4l、nokhwa；
- camera fake 可独立测试；
- App Controller 仍唯一拥有状态和关机顺序。

### WU7.4 迁移 adapters、GUI 与 bin

**执行顺序：** WU7.3 后执行。

**目标/结果：** 具体 V4L、GUI 和 bootstrap 处于依赖图末端，任何下层 crate 均不反向依赖它们。

**范围：**

- 将 `camera/nokhwa_adapter.rs` 迁入 adapters 并改名为 V4L 语义；
- 配置 `v4l`、`image/jpeg` 最小 feature；
- 迁移 GUI，仅依赖 domain/application；
- 迁移 bootstrap、main、logging 和组合层 adapters 到 bin；
- 保留 `NokhwaCameraFactory` deprecated alias；
- 更新 fake/no-device 启动测试接缝。

**相关文件：**

- `src/camera/nokhwa_adapter.rs`；
- `src/gui.rs`、`src/gui/`、`src/gui_tests/`；
- `src/main.rs`、`src/logging.rs`、阶段 6 的 bootstrap；
- adapters/gui/bin manifests。

**排除：**

- 不把 V4L feature 下沉到 application；
- 不让 GUI 依赖 adapters/bin；
- 实施者不运行 GUI test target 或真实设备命令。

**依赖：** WU7.3。

**自动验证：**

```bash
cargo check -p true-strike-adapters --all-targets
cargo check -p true-strike-gui --all-targets --all-features
cargo build -p true-strike-bin --all-targets --all-features
cargo tree -p true-strike-gui
cargo tree -p true-strike-bin
```

**用户验证：** 联系用户运行 `true-strike-gui` 测试及 MG-01、MG-06、MG-08 至 MG-10。

**验收条件：**

- 生产 V4L 类型名准确，兼容别名明确弃用；
- GUI 依赖树不含 adapters/bin；
- application/domain/vision/inspection 不含 v4l；
- 唯一 bootstrap 位于 bin crate。

### WU7.5 迁移 qualification 与探针工具

**执行顺序：** WU7.4 后执行。

**目标/结果：** 非生产工具不扩大正式依赖或公开 API。

**范围：**

- 迁移 `shape::qualification`、`qualification_runtime`、shape report check；
- 迁移 camera probe、iced Tokio probe、camera stage verification 和 color qualification；
- 拆分 `src/runtime.rs`，只保留生产 blocking executor；
- 为工具 binary 设置 `required-features`；
- 更新工具调用命令和报告文档引用。

**相关文件：**

- `src/shape/{qualification.rs,qualification_runtime.rs}`；
- `src/runtime.rs`；
- `examples/*.rs`；
- tools manifest；
- qualification 文档。

**依赖：** WU7.4。

**验证命令：**

```bash
cargo check -p true-strike-tools --all-targets --all-features
cargo tree -p true-strike-bin | tee /tmp/true-strike-bin.tree
! grep -E '(^| )nokhwa |(^| )sha2 ' /tmp/true-strike-bin.tree
cargo tree -p true-strike-domain
cargo tree -p true-strike-vision
```

不运行会打开摄像头或 GUI 的工具；相应命令交用户执行。

**验收条件：**

- 生产 crate 不再公开 qualification/probe API；
- `nokhwa`、`sha2` 仅存在于 tools 依赖树；
- `base64`、`crc32fast` 仍支持正式 Shape codec；
- tools 只通过正式公开边界访问生产实现。

## 5. Workspace 总门禁

实施者执行：

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --workspace --all-targets --all-features
cargo test -p true-strike-domain
cargo test -p true-strike-vision
cargo test -p true-strike-inspection
cargo test -p true-strike-application
cargo check -p true-strike-adapters --all-targets
cargo check -p true-strike-gui --all-targets --all-features
cargo check -p true-strike-bin --all-targets --all-features
cargo check -p true-strike-tools --all-targets --all-features
git diff --check
```

用户执行 GUI test target 和真实设备/窗口相关工具。未经用户回执，不得宣告阶段完成。

## 6. Reviewer 检查点 CP6

**时机：** WU7.5 后。

**审查接口：** 所有 manifests、公开 API、crate 依赖图、feature、V4L/GUI/tools 隔离和 bootstrap。

**主要风险：** 通过 feature 隐藏循环、复制类型、工具迫使生产 API 扩大、GUI/V4L 下沉、production cargo tree 仍含 nokhwa/qualification。

**通过条件：** Cargo 阻止主要逆向依赖；模块检查补足合并 crate 内规则；生产和工具依赖树满足目标。
