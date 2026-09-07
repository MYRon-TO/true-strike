# 阶段 6：GUI、生命周期与生产组合根解耦

## 1. 阶段目标

建立唯一生产 `bootstrap`，删除 `lifecycle → gui → lifecycle` 循环；GUI 只通过注入的应用启动工厂和应用端口获得能力。

## 2. 已批准架构决策

1. `main.rs` 只负责读取/验证固定配置、初始化日志并调用 `bootstrap`。
2. `bootstrap` 是唯一生产组件组合根，负责 V4L adapter、内置 registry、Scheme Manager、Frame Store、Inspection Runtime、App Controller、authoring/presentation adapters 和 GUI 的连接。
3. `application` 定义 GUI 可见的 `ApplicationPort` 与 `ApplicationLauncher`/等价启动接口。
4. `ApplicationPort` 只暴露应用命令、只读 snapshot/watch、预览读取和 completion guard；不暴露 Camera/Inspection/Scheme Manager 控制句柄或 executable registry。
5. GUI 的 `Message::Start` 可保留延迟启动行为，但只能调用注入 launcher，不能导入生产 bootstrap/lifecycle。
6. App Controller 继续唯一拥有 `ApplicationLifecycle`、`AppState` 和优雅关机顺序。

## 3. 工作单元

### WU6.1 定义稳定应用端口与启动接口

**执行顺序：** CP4 后首先执行。

**目标/结果：** GUI 可在不知道生产组件图的情况下启动并消费应用。

**范围：**

- 将 `StartedApplication` 收敛为稳定 `ApplicationPort`；
- 定义可注入的 launcher/factory，返回 port 和 completion guard；
- 只保留 GUI 实际需要的 client、snapshot/watch、frame reader、catalog 和运行完成能力；
- 将具体 runtime/join 监督细节隐藏在 application/runtime 边界；
- 为 fake launcher 提供测试接缝。

**相关文件/符号：**

- `src/lifecycle.rs::{StartedApplication, ApplicationRuntime, start_application_with_camera_factory}`；
- `src/app_controller/actor/client.rs`；
- `src/app_controller/snapshot.rs`；
- `src/frame_store.rs`；
- `src/gui.rs::GuiRuntime`。

**排除：**

- 不改变 controller command 或 snapshot 语义；
- 不向 GUI 暴露 shutdown 子组件；
- 不改变延迟启动时机。

**依赖：** CP4。

**验证命令：**

```bash
cargo test --lib lifecycle
cargo test --lib app_controller::actor::tests::startup
cargo test --test application_workflow --test shutdown_workflow
cargo check --all-targets
```

**验收条件：**

- 应用端口不包含 Camera/Inspection/Scheme Manager 的管理句柄；
- fake launcher 可返回完整端口且不创建真实设备；
- 应用状态和关机回执保持不变。

### WU6.2 建立唯一 bootstrap

**执行顺序：** WU6.1 后执行。

**目标/结果：** 所有生产组件装配从 lifecycle/GUI 移至单一组合根。

**范围：**

- 新增 `bootstrap` 模块并迁移 `start_application_with_camera_factory_inner` 的组件装配；
- 组合 V4L factory、validated config/policy、内置 registry/catalog/projector、Scheme Manager、Frame Store、Inspection Actor/Worker 和 Controller；
- 组合阶段 5 的 authoring/presentation adapters；
- `main.rs` 只调用 bootstrap；
- 保留可注入 fake camera/application factory 的非生产入口。

**相关文件/符号：**

- `src/main.rs`；
- `src/lifecycle.rs::{start_application, start_application_with_camera_factory, start_application_with_camera_factory_inner}`；
- `src/camera/nokhwa_adapter.rs::NokhwaCameraFactory`；
- `src/scheme/registry.rs::OperatorRegistry::formal` 的迁移后等价物；
- `src/scheme/manager.rs`、`src/frame_store.rs`、`src/inspection/actor.rs`、`src/app_controller/actor.rs`；
- 计划新增 `src/bootstrap/`。

**排除：**

- 本 WU 不重命名 V4L adapter 或拆 workspace；
- 不将 bootstrap API 暴露给下层模块；
- 不改变资源创建和失败清理顺序。

**依赖：** WU6.1。

**验证命令：**

```bash
cargo test --lib lifecycle
cargo test --lib app_controller::actor::tests::startup
cargo test --test application_workflow --test shutdown_workflow
cargo build --bin true-strike
```

**验收条件：**

- 生产组件图只有一个创建入口；
- 下层模块不导入 bootstrap；
- fake camera 启动不枚举、不打开真实设备；
- 启动失败和清理行为与基线一致。

### WU6.3 GUI 改为依赖注入启动

**执行顺序：** WU6.2 后执行。

**目标/结果：** 删除 GUI 对 lifecycle/bootstrap 的反向依赖。

**范围：**

- `gui::run` 接收 launcher 或已启动 application port；
- `Shell` 保存注入能力，不再以 `Default` 创建生产运行时；
- `Message::Start` 调用注入 launcher；
- 删除 `gui/update/update_session.rs` 对 `crate::lifecycle::start_application()` 的调用；
- 增加 fake launcher 的 GUI 边界测试，证明不加载真实 V4L adapter 即可启动；
- 保持启动中、失败、重试、关闭窗口和退出状态转换。

**相关文件/符号：**

- `src/gui.rs::{run, Shell, GuiRuntime}`；
- `src/gui/update/update_session.rs`；
- `src/gui/shutdown.rs`；
- `src/lifecycle.rs`；
- `src/gui_tests/`、`src/gui/update_tests/`。

**排除：**

- GUI 不创建 registry、Camera、Inspection、Scheme Manager 或 Frame Store；
- 不改布局、文案和交互设计；
- 实施者不运行 GUI 测试。

**依赖：** WU6.2。

**自动验证：**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --all-targets --all-features
python3 scripts/check_architecture.py
```

**用户测试：** 联系用户执行：

```bash
cargo test -p true-strike-gui --all-targets --all-features
```

并按 `09_manual_gui_checklist.md` 执行 MG-01、MG-06、MG-07。

**验收条件：**

- GUI 生产代码无 lifecycle/bootstrap/V4L adapter import；
- fake launcher 测试证明 GUI 边界不创建真实设备；
- 用户确认启动、关闭和错误展示行为无回归。

### WU6.4 关机所有权与组合回归

**执行顺序：** WU6.3 后执行。

**目标/结果：** 组合方向调整后，App Controller 仍是唯一优雅关机所有者。

**范围：**

- 保持 `run_shutdown` 的既有顺序；
- 明确 application completion guard 的 join/drop 语义；
- 验证并发 shutdown waiters、活动 camera、活动 inspection、startup race 和最终 `Terminated`；
- iced 只在 `ShutdownCompleted` 后退出。

**相关文件/符号：**

- `src/app_controller/actor/shutdown.rs::run_shutdown`；
- `src/app_controller/actor_tests/shutdown.rs`；
- `src/gui/shutdown.rs`；
- `src/gui/update/update_session.rs`；
- `tests/shutdown_workflow.rs`。

**排除：** 不改变关机顺序、deadline、abort 策略或资源所有权。

**依赖：** WU6.3。

**实施者验证：**

```bash
cargo test --lib app_controller::actor::tests::shutdown
cargo test --test shutdown_workflow
cargo build --all-targets --all-features
```

**用户验证：** MG-06、MG-07、MG-10。

**验收条件：**

- Controller 独占关机编排；
- GUI 只发出 shutdown 请求并等待 completion；
- 最终资源释放和状态顺序经自动测试与用户测试确认。

## 4. 阶段静态依赖要求

```text
gui_iced   -> domain + application
gui_iced   -/-> bootstrap, lifecycle implementation, adapters, builtin_operators
bootstrap  -> application + runtime_components + adapters + builtin_operators + gui_iced
下层模块    -/-> bootstrap
```

## 5. Reviewer 检查点 CP5

**时机：** WU6.4 后、workspace 拆分前。

**审查接口：** launcher、ApplicationPort、bootstrap 组件图、GUI 启动、completion guard、Controller shutdown。

**主要风险：** GUI 仍能控制下层资源、出现第二组合根、Drop 隐式 abort 改变关机语义、fake 测试仍链接或构造真实 adapter。

**通过条件：** 循环消失、唯一组合根成立、用户 GUI/关机回执完成、所有自动化非 GUI回归通过。
