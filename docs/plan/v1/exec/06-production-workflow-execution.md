# 阶段 6 执行计划：App Controller 与生产模式闭环

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/06-production-workflow.md`。阶段目标是实现 Scheme Manager 读取边界、App Controller、应用启动、Home/ProductionMode、应用命令串行处理、检查事件过滤、AppViewSnapshot 和最小生产 iced GUI，形成“启动 → Home → 选择配置 → ProductionMode → 生产检查 → 结果展示 → Home”的完整闭环。

阶段完成后，App Controller 必须是 `ApplicationLifecycle`、`AppState` 和模式资源的唯一领域所有者。生产检查必须固定命令处理时的当前 `ModeSessionId`、生产 Plan 和 Latest Frame。GUI 只能发送命令、读取最新快照和最新预览帧，不得直接访问 Camera Actor、Inspection Actor 或 Inspection Core。

本阶段不得实现 EditMode、DraftMutation、配置保存、配置热重载、自动检查、历史结果、多摄像头、摄像头恢复或阶段 8 的完整优雅关机协调。ApplicationLifecycle 类型必须完整表达 `Starting`、`Running`、`ShuttingDown`、`Terminated`，但本阶段只实现并验收 `Starting → Running`；不得伪造 `Terminated` 或宣称窗口关闭已满足优雅关机规约。

GUI 和真实摄像头相关测试不得由 Worker 自动执行。涉及窗口、文件对话框、预览、按钮交互、结果视觉展示或目标摄像头时，Worker 必须停止并由主智能体联系用户手工测试。自动化测试只使用替身、临时文件和内存数据，不启动 GUI，不访问 `/dev/video0`。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Scope.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/06-production-workflow.md`
- `docs/plan/v1/exec/03-inspection-core-verification.md`
- `docs/plan/v1/exec/04-worker-and-actor-verification.md`
- `docs/plan/v1/exec/05-camera-and-frame-store-verification.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约或阶段计划原文。

## 3. 当前输入与已批准决策

### 3.1 已有交付物

- `src/scheme/codec.rs` 已提供严格、完整的内存 JSON Decode。
- `src/scheme/validation.rs` 已提供确定性完整校验和稳定 `ConfigInvalid`。
- `src/scheme/plan.rs` 已提供完整校验后的不可变 `InspectionPlan` 构建。
- `src/scheme/registry.rs` 已提供不可变固定 `OperatorRegistry::formal()`。
- `src/scheme/error.rs` 已提供 `ConfigLoadPhase::{Open, Read, Decode}` 和结构化配置错误。
- `src/inspection/actor.rs` 已提供可靠检查申请、会话取消、领域事件和最新值投影，但正式组合所需 spawn 边界当前仍为 crate 内可见。
- `src/camera/actor.rs` 已提供 Camera Actor 启动、停止、投影和受监管任务。
- `src/camera/nokhwa_adapter.rs` 已提供固定 `/dev/video0`、Video4Linux、MJPEG `1280 × 720 @ 30 fps` 的生产工厂。
- `src/frame_store.rs` 已提供唯一 Writer、可克隆 Reader 和最多持有一个 Frame 的 `PreviewFrameSlot`。
- `src/domain/id.rs` 已提供不复用的 `ModeSessionIdGenerator` 和 `CommandSeqGenerator`。
- `src/gui.rs`、`src/lifecycle.rs` 和 `src/app_controller.rs` 当前是阶段 1 占位边界，可以按本计划拆为子模块。

### 3.2 模块边界

- `src/scheme/manager.rs`：文件读取、Decode、完整校验和生产 Plan 构建；不持有 AppState、路径缓存、配置缓存或 Plan 缓存。
- `src/app_controller/message.rs`：阶段 6 应用命令、可靠响应和业务拒绝纯值。
- `src/app_controller/state.rs`：ApplicationLifecycle、Home、ProductionMode 和模式资源。
- `src/app_controller/snapshot.rs`：AppViewSnapshot、Screen、CameraStatus、InspectionStatus、CommandStatus 及纯组合函数。
- `src/app_controller/actor.rs`：命令队列、当前命令、InspectionEvent 处理、组件投影观察、状态提交和快照发布。
- `src/app_controller.rs`：子模块导出，不承载 GUI 或文件系统实现。
- `src/lifecycle.rs`：阶段 6 正式组件组合、启动任务和受监管运行资源；不实现阶段 8 关机状态机。
- `src/gui.rs`：iced 本地交互状态、文件对话框、命令 Task、快照替换、预览槽和纯展示。

### 3.3 Scheme Manager 决策

- 新增 `SchemeManager`，构造时只取得不可变 `Arc<OperatorRegistry>`，不得保存当前路径、当前配置或当前 Plan。
- `load_for_production(path)` 在独立阻塞执行环境中依次执行 `File::open`、`read_to_end`、严格 `decode`、`validate_config` 和 `build_inspection_plan`。
- Open、Read、Decode 分别映射为稳定 `ConfigLoadFailed { config_path, phase, diagnostic }`。形成内存配置后的首个静态错误原样返回 `ConfigInvalid`。
- 完整校验成功后，Plan 构建返回错误表示内部契约破坏，直接 panic；不得降级为 ConfigInvalid、空 Plan 或回退方案。
- 成功结果一次性返回拥有所有权的配置和 `Arc<InspectionPlan>`。不设置超时、重试、缓存、进度或文件监视。
- 阻塞任务 panic、线程创建失败或响应通道异常关闭均为基础设施致命错误，不转换为配置业务错误。

### 3.4 App Controller 通信与执行模型

- App Controller 使用 Tokio 异步任务作为唯一串行状态所有者。应用命令、Scheme Manager 完成消息、InspectionEvent 和组件投影变化在该所有者中裁决。
- GUI 使用可克隆 `AppControllerClient` 提交命令；每个命令携带独立 oneshot 响应。命令入口使用固定容量的有界 FIFO 通道，不使用 watch 传递命令结果。
- App Controller 一次只执行一个前台命令。Scheme Manager 操作未完成时，后续应用命令只排队，不得开始处理；此时仍必须处理 InspectionEvent、组件投影变化和快照发布。
- 不通过在 App Controller 循环内同步读文件或直接等待阻塞调用实现 Scheme Manager。阻塞工作完成后以可靠内部消息返回当前命令；内部消息必须关联当前命令世代，身份不一致直接 panic。
- `command_seq` 只在命令开始处理时生成。先发布 `Executing(command_seq, operation)`；成功或业务失败时先提交领域变化，再发布 `Idle`，最后完成可靠响应。
- AppViewSnapshot 使用 Tokio `watch` 或等价替换式最新值通道。命令响应、InspectionEvent 和预览 Frame 不进入该通道。
- App Controller 不缓存 active inspection_id，不以 InspectionActorProjection 推断 Actor 是否接受检查，也不根据投影决定是否发送 ReturnHome 取消。

### 3.5 状态与快照决策

- `ApplicationLifecycle` 完整定义四个规约变体；阶段 6 启动期间为 `Starting`，Camera Actor 返回 `CameraCapturing` 后在同一逻辑提交边界建立 Home 和 `Running`。
- `AppState` 本阶段只实例化 `Home` 与 `ProductionMode`。ProductionMode 持有新 ModeSessionId、路径、已加载配置、`Arc<InspectionPlan>` 和可选 `Arc<InspectionPresentation>` 或等价不可变共享值。
- Home 不持有候选路径、配置、Plan、Presentation 或 ModeSessionId。
- `Screen` 本阶段实现 `Unavailable`、`Home`、`Production`。Edit 投影留待阶段 7，不以空 Edit 状态预留。
- AppViewSnapshot 必须是拥有所有权的不可变值，不借用 AppState。ProductionScreenSnapshot 只复制或共享只读展示所需值，不暴露可变配置或 Plan。
- `camera_status` 由生命周期和 Camera Actor 投影纯组合；`inspection_status` 严格按 Messages 9.3 的四条规则组合。
- Actor 非 Idle 且当前 Home，或 metadata 会话与当前 ProductionMode 不匹配时，快照使用 `BusyWithPreviousSession` 并保留实际 Running/Cancelling 信息。
- 只有通过生命周期、业务模式和 ModeSessionId 过滤的 Completed/Failed 才替换 Presentation；TimedOut 不替换已有 Presentation。

### 3.6 启动与组件所有权决策

- iced 启动后通过异步 Task 建立阶段 6 运行组件，避免在 Tokio runtime 建立前调用 `tokio::spawn`。
- 正式组合固定创建并连接：`OperatorRegistry::formal()`、Latest Frame Store、Inspection Worker/Actor、Camera Actor、Scheme Manager 和 App Controller。
- GUI 只能取得 AppControllerClient、AppViewSnapshot receiver 和 LatestFrameReader。GUI 不取得 CameraActorClient、InspectionActorClient、Store Writer、Worker 或 Actor 驱动句柄。
- 组件受监管句柄由阶段 6 运行资源所有者保存，不得 detach 后只记录 panic。为正式组合公开 Inspection 子系统构造边界时，只公开 App Controller 和阶段 8 关闭所需能力，不公开 Worker 任务提交或 Actor 内部邮箱。
- 启动成功等待 Camera Actor 的可靠 `CameraCapturing` 响应，不等待首帧。首帧前 Store 为空、预览为空，生产检查返回 NoFrame。
- 阶段 6 不实现关闭协调。GUI 窗口退出不得被记录为优雅关机通过；阶段 8 将接管严格关闭顺序。

### 3.7 iced GUI 决策

- Home 使用异步原生文件对话框。增加固定版本 `rfd = "=0.15.4"`，关闭默认 feature，只启用 Wayland 目标所需的 `xdg-portal` 和 `tokio` feature；不得引入 GTK/X11 回退或同步阻塞对话框。
- iced 保留现有 `tokio`、`wgpu`、`wayland` feature，并增加正式 RGB 预览所需的 `image` feature；不得在 GUI 中引入第二套图像解码或 Camera SDK。
- 文件对话框打开状态、取消结果、候选路径、一次性提示和命令在途状态只存在于 GUI 本地。用户取消选择不发送应用命令。
- GUI 以固定刷新节奏读取 LatestFrameReader，并通过 `PreviewFrameSlot` 最多持有一个 Frame 引用。frame_id 未变化时复用 iced 图像 handle；变化时从规范 RGB8 创建新的展示 handle；Store 为空时清除本地预览。
- GUI 本地快照使用替换语义，不积压 AppViewSnapshot。GUI 只在单次 `view` 调用中借用本地快照。
- 命令 Task 必须等待可靠响应后更新一次性提示。`command_status` 只展示当前操作，不作为成功、失败或完成依据。
- Production 页面展示 scheme_id、revision、name、Camera/Inspection/Command 状态、实时预览、生产检查按钮、Return Home 按钮，以及最近 Presentation 的 Pass/Fail、测量、执行错误和关联检查 Frame。

### 3.8 自动测试边界

- Scheme Manager 测试使用 tempfile 和严格 JSON 固定样例，不访问真实用户文件。
- App Controller 测试使用可控 Scheme Manager、LatestFrameReader、Inspection client/真实测试 Actor、手动投影和显式处理屏障。
- 竞争测试按 App Controller 实际处理顺序注入，不依赖真实 sleep、GUI 刷新概率或线程调度碰运气。
- 资源测试使用 Arc/Weak/strong_count 或测试探针，不向生产领域类型增加析构副作用。
- GUI 自动测试只覆盖无窗口纯函数，例如状态文本映射、按钮可用性和 RGB8 到 iced handle 输入准备；不得启动窗口、文件对话框、Wayland compositor 或 `/dev/video0`。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：实现 Scheme Manager 生产读取边界

**目标**

建立无状态、无超时、在独立执行环境中完成 Open → Read → Decode → Validate → Build 的生产配置读取能力。

**文件范围**

- `src/scheme/manager.rs`
- `src/scheme.rs`
- `src/runtime.rs`，仅限阻塞任务基础设施确需的最小调整
- 对应 Scheme Manager 单元测试

**实现要求**

1. 实现只持有不可变 Registry 的 SchemeManager。
2. 分离 File::open 与 read_to_end，使 Open 和 Read 能稳定映射到不同 ConfigLoadPhase。
3. Decode 只调用既有严格 codec；不得接受 BOM、未知字段、重复字段或尾随内容。
4. Decode 成功后调用既有完整校验，返回首个 ConfigInvalid。
5. 校验成功后构建完整 Plan；任何构建错误直接 panic。
6. 成功返回拥有所有权的路径值、配置和 Arc<InspectionPlan>，或由调用方保留输入路径并取得配置/Plan；不得返回借用。
7. 阻塞执行不得占用 Tokio worker。不得设置 deadline、retry、cache 或 watch 文件。
8. 测试覆盖有效配置、Open 失败、Read 失败、Decode 失败、首个 ConfigInvalid、空执行方案成功，以及校验后构建不变量路径。
9. 证明 SchemeManager 调用结束后不持有路径、配置或 Plan。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::manager
cargo test --lib scheme::codec
cargo test --lib scheme::validation
cargo test --lib scheme::plan
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 三种 load phase 稳定可区分；
- 配置业务失败不产生部分 Plan；
- 完整校验后的构建失败保持 fatal；
- Scheme Manager 无业务状态和缓存。

### 步骤 2：定义应用状态、命令协议和 AppViewSnapshot 纯值

**目标**

建立 App Controller 后续状态机依赖的封闭纯值类型和无副作用投影组合。

**文件范围**

- `src/app_controller.rs`，允许替换为子模块入口
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/lib.rs`，仅限模块导出调整
- 对应纯值和组合单元测试

**实现要求**

1. 定义 ApplicationLifecycle 四个变体，以及本阶段 Home/ProductionMode 状态。
2. ProductionMode 完整持有 ModeSessionId、PathBuf、InspectionSchemeConfig、Arc<InspectionPlan> 和可选不可变 Presentation。
3. 定义阶段 6 三个前台命令：EnterProductionMode(path)、StartProductionInspection、ReturnHome；不要实现阶段 7 命令或阶段 8 Shutdown 行为。
4. 为每个命令定义一次性成功/业务失败响应；InvalidMode 必须携带命令、实际模式和期望模式，NoFrame 与 Busy(active_metadata) 保持稳定可区分。
5. 定义 ForegroundOperation、CommandStatus、Screen、ProductionScreenSnapshot、CameraStatus、InspectionStatus、PreviousSessionActivity 和 AppViewSnapshot。
6. 实现从生命周期、AppState、CameraActorProjection、InspectionActorProjection 和 CommandStatus 纯组合快照的函数。
7. Screen 与 lifecycle/AppState 严格一致；非 Running 必须为 Unavailable，command_status 为 Idle，inspection_status 为 Unavailable。
8. 快照不包含命令响应句柄、Plan、完整 loaded_config、Latest Frame、Store 能力、Actor client 或内部可变借用。
9. 测试覆盖完整组合矩阵、BusyWithPreviousSession、Starting 的 CameraStatus、快照克隆后独立存活和 Production 展示字段。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::message
cargo test --lib app_controller::state
cargo test --lib app_controller::snapshot
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 状态所有权类型不进入 GUI；
- 可靠响应与最新值快照类型分离；
- 投影组合无副作用且覆盖规约矩阵；
- 快照不借用 AppState。

### 步骤 3：实现 App Controller 串行驱动、启动边界和命令状态

**目标**

建立唯一状态所有者、有界命令队列、可靠响应、Starting → Running 启动边界和替换式快照发布。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/camera/actor.rs`，仅限 App Controller 组合所需公共边界调整
- 对应 App Controller 驱动测试

**实现要求**

1. 实现可克隆 AppControllerClient、固定容量命令邮箱、oneshot 响应和受监管 driver handle。
2. App Controller 初始 lifecycle 为 Starting、无有效 AppState，并立即发布 Unavailable 快照。
3. 通过可靠 CameraActorClient.start 等待 CameraCapturing；成功后在同一逻辑边界建立 Home 与 Running，再发布 Home 快照并完成启动确认。
4. 启动完成不读取 Store、不等待首帧。初始化失败、Camera 响应异常、driver panic 或内部通道失效直接 panic。
5. 每条 Running 前台命令开始时生成唯一 command_seq 并先发布 Executing。
6. 当前命令未完成时，后续命令只保留在 FIFO 队列；不得改变 command_status 或越过当前命令。
7. 驱动等待内部完成消息期间仍能处理 InspectionEvent 和组件投影更新；本步骤可以先建立分派骨架，业务处理在后续步骤补齐。
8. 命令结束时先完成领域提交，再发布 Idle，最后完成一次可靠响应。响应请求方意外消失按内部协议错误处理。
9. 测试覆盖 Starting 快照、CameraCapturing 后原子 Running/Home、不等待首帧、命令 FIFO、Executing/Idle/响应顺序、command_seq 递增和溢出 panic。
10. 不实现 Shutdown、Camera stop 或组件关闭流程。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::startup
cargo test --lib app_controller::actor::tests::commands
cargo test --lib app_controller::snapshot
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- App Controller 是 lifecycle/AppState 唯一状态所有者；
- CameraCapturing 是 Running/Home 的前置条件；
- 命令结果可靠且命令不越序；
- 首帧不属于启动完成条件。

### 步骤 4：实现 EnterProductionMode 及异步等待期间事件处理

**目标**

实现 Home 中状态外准备、配置错误映射、ProductionMode 原子提交，并证明 Scheme Manager 等待不阻塞 App Controller 处理领域事件。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/scheme/manager.rs`，仅限 App Controller 调用接口调整
- 对应状态和并发测试

**实现要求**

1. EnterProductionMode 先按 lifecycle，再按 AppState 守卫；非 Home 返回 InvalidMode 且不读取文件。
2. Home 中把路径交给 Scheme Manager 独立执行，准备期间保持 Home，command_status 保持同一 Executing。
3. Scheme Manager 工作期间后续命令保持排队，但 InspectionEvent 和 Actor projection 仍可被处理并发布快照。
4. ConfigLoadFailed 或 ConfigInvalid 时释放全部临时资源，保持 Home，发布 Idle 后完成失败响应。
5. 成功后才生成新 ModeSessionId，并一次性提交路径、配置、Plan 和空 Presentation 的 ProductionMode。
6. 从已提交状态生成 Production 快照，发布 Idle，最后响应 EnteredProductionMode(mode_session_id)。
7. 生产模式期间不保存 Scheme Manager、文件句柄或重读能力，不自动重新读取配置。
8. 内部完成消息必须关联当前命令；重复、过期或无当前命令的完成消息直接 panic。
9. 测试覆盖有效文件、每种 load phase、每类 ConfigInvalid、构建 fatal、InvalidMode 无副作用、准备期间仍为 Home、事件可处理、后续 ReturnHome 不越过和失败资源释放。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::enter_production
cargo test --lib app_controller::actor::tests::scheme_wait
cargo test --lib scheme::manager
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 模式进入全有或全无；
- Scheme Manager 等待不阻塞异步运行时或事件处理；
- 后续命令不得越过当前命令；
- ProductionMode 持有唯一已提交生产资源。

### 步骤 5：实现生产检查、InspectionEvent 过滤和 ReturnHome

**目标**

完成生产模式业务闭环及旧会话隔离。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/inspection/actor.rs`、`src/inspection/mod.rs`，仅限正式组合所需稳定公共 client/spawn 边界
- 对应 App Controller 状态、事件和资源测试

**实现要求**

1. StartProductionInspection 严格按“lifecycle → ProductionMode → 固定 ModeSessionId → clone Plan → Store latest → SubmitInspection”的顺序处理。
2. 无帧返回 NoFrame，且不联系 Inspection Actor。Actor 返回 Busy 时携带 active_metadata；Accepted 时返回同一 metadata。
3. App Controller 不缓存 Accepted inspection_id，不创建第二份 Running 状态，不清除旧 Presentation。
4. Completed/Failed 从 presentation.metadata 取得 ModeSessionId；TimedOut 从 metadata 取得。
5. 只有 Running、当前为 ProductionMode 且会话匹配的 Completed/Failed 才原子替换 Presentation 并发布新快照。TimedOut 不替换 Presentation。
6. Home、非 Running 或会话不匹配事件整体丢弃，不更新提示、状态或资源。
7. ReturnHome 在 Home 中幂等成功，不发送取消。
8. ProductionMode 中先记录被关闭 ModeSessionId，再提交 Home 并释放配置、Plan、Presentation，随后无条件发送 CancelInspectionForSession；不查询 projection，不等待取消完成。
9. Home 提交后到达的旧事件被过滤。旧任务未终止时，Home 或新会话组合为 BusyWithPreviousSession。
10. 测试覆盖 InvalidMode 顺序、NoFrame、Accepted、Busy、固定旧 Frame/Plan、配置文件后续变化、Completed/Failed/TimedOut、事件与 ReturnHome 两种处理顺序、Home 幂等、新会话 Busy 和迟到旧取消不污染新任务。
11. 使用 Arc/Weak 或等价证据验证 Busy、NoFrame、事件过滤和 ReturnHome 释放各自应释放的引用，不使 Actor 已固定资源失效。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::inspection
cargo test --lib app_controller::actor::tests::events
cargo test --lib app_controller::actor::tests::return_home
cargo test --lib inspection::actor
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 检查固定命令处理边界上的 Frame 和 Plan；
- 事件过滤只更新当前会话；
- ReturnHome 不等待取消且先释放模式资源；
- 旧任务占用显示为 BusyWithPreviousSession。

### 步骤 6：实现正式启动组合和阶段 6 自动化集成测试

**目标**

连接固定 Registry、Store、Worker/Inspection Actor、Camera Actor、Scheme Manager 和 App Controller，并用 FakeCamera/临时配置验证无 GUI 闭环。

**文件范围**

- `src/lifecycle.rs`
- `src/app_controller/` 中正式构造接口
- `src/inspection/actor.rs`、`src/inspection/worker.rs`，仅限受监管正式构造与所有权调整
- `src/camera/actor.rs`，仅限受监管正式构造与所有权调整
- `src/lib.rs`
- `tests/production_workflow.rs`
- `tests/support/`，仅限阶段 6 通用替身和配置样例
- 仅限修复集成测试暴露问题所需的阶段 6 源码

**实现要求**

1. 实现异步 `start_application` 或等价正式启动入口，固定创建完整组件图。
2. GUI 侧启动结果只暴露 AppControllerClient、snapshot receiver、LatestFrameReader 和必须由 GUI 生命周期持有的封闭运行句柄。
3. Store Writer 只移交 Camera Actor；Reader 分别 clone 给 App Controller 和 GUI。
4. Inspection events receiver 只移交 App Controller；GUI 不取得事件通道。
5. 受监管句柄必须保留，Actor/Worker/Camera driver 不得 detach。阶段 8 关闭所需资源可以封装保留，但本步骤不得实现关闭状态机。
6. 自动集成测试使用可控 CameraDeviceFactory 或等价 FakeCamera，不访问 nokhwa 设备。
7. 覆盖启动 → Home → 首帧前 NoFrame → 发布帧 → EnterProductionMode → Accepted → 结果 → ReturnHome。
8. 覆盖新帧不改变已接受任务、配置文件变化不改变 Production Plan、旧事件不恢复结果、旧任务取消期间新会话检查 Busy。
9. 每个测试显式停止/释放测试组件，避免泄漏线程；测试清理不是生产优雅关机实现或验收证据。
10. 不启动 iced，不打开文件对话框，不访问 `/dev/video0`。

**验证**

```bash
cargo fmt --check
cargo test --test production_workflow
cargo test --lib app_controller
cargo test --lib inspection::actor
cargo test --lib camera::actor
cargo clippy --all-targets --all-features -- -D warnings
```

如果集成测试因不扩大生产公开 API 而放在 crate 内，Worker 必须报告等价测试位置、命令和理由。

**完成条件**

- 正式组件依赖方向符合 Architecture；
- GUI 暴露面不含 Actor/Core/Store Writer；
- 无 GUI、无真实摄像头条件下完整生产闭环通过；
- 所有后台组件保持受监管。

### 步骤 7：实现 Home/Production iced GUI 和预览

**目标**

实现仅依赖 App Controller、快照和 LatestFrameReader 的生产 GUI，不在本步骤执行窗口或摄像头测试。

**文件范围**

- `Cargo.toml`
- `Cargo.lock`
- `src/gui.rs`，允许拆为 `src/gui/` 子模块
- `src/lifecycle.rs`，仅限 iced 启动接入
- `src/main.rs`，仅限正式入口接入
- 对应无窗口 GUI 纯逻辑测试

**实现要求**

1. 按第 3.7 节增加固定 rfd 依赖和 iced image feature，不调整其他依赖或启用 X11/GTK。
2. iced 启动后以 Task 异步执行正式应用启动；Starting 时展示不可操作界面。
3. Home 提供异步文件选择、候选路径显示和 Enter Production 操作。对话框状态和候选路径只保留在 GUI 本地。
4. Production 页面展示 scheme_id、revision、name、Camera/Inspection/Command 状态，并提供 Start Production Inspection 和 Return Home。
5. 命令按钮通过 AppControllerClient 发送请求并等待可靠响应；结果更新 GUI 本地一次性提示。不得用 command_status 判断命令完成。
6. 以固定刷新节奏替换本地最新 snapshot 和 PreviewFrameSlot；不积压快照或 Frame。
7. 将规范 RGB8 转为 iced image handle，不修改 Frame，不保留第二个 Frame 历史引用。
8. 展示实时预览和 Presentation 关联检查 Frame。Pass、Fail、NoFrame、Busy、ConfigLoadFailed、ConfigInvalid 和执行错误必须可区分。
9. ReturnHome 成功后清除 GUI 本地候选路径、生产一次性提示、Presentation 展示派生缓存和不再适用的预览展示状态；Store 实时预览可以在 Home 继续显示或按界面设计隐藏，但不得形成历史。
10. GUI 不 import CameraActorClient、InspectionActorClient、Inspection Core、Scheme Manager 或 Store Writer。
11. 自动测试只覆盖纯状态映射、按钮可用性、错误文案分类和 RGB8 展示输入准备；不得调用 `gui::run` 或 rfd。
12. 本步骤只执行编译和无窗口测试。需要观察窗口的事项全部留给步骤 8 用户手工验收。

**自动验证**

```bash
cargo fmt --check
cargo test --lib gui
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- GUI 只依赖批准的三个读取/命令边界；
- 文件对话框不阻塞 GUI；
- 快照和预览均为替换式最新值；
- 一次性命令结果来自可靠响应；
- 未自动启动 GUI 或真实摄像头。

### 步骤 8：用户手工 GUI 验收、项目级门禁和验证记录

**目标**

由用户在目标 Wayland/摄像头环境完成 GUI 手工验收，随后执行项目级自动门禁并记录实际证据。

**文件范围**

- `docs/plan/v1/exec/06-production-workflow-verification.md`
- 仅限修复阶段 6 验收问题所需的阶段 6 源码、测试或 GUI

**执行要求**

1. 主智能体必须先联系用户，请用户在目标 Wayland、`/dev/video0` 可用的环境运行：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo run --bin true-strike
```

如果用户已经位于正确的 Nix 开发 shell，可直接运行 `cargo run --bin true-strike`，但验证记录必须写明实际命令环境。

2. 用户必须手工确认：
   - 启动后进入 Home，窗口在摄像头持续采集时保持可操作；
   - 文件对话框可打开、取消和选择有效配置，候选路径只在 Home 本地显示；
   - 首帧前无预览且检查显示 NoFrame；若首帧过快无法人工复现，使用自动化证据，不得伪造手工观察；
   - 预览持续更新、允许跳帧且没有逐帧积压或越来越大的延迟；
   - 有效配置可进入 ProductionMode，并正确显示 scheme_id、revision、name；
   - 生产检查可显示 Pass 和 Fail；关联检查 Frame 与结果一起展示；
   - NoFrame、Busy、Open/Read/Decode 配置错误、ConfigInvalid 和执行错误可区分；无法稳定人工制造的分支使用自动化证据，不要求篡改程序；
   - Return Home 后生产配置、Plan 对应展示、Presentation 和本地提示被清除，旧结果不恢复；
   - 操作期间 Camera、Inspection、Command 状态可理解且界面不冻结。

3. GUI 手工测试由用户操作。Worker 和主智能体不得用自动点击、截图识别、虚拟 compositor 或替代 GUI 自动化宣称通过。
4. 用户应返回实际运行命令、关键操作结果、失败现象和必要日志。证据不完整时不得将 GUI 验收标记为通过。
5. 如果手工验收发现问题，只允许修复阶段 6 范围内缺陷；不得借机实现编辑模式、配置保存或完整关机。
6. 修复后必须重新联系用户复测受影响 GUI 项，不能用修复前结果覆盖复测。
7. 验证记录逐项对应 `06-production-workflow.md` 的实施范围、测试要求、交付物和完成标准，只记录实际命令、实际结果、用户证据、偏差、阻塞项和残余风险。
8. 窗口关闭只记录为进程退出行为，不记录为阶段 8 优雅关机通过。

**自动验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因。自动门禁不得替代 GUI 和真实摄像头手工验收。

**完成条件**

- 用户返回完整 GUI/摄像头手工证据；
- 生产模式端到端闭环可用且界面不冻结；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录只陈述实际证据；
- 未宣称完整优雅关机完成。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读本计划对应步骤及列出的相关规约。除非步骤明确允许，不得修改核心规约、其他阶段计划、既有验证记录或无关依赖。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约与本计划已批准决策冲突；
- 需要新增未定义的 AppState、过渡状态、命令结果、默认配置、重试、缓存或恢复策略；
- 无法保持 App Controller 为 lifecycle/AppState/模式资源唯一领域所有者；
- Scheme Manager 必须持有当前路径、配置、Plan 或 AppState；
- Scheme Manager 阻塞工作必须占用 GUI、Actor 或 Tokio worker 才能完成；
- 后续命令必须越过当前未完成命令；
- 可靠命令响应只能通过 AppViewSnapshot 或 command_status 实现；
- App Controller 必须缓存 active inspection_id 或使用 projection 预判 Busy；
- NoFrame 前必须联系 Inspection Actor；
- ReturnHome 必须等待取消完成或先查询 Actor projection；
- GUI 必须直接访问 Camera Actor、Inspection Actor、Inspection Core、Scheme Manager 或 Store Writer；
- GUI 必须建立 Frame/快照历史队列，或文件对话框必须同步阻塞 GUI；
- 需要自动启动 GUI、自动点击、读取截图或访问真实摄像头完成 Worker 验证；
- rfd/iced 实际 feature 无法满足 Wayland-only、异步文件对话框或 RGB8 展示边界；
- 正式运行组件无法保持受监管；
- 需要实现阶段 7 编辑能力或阶段 8 完整关机；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差，以及命令顺序、状态所有权、事件过滤和资源边界。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: add production scheme manager`
2. `feat: define application state and snapshots`
3. `feat: add serialized app controller startup`
4. `feat: enter production mode from config`
5. `feat: complete production inspection workflow`
6. `test: integrate production application runtime`
7. `feat: add production iced interface`
8. `test: verify stage-six production workflow`

## 7. 最终验收

必须同时满足：

- Scheme Manager 在独立执行环境完成 Open、Read、Decode、完整校验和 Plan 构建，不持有业务状态，不设置超时或重试；
- Open、Read、Decode 和 ConfigInvalid 稳定可区分，完整校验后的 Plan 构建失败保持 fatal；
- ApplicationLifecycle 启动时为 Starting，CameraCapturing 后 Home 与 Running 在同一边界提交，且不等待首帧；
- App Controller 是 lifecycle、AppState 和模式资源唯一领域所有者；
- Home 不持有候选路径、配置、Plan、Presentation 或 ModeSessionId；
- ProductionMode 完整持有新 ModeSessionId、路径、配置、不可变 Plan 和可选 Presentation；
- 应用命令按 FIFO 串行处理，未完成命令后的 ReturnHome 也不得越过；
- Executing、领域提交、Idle、可靠响应顺序符合规约，command_status 不替代响应；
- Scheme Manager 等待期间 App Controller 可处理 InspectionEvent 和发布快照；
- 生产检查严格固定当前会话、生产 Plan 和最新完整 Frame；NoFrame 不联系 Actor；
- Accepted/Busy 由 Inspection Actor 可靠响应决定，App Controller 不缓存活动检查状态；
- Completed/Failed 只更新当前匹配会话，TimedOut 不替换 Presentation，过滤事件释放载荷；
- ReturnHome 在 Home 幂等；离开 ProductionMode 时先提交 Home 和释放资源，再无条件发送会话取消且不等待；
- 旧任务未终止时 Home 或新会话显示 BusyWithPreviousSession，旧事件不能恢复结果；
- AppViewSnapshot 不借用 AppState，允许跳过中间值；响应和预览 Frame 不进入快照；
- GUI 文件对话框状态和候选路径只在本地，命令成功与失败以可靠响应处理；
- GUI 最多持有一个预览 Frame，预览允许跳帧、不反压采集、不积压历史；
- GUI 不直接访问 Camera Actor、Inspection Actor、Inspection Core、Scheme Manager 或 Store Writer；
- Home/Production GUI 能区分并展示方案信息、Camera/Inspection/Command 状态、Pass/Fail、测量、执行错误、NoFrame、Busy 和配置错误；
- 用户已在目标 Wayland/摄像头环境完成窗口、文件对话框、持续预览、生产检查、结果展示和 ReturnHome 手工验收；
- 阶段 6 未实现 EditMode、保存、热重载、自动检查、历史、多摄像头、恢复或完整优雅关机；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
