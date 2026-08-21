# 阶段 8 执行计划：关机、异常路径与 v1 验收

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/08-shutdown-and-acceptance.md`。阶段目标是在阶段 1～7 已完成闭环的基础上，实现严格的异步优雅关机，补齐关闭截止、故障注入、跨组件资源释放和系统级不变量证据，并完成 v1 发布候选验收。

关机必须严格按以下顺序推进：

```text
Running
  → ShuttingDown
  → CameraStopped
  → InspectionBecameIdle
  → InspectionWorkerClosed
  → InspectionActorClosed
  → 释放 AppState、Latest Frame Store、发布边界和核心句柄
  → Terminated
  → ShutdownCompleted
```

App Controller 必须继续作为 `ApplicationLifecycle`、`AppState` 和模式资源的唯一领域所有者。状态投影不得替代 `CameraStopped`、`InspectionBecameIdle`、`InspectionWorkerClosed`、`InspectionActorClosed` 或 `ShutdownCompleted` 等可靠协议边界。

本阶段不得增加整体关机截止、强制终止 Worker、摄像头恢复、配置操作截止或取消、任务恢复、自动重试、数据库、历史记录、多摄像头、自动触发、批量检查、配置热重载或其他 v1 范围外能力。

GUI、真实摄像头和目标环境测试不得由 Worker 自动执行。涉及窗口关闭、按钮状态、界面退出、预览响应、真实摄像头、长时间运行、反复启动关闭或目标硬件时，Worker 必须停止，由主智能体联系用户手工测试。自动化测试只使用 FakeCamera、可控 Worker、手动时间、临时文件和内存 Frame；不得启动 GUI、自动点击、读取截图、使用虚拟 compositor 或访问 `/dev/video0`。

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
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Contract/SystemInvariantsGuide.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/08-shutdown-and-acceptance.md`
- `docs/plan/v1/exec/07-edit-workflow-execution.md`
- `docs/plan/v1/exec/07-edit-workflow-verification.md`

规范优先级高于本计划。本计划只安排实现和验收，不修改核心规约、阶段计划原文或既有验证记录。

## 3. 当前输入与已批准决策

### 3.1 已有交付物

- `src/config.rs` 已定义检查执行超时、取消宽限期、Camera 停止截止、Worker 关闭截止和 Inspection Actor 关闭截止，当前固定值分别为 30 秒、10 秒、10 秒、10 秒和 10 秒。
- `OperatorRegistry` 已检查正式算子及派生产物的最大取消延迟加 Core 余量严格小于取消宽限期。
- `src/camera/actor.rs` 已实现可靠 `stop()`、`Stopping` 后停止发布、SDK 关闭、采集线程 join、重复停止附着和 `CameraStopped`。
- `src/inspection/actor.rs` 已实现 `CancelCurrentForShutdown`、关机等待者附着、首次取消原因固定、匹配 WorkerOutcome 后释放任务资源并提交 `Idle`、Idle 后响应，以及 Idle 守卫下的幂等关闭。
- `src/inspection/worker.rs` 已实现 Idle 守卫、任务入口关闭、工作线程 join 和幂等关闭。
- `src/app_controller/actor.rs` 已实现 Starting → Running、FIFO 命令串行化、Scheme Manager 等待期间事件处理、模式命令和事件过滤，但尚无 Shutdown 命令及关机协调。
- `src/lifecycle.rs` 当前由 `ApplicationRuntime` 持有 Camera、Inspection Actor 和 Worker 的关闭能力，并提供仅供测试的 abort 式清理；该结构尚不满足由 App Controller 推进阶段 8 生命周期的要求。
- `LatestFrameWriter::clear` 已存在，但写能力当前转移给 Camera Actor；关机阶段尚无不暴露发布能力的 Store 清理所有权边界。
- `ApplicationLifecycle::{ShuttingDown, Terminated}` 和非 Running 时的 `Screen::Unavailable` 快照组合已定义。
- 阶段 7 自动门禁和用户 GUI/摄像头手工清单已有记录；阶段 8 不得重写这些历史证据，也不得把阶段 7 的普通窗口退出当作优雅关机证据。

### 3.2 组件与文件边界

- `src/config.rs`：应用级固定值及初始化资格检查；不增加运行期可调配置和整体关机截止。
- `src/frame_store.rs`：拆分发布、读取和关机清理能力；GUI 与 App Controller 不得取得发布能力。
- `src/camera/actor.rs`：保持 StopCamera 可靠协议和重复停止语义；只补足正常停止后的通信资源收尾及可控故障测试，不增加摄像头恢复。
- `src/inspection/worker.rs`：保持 Worker Idle 关闭守卫、线程退出确认和幂等关闭。
- `src/inspection/actor.rs`：保持关机取消等待和 Actor Idle 关闭守卫；不得把 projection 当作完成条件。
- `src/app_controller/message.rs`：增加 Shutdown 命令、`ShutdownCompleted` 和普通命令的 `ShuttingDown` 拒绝值。
- `src/app_controller/state.rs`、`snapshot.rs`：表达 Running、ShuttingDown、Terminated 与 AppState 有效期，不增加新的 AppState 或可观察业务过渡模式。
- `src/app_controller/actor.rs`：唯一关机协调和生命周期提交边界；关机阶段必须继续接收并立即拒绝普通命令、附着重复 Shutdown，并过滤 InspectionEvent。
- `src/lifecycle.rs`：把正式关闭能力转移给 App Controller，`ApplicationRuntime` 只保留等待/监督应用终止所需的不透明能力；删除生产路径对 abort 式清理的依赖。
- `src/gui.rs` 或 `src/gui/`：只发送 Shutdown、观察不可操作快照、等待可靠完成后退出；不得直接关闭 Camera、Worker 或 Actor。
- `tests/shutdown_workflow.rs`：无 GUI、无真实硬件的正式组件图关机集成测试。
- `tests/v1_acceptance.rs`：十个用例和跨模式回归矩阵；可以复用现有测试支持，不复制业务实现。
- `docs/plan/v1/exec/08-system-invariants-evidence.md`：执行阶段按实际实现和测试结果建立的不变量证据清单。
- `docs/plan/v1/exec/08-shutdown-and-acceptance-verification.md`：最终验证记录，只记录实际证据。

### 3.3 关机所有权与组合决策

- App Controller 在正式组合中取得 Camera stop、Inspection shutdown cancel、Worker close、Inspection Actor close、Store clear 及相关组件完成句柄所需的私有能力。GUI 只能取得 `AppControllerClient`、快照接收端和 Latest Frame Reader。
- `ApplicationRuntime` 不再独立编排关闭顺序，不得与 App Controller 形成第二个关机协调者。其职责限于持有 App Controller 完成句柄或提供等待核心终止的封装。
- Latest Frame Store 增加仅能 `clear` 的关机所有者能力，Camera Actor 仍是唯一 Frame 发布者。不得把 `LatestFrameWriter` 或 clear 能力暴露给 GUI。
- AppState 在 `Running` 期间存在；首次 Shutdown 提交后转为只待释放的非业务资源。实现可以使用 `Option<AppState>` 或等价私有结构，但不得增加规约未定义的 AppState 变体。
- 关机阶段状态只在 App Controller 私有协调状态中表达。不得把 `StoppingCamera`、`CancellingInspection`、`ClosingWorker` 等增加为 ApplicationLifecycle、AppState 或 GUI 业务模式。
- 每个关闭阶段只由可靠响应或组件完成事实推进。Camera/Inspection projection 只用于快照展示，不参与继续关机的守卫。
- Camera 正常 `Stopped` 后仍须允许规约要求的重复 Stop 幂等确认；核心资源释放阶段再关闭其通信边界并等待 Actor driver 正常退出。若现有自持 mailbox 阻止正常退出，只允许调整内部 sender 生命周期，不新增未定义的公开 Camera 业务命令。

### 3.4 Shutdown 命令与队列决策

- `Shutdown` 使用与其他 App Controller 命令相同的有界 FIFO 接收边界和独立 oneshot 响应，不进入 `ForegroundOperation`。
- 排在当前未完成 Scheme Manager 命令后的 Shutdown 保持排队，不越过当前命令。当前操作永久不返回时，Shutdown 也可以永久等待。
- App Controller 处理首个 Shutdown 时，原子提交 `ShuttingDown`，设置 `command_status = Idle`，发布 `screen = Unavailable` 的最新快照，保存首个响应等待者，并启动唯一异步关机流程。
- `ShuttingDown` 后收到的普通命令必须立即以各命令响应中的 `ShuttingDown` 结束，不生成 command_seq、不发布 Executing、不读取配置、草稿、Store，不联系 Inspection Actor，也不执行业务副作用。
- `ShuttingDown` 后收到的重复 Shutdown 只附着响应等待者；不得重新发送 Stop、Cancel 或 Close。
- ShuttingDown 后到达的 InspectionEvent 整体丢弃并释放载荷；不得更新 Presentation、提示或 GUI 业务状态。
- 仅当前四个关机阶段全部成功后，App Controller 才提交 `Terminated` 并完成全部 Shutdown 等待者。任何 panic 均不得发送 `ShutdownCompleted`。

### 3.5 关闭截止与竞争决策

- Camera Stop、Worker Close、Inspection Actor Close 分别使用 `AppConfig` 中的应用级固定截止；不增加整体关机截止。
- `CancelCurrentForShutdown` 不增加第二个 App Controller 截止，继续使用 Inspection Actor 已有取消宽限期。关机请求在 Actor 已 Cancelling 时附着原流程，不重置原因或截止。
- 每个关闭阶段由关机协调方在单一异步选择边界同时等待可靠确认与单调截止。哪个 future/消息先被协调方实际处理，哪个结果生效；不得用 projection、响应产生时间、线程完成时间或日志时间推翻裁决。
- 截止先被处理、响应通道意外关闭、关闭返回协议错误、组件 driver 异常结束或关闭顺序守卫失败时直接 panic，不伪造确认、Terminated 或 ShutdownCompleted。
- 自动化竞争测试必须使用手动时间、显式屏障或注入式完成源控制处理顺序，不依赖真实 sleep 或随机调度重复碰运气。

### 3.6 资源释放与 GUI 决策

- CameraStopped 前不得发送 `CancelCurrentForShutdown`。
- `InspectionBecameIdle` 前不得关闭 Worker 或 Inspection Actor；Worker 关闭确认前不得关闭依赖其输出终止语义的 Actor。
- Worker 和 Inspection Actor 关闭后，App Controller 才释放原 AppState 及路径、草稿、配置、Plan、Presentation，清空 Store，关闭组件投影和 AppViewSnapshot 发布边界，并释放核心句柄。
- `Terminated` 不等待 GUI 本地快照、预览 Frame、Presentation Frame 或其他不可变共享对象物理销毁；GUI 从观察到 ShuttingDown 起必须禁用业务操作并清除本地可操作状态。
- GUI 的显式退出操作和窗口关闭请求均发送同一个 Shutdown 命令。GUI 等待 `ShutdownCompleted` 后请求 iced 退出；不得先丢弃 `ApplicationRuntime` 或直接结束进程。
- Shutdown 在途时 GUI 只显示关机状态并保持事件循环可响应；所有模式命令、文件对话框、草稿提交和检查按钮均禁用。
- GUI 窗口行为只做无窗口状态机单元测试。真实窗口关闭与退出由用户手工验收。

### 3.7 自动测试与验收证据决策

- 每个关机阶段必须具备确认先到、截止先到、通道关闭和重复请求测试。
- 运行中检查的关机必须覆盖 WorkerOutcome 为 Completed、Failed、Cancelled，以及先前取消原因为 Timeout、ReturnHome、Shutdown 的情况。
- 致命路径使用独立测试任务或 `JoinHandle::is_panic` 验证，不得让整个测试进程异常退出，也不得把 panic 文本当作业务协议。
- 资源测试优先使用 `Arc::downgrade`、Drop probe、线程/driver join 和 Store 读取边界证明释放，不以日志或 projection 推断。
- 系统不变量证据清单逐条记录 `SI-A1-01` 至 `SI-A9-10` 的主要实现位置和至少一种证据。仅靠注释、计划描述或人工推断不算证据。
- GUI、目标摄像头、最大 Frame、长时间采集、内存趋势、取消延迟和反复关机由用户手工执行。主智能体必须取得实际命令、环境、时长、次数、结果和必要日志后才能记录通过。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：收口固定配置资格和关机测试基础设施

**目标**

确保所有运行入口在创建资源前验证固定配置和算子取消关系，并建立可确定控制关闭确认/截止顺序的测试边界。

**文件范围**

- `src/config.rs`
- `src/scheme/registry.rs`，仅限取消资格检查收口
- `src/lifecycle.rs`，仅限初始化前校验接入
- `src/domain/time.rs`，仅在复用手动单调时间能力确有必要时修改
- `tests/support/`，仅限关机屏障、Drop probe 和手动关闭完成源
- 对应配置、注册表和测试支持单元测试

**实现要求**

1. 所有正式启动组合在创建 Store、线程、Actor 或设备前执行 `AppConfig::fixed().validate()`；失败直接 panic，不能只依赖 `main.rs`。
2. 保持检查执行超时、取消宽限期、Camera Stop、Worker Close 和 Actor Close 为应用级固定值，且均非零。
3. 保持正式注册表初始化时逐项检查算子和派生产物的 `max_cancel_latency + CORE_CANCELLATION_MARGIN < cancellation_grace_period`；溢出或不满足关系直接 panic。
4. 不新增整体关机截止、配置文件字段、环境变量覆盖、运行期修改或默认回退。
5. 提供私有、确定性的关机测试工具：显式确认屏障、通道关闭注入、Drop probe 和手动时间推进；不得把测试注入能力暴露给 GUI 或正式公共 API。
6. 测试覆盖每个零值、取消关系边界、正式固定值、初始化校验发生在资源创建前，以及截止消息不早于单调截止。

**验证**

```bash
cargo fmt --check
cargo test --lib config
cargo test --lib scheme::registry
cargo test --test support_tools
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 固定配置和算子取消资格在正式组合创建资源前完成；
- 不存在整体关机截止或运行期覆盖；
- 后续关闭竞争测试不依赖真实 sleep。

### 步骤 2：建立 Store 清理和组件正常收尾边界

**目标**

在不改变业务协议的前提下，使 Camera、Worker、Inspection Actor 和 Latest Frame Store 可由后续关机协调严格释放并可靠证明完成。

**文件范围**

- `src/frame_store.rs`
- `src/camera/actor.rs`
- `src/camera/message.rs`，仅限既有 Stop 协议必要修正
- `src/inspection/worker.rs`
- `src/inspection/actor.rs`
- `src/inspection/message.rs`，仅限既有 Cancel/Close 协议必要修正
- 对应组件单元测试

**实现要求**

1. Store 能力拆分为唯一发布者、只读者和关机清理所有者；清理能力只能释放 Store 自身最新 Frame 引用，不能发布 Frame。
2. Camera 保持 NotStarted/Capturing/Stopping/Stopped、Stopping 后不发布、迟到采集丢弃、SDK close 和 capture thread join 后才 `CameraStopped`。
3. Camera 重复 Stop 在 NotStarted、Stopping、Stopped 下保持既有幂等或附着语义，不重复执行 SDK close。
4. Camera 已 Stopped 且关机所有者释放通信能力后，Actor driver 应正常退出并释放 mailbox；非 Stopped 的意外 mailbox 关闭仍为 fatal。
5. Worker close 只接受 Idle 且无 OutcomePending，关闭任务入口并等待 OS 工作线程退出；重复 close 幂等，Running/OutcomePending/通道失效为 fatal 协议结果。
6. Inspection Actor close 只接受 Idle，取消内部计时器并关闭通信资源；重复 close 幂等，Running/Cancelling close 直接 panic。
7. `CancelCurrentForShutdown` 在 Idle 立即可靠响应；Running 固定 Shutdown 并等待；Cancelling 附着且不改变首次原因和截止；只在 WorkerOutcome 已处理、资源释放和 Idle 提交后响应。
8. 使用 Drop probe、Store 读取、driver/thread join 证明 Frame、Plan、取消句柄、计时器和通信资源释放；不使用 projection 推断关闭完成。
9. 修复阶段 7 记录的 Camera close failure 时序测试稳定性风险；测试必须以可靠屏障或 driver 完成事实裁决，不假定 receipts 与通道关闭的跨接收方顺序。

**验证**

```bash
cargo fmt --check
cargo test --lib frame_store
cargo test --lib camera::actor
cargo test --lib inspection::worker
cargo test --lib inspection::actor
cargo test --test camera_actor
cargo test --test inspection_actor
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Store 清理能力不包含发布权限；
- 三个组件的可靠停止/关闭边界和重复语义可独立验证；
- 正常收尾不依赖 abort；
- 活动任务和错误顺序不能伪造 Closed。

### 步骤 3：定义 Shutdown 命令、生命周期拒绝值和关机快照纯值

**目标**

建立 App Controller 关机状态机所需的封闭消息和无副作用快照类型。

**文件范围**

- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/app_controller.rs`
- `src/lib.rs`，仅限导出调整
- 对应消息、状态和快照单元测试

**实现要求**

1. `AppCommandKind` 和 `AppCommand` 增加 Shutdown；定义唯一成功值 `ShutdownCompleted`。
2. 所有普通命令响应增加封闭的 `ShuttingDown` 拒绝值；不得把该拒绝映射为 InvalidMode、配置错误或检查错误。
3. Shutdown 不增加业务失败响应，不进入 `ForegroundOperation`，不分配 `command_seq`。
4. 明确 AppState 只在 Running 时可观察；ShuttingDown 和 Terminated 快照必须为 `Screen::Unavailable`、`InspectionStatus::Unavailable`、`CommandStatus::Idle`。
5. 快照组合接受无 AppState 的非 Running 生命周期，不借用待释放 AppState，也不携带 Shutdown 响应句柄、关闭 future 或组件句柄。
6. 测试覆盖全部普通命令具有 ShuttingDown 出口、Shutdown 成功值、非 Running 快照矩阵及 Running 下三种 AppState 不回归。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::message
cargo test --lib app_controller::state
cargo test --lib app_controller::snapshot
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Shutdown 与普通前台命令语义分离；
- ShuttingDown 不是 AppState 或 GUI 模式；
- 非 Running 快照不暴露原模式业务状态。

### 步骤 4：将正式关机能力和资源所有权组合进 App Controller

**目标**

消除 `ApplicationRuntime` 与 App Controller 的双重关闭能力，为唯一关机协调者提供最小私有依赖。

**文件范围**

- `src/lifecycle.rs`
- `src/app_controller/actor.rs`，仅限构造参数和私有关机依赖类型
- `src/frame_store.rs`，仅限组合接口调整
- `src/camera/actor.rs`、`src/inspection/actor.rs`、`src/inspection/worker.rs`，仅限句柄所有权接口调整
- `src/gui.rs`，仅限保持编译所需的类型调整
- 对应生命周期组合测试

**实现要求**

1. 正式组合创建组件后，把 Camera stop/driver、Inspection cancel/close/driver、Worker close、Store clear 和固定截止组成 App Controller 私有关机依赖。
2. App Controller 保持 Camera 启动、应用 Running 提交和全部关机阶段的唯一生命周期协调权。
3. `ApplicationRuntime` 不再持有可独立触发 Camera/Worker/Actor 关闭的能力；只保留等待 App Controller 正常终止的封装或等价不透明监督句柄。
4. GUI 暴露能力集合仍只有 AppControllerClient、AppViewSnapshot receiver、Latest Frame Reader 和不透明 runtime。
5. 测试清理可以保留明确标注的应急测试辅助，但阶段 8 集成测试不得用 abort 式清理作为正常成功路径；生产 Drop 不得冒充优雅关机。
6. 正式组合中的组件 driver 异常、关闭响应通道关闭和 join panic 必须可被关机路径观察并保持 fatal。
7. 组合测试证明没有第二个对象能独立以不同顺序关闭核心组件，且 Store clear 能力不泄漏给 Camera 以外的运行期发布方或 GUI。

**验证**

```bash
cargo fmt --check
cargo test --lib lifecycle
cargo test --lib app_controller::actor::tests::startup
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- App Controller 是唯一关机协调者；
- ApplicationRuntime 不再编排第二套关闭流程；
- GUI 能力集合未扩大；
- 后续可以在不 abort 组件的情况下完成正式关机。

### 步骤 5：实现唯一 Shutdown 流程、命令拒绝和严格阶段协调

**目标**

完成 Running → ShuttingDown → Terminated 的 App Controller 状态机及全部可靠关机阶段。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/config.rs`，仅限固定截止接线
- 对应 App Controller 关机单元测试

**实现要求**

1. AppControllerClient 增加可靠 `shutdown()`，沿现有 FIFO 邮箱发送 Shutdown 并等待独立 oneshot。
2. 首个 Shutdown 只有在没有更早未完成命令时开始；提交 ShuttingDown、使 AppState 失去业务有效性、发布 Unavailable/Idle 快照，再启动一个关机流程。
3. 关机期间 App Controller 必须继续轮询命令邮箱：普通命令立即返回 ShuttingDown，重复 Shutdown 附着当前等待者。
4. 关机期间继续接收并丢弃 InspectionEvent；不得更新 Presentation。关闭对应发送边界后，预期的通道结束不能误判为意外故障，提前结束仍必须 fatal。
5. 第一步发送 StopCamera，并同时启动固定 Camera 截止；只接受可靠 CameraStopped。CameraWasNotStarted 在已 Running 应用中属于顺序契约破坏并 panic。
6. 第二步只在 CameraStopped 后发送 CancelCurrentForShutdown，并等待 InspectionBecameIdle；不得读取 projection 或增加 App Controller 取消截止。
7. 第三步只在 Idle 可靠响应后关闭 Worker，等待可靠 WorkerClosed 和独立固定截止；随后关闭 Inspection Actor，等待可靠 ActorClosed 和独立固定截止。若实现证明二者无依赖并计划并行，Worker 必须先关闭任务入口，且不得违反 Actor 对 WorkerOutcome 的依赖；无法证明时保持上述顺序。
8. 每个确认/截止竞争以协调方实际处理顺序裁决。确认先处理则撤销/失效该阶段截止并继续；截止先处理、关闭错误、driver panic 或通道异常关闭直接 panic。
9. 第四步释放原 AppState、模式资源和 Presentation，清空 Store，关闭组件投影和 AppViewSnapshot 发布边界，释放核心句柄；不等待 GUI 本地共享引用销毁。
10. 第五步仅在前四步成功后提交 Terminated，完成全部 Shutdown 等待者，然后让 App Controller 正常退出。任一 fatal 路径不发送 ShutdownCompleted。
11. 测试覆盖 Home/Edit/Production 发起关机、Idle/Running/Cancelling 检查、首次原因 Timeout/ReturnHome/Shutdown、重复 Shutdown、全部普通命令拒绝、事件过滤和队列顺序。
12. 使用可控顺序覆盖 Camera、Worker、Actor 各自确认先到与截止先到；不依赖真实 sleep。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::shutdown
cargo test --lib app_controller::actor::tests::commands
cargo test --lib app_controller::snapshot
cargo test --lib inspection::actor::tests::cancellation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 关机顺序严格且只启动一次；
- ShuttingDown 后普通命令立即可靠拒绝；
- 重复 Shutdown 共享同一完成边界；
- 只有完整释放后才 Terminated 和 ShutdownCompleted；
- fatal 不伪装为优雅完成。

### 步骤 6：实现关机故障注入和资源释放自动化测试

**目标**

系统性验证每个可靠边界、截止竞争、关闭顺序和资源终止语义。

**文件范围**

- `src/app_controller/actor.rs`、`src/lifecycle.rs`，仅限私有测试注入边界和修复
- `src/camera/actor.rs`
- `src/inspection/actor.rs`
- `src/inspection/worker.rs`
- `src/frame_store.rs`
- `tests/support/`
- `tests/shutdown_workflow.rs`
- 仅限修复测试暴露问题所需的阶段 8 源码

**实现要求**

1. 使用正式 App Controller 生命周期路径和替身组件，不启动 iced 或真实摄像头。
2. 覆盖 Camera 确认先到/截止先到/关闭失败/通道关闭/重复 Stop/Stopping 后迟到采集。
3. 覆盖 Idle 响应先到、Running 取消后 Completed/Failed/Cancelled、Cancelling 附着、取消截止先到和多个关机等待者。
4. 覆盖 Worker 确认先到/截止先到/NotIdle/OutcomePending/线程 panic/重复 close。
5. 覆盖 Actor 确认先到/截止先到/活动任务 close/driver panic/重复 close。
6. 覆盖首次 Shutdown 后普通命令、重复 Shutdown、迟到 InspectionEvent、旧计时器和组件 projection；证明这些输入不能恢复业务状态或推进关机。
7. 覆盖 Scheme Manager 操作阻塞时 Shutdown 保持排队；解除屏障后原命令先完成，Shutdown 才提交。
8. 用 Drop probe 或 Weak 证明模式配置、草稿、生产 Plan、Presentation、任务 Frame/Plan、Store Frame、关闭 future 和响应等待者在规定边界释放。
9. 证明 GUI/测试方保留旧 AppViewSnapshot 或 Frame 时仍可 Terminated，但这些对象不再通过核心命令产生业务作用。
10. 每个 fatal 测试断言 App Controller/组件任务 panic 且所有 Shutdown 响应未成功；不得只匹配 panic 文本。

**验证**

```bash
cargo fmt --check
cargo test --test shutdown_workflow
cargo test --lib app_controller::actor::tests::shutdown
cargo test --lib camera::actor::tests::failures
cargo test --lib inspection::actor::tests
cargo test --lib inspection::worker::tests
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 阶段 8 第 4.4 节故障注入矩阵全部具有确定性自动证据；
- 关闭顺序错误和截止先到均为 fatal；
- 资源释放证据不依赖日志、projection 或对象自然延后销毁。

### 步骤 7：实现 GUI 关机请求、禁用状态和完成后退出

**目标**

把显式退出和窗口关闭连接到可靠 Shutdown，同时只用无窗口测试验证 GUI 状态机。

**文件范围**

- `src/gui.rs` 或 `src/gui/` 子模块
- `src/lifecycle.rs`，仅限 GUI 等待终止接口
- `src/main.rs`，仅限入口接入
- 对应无窗口 GUI 状态机测试

**实现要求**

1. 提供明确的“退出”操作，并拦截 iced 窗口关闭请求；两者只发送 AppControllerClient::shutdown。
2. 窗口不得在 ShutdownCompleted 前直接退出或丢弃 runtime。重复点击退出或重复窗口关闭只形成允许的重复 Shutdown 附着，不启动第二套本地流程。
3. 收到 ShuttingDown 快照后立即将页面视为 Unavailable，禁用文件对话框、模式切换、草稿操作、检查和 ReturnHome。
4. 清除 GUI 本地可操作表单、候选路径、修改观察锁、一次性提示、预览槽和 Presentation 图像缓存；不得等待这些值物理销毁后才继续核心关机。
5. Shutdown 在途时事件循环和状态刷新保持响应，不显示 Home/Edit/Production 可操作界面。
6. 只有可靠 ShutdownCompleted 到达后才调用 iced 的正常退出能力；`command_status`、CameraStatus、InspectionStatus 或 snapshot channel 关闭均不得替代成功响应。
7. Shutdown 响应通道意外关闭按 fatal 传播，不显示“已安全退出”。
8. 无窗口测试覆盖显式退出、窗口关闭、重复请求、ShuttingDown 禁用、迟到普通命令结果不恢复控件、响应前不退出、响应后退出意图。
9. 本步骤不得实际运行窗口、自动点击、读取截图或访问摄像头。需要观察真实窗口的事项留给步骤 10 用户手工验收。

**自动验证**

```bash
cargo fmt --check
cargo test --lib gui
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- GUI 只通过 Shutdown 命令请求退出；
- ShuttingDown 起没有业务操作入口；
- ShutdownCompleted 前窗口不被程序主动结束；
- 未自动启动 GUI 或真实摄像头。

### 步骤 8：完成十个用例、竞争矩阵和配置算法回归

**目标**

在无 GUI、无真实硬件条件下建立 v1 十个用例及跨组件竞争的统一回归证据。

**文件范围**

- `tests/v1_acceptance.rs`
- `tests/shutdown_workflow.rs`
- `tests/edit_workflow.rs`、`tests/production_workflow.rs`，仅限复用或修复
- `tests/support/`、`tests/fixtures/`
- 仅限修复验收测试暴露问题所需的 v1 源码

**实现要求**

1. 十个用例逐项覆盖：启动、进入编辑、进入生产、返回主页、修改、校验、保存、测试检查、生产检查、优雅关机。
2. 每个用例至少记录成功、规定业务失败、状态变化、资源变化和适用并发关系；不存在业务失败的用例明确记录不适用，不伪造错误。
3. 覆盖 Starting、Running、ShuttingDown、Terminated 的命令矩阵，以及 Home/Edit/Production 守卫和 Home ReturnHome 幂等。
4. 覆盖完成/失败与 ReturnHome、完成/失败与 Shutdown、WorkerOutcome 与执行截止、WorkerOutcome 与取消截止、三种取消来源、旧 inspection_id、旧 ModeSessionId 和迟到计时器。
5. 覆盖 BusyWithPreviousSession 到 Idle、旧模式事件隔离、Test/Production 隔离和 Presentation 替换规则。
6. 运行严格 JSON corpus、稳定序列化 golden、Expression 类型/求值、`color_mean_match` 参数/数值/取消、空方案、禁用阶段、多阶段顺序和保存原子性回归。
7. 测试使用正式组件图、FakeCamera、临时目录和手动时间；不得使用 GUI、真实设备、用户文件或不稳定 sleep。
8. 每个成功集成测试通过正式 Shutdown 收尾；不得调用 `cleanup_for_test` 或 abort 作为正常验收证据。

**验证**

```bash
cargo fmt --check
cargo test --test v1_acceptance
cargo test --test shutdown_workflow
cargo test --test production_workflow
cargo test --test edit_workflow
cargo test --test config_codec
cargo test --test config_domain
cargo test --test inspection_core
cargo test --test inspection_actor
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 十个用例和三个主要竞争矩阵均有自动证据；
- 阶段 1～7 功能未因关机改造回归；
- 所有成功集成路径使用正式优雅关机结束。

### 步骤 9：建立系统级不变量证据清单和致命错误审计

**目标**

逐条关联实现、自动测试和待用户验收证据，确认业务错误、检查错误与致命错误出口未混淆。

**文件范围**

- `docs/plan/v1/exec/08-system-invariants-evidence.md`，按实际结果新建
- `tests/v1_acceptance.rs`、`tests/shutdown_workflow.rs`，仅限补足证据
- 相关单元测试，限于补足不变量或 fatal 审计证据
- 仅限修复审计发现问题所需的 v1 源码

**实现要求**

1. 证据清单逐条列出 `SystemInvariants.md` 的全部编号、适用流程、主要实现位置、自动测试、手工证据状态和结论。
2. 每条不变量至少有类型约束、状态机守卫、单元测试、集成测试或目标环境验收之一；跨组件行为优先提供集成测试，不得只填代码注释。
3. 按 F1～F15 检查 A1～A9 覆盖；不得修改核心覆盖矩阵来掩盖实现缺口。
4. 审计初始化失败、摄像头失败、完整校验后 Plan 构建失败、Worker 提交/通信失败、Running 收到 Cancelled、取消截止先到、标识和版本溢出、不变量破坏及关闭失败。
5. 证明上述 fatal 不会返回业务错误、InspectionError、伪造 InspectionEvent、Terminated 或 ShutdownCompleted。
6. 业务错误、InspectionFailed/TimedOut 和 panic 三类出口分别列出代表性自动证据。
7. 目标硬件或 GUI 才能完成的条目标记“待用户验收”，不得提前写为通过。
8. 文档只记录实际文件、测试名和结果；发现缺口必须补测试或停止，不得用计划文字代替证据。

**验证**

```bash
cargo fmt --check
cargo test --test v1_acceptance
cargo test --test shutdown_workflow
cargo test --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成条件**

- SI-A1 至 SI-A9 全部条目有可追溯证据或明确待用户项；
- F1～F15 无未说明覆盖缺口；
- fatal 没有被降级或伪装；
- 文档未虚构执行结果。

### 步骤 10：用户手工 GUI、目标硬件与非功能验收

**目标**

由用户在目标 Wayland、真实摄像头和部署硬件环境完成 GUI 关机及非功能验收。

**文件范围**

- `docs/plan/v1/exec/08-system-invariants-evidence.md`，只补充实际用户证据
- `docs/plan/v1/exec/08-shutdown-and-acceptance-verification.md`，按实际结果新建
- 仅限修复阶段 8 手工验收问题所需的 v1 源码和测试

**执行要求**

1. 主智能体必须先联系用户，请用户在目标环境运行：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo run --bin true-strike
```

如果用户已位于正确的 Nix 开发 shell，可直接运行 `cargo run --bin true-strike`。验证记录必须写明实际命令、系统环境、摄像头型号、分辨率和运行配置。

2. 用户必须手工确认 GUI 关机：
   - Home、EditMode、ProductionMode 均可通过显式退出操作关机；
   - 点击窗口关闭后窗口在核心关机完成前不冻结、不提前消失，完成后正常退出；
   - 关机开始后业务页面不可操作，文件选择、编辑、保存、检查和 ReturnHome 均不能触发；
   - 关机期间 Camera/Inspection 状态变化不会恢复模式页面或旧结果；
   - 空闲检查、运行中 Test、运行中 Production、已经因 ReturnHome/Timeout 取消中的检查均可关机；
   - 关机取消不显示新的 Completed/Failed Presentation；首次原因为 Timeout 时，即使内部产生 TimedOut，ShuttingDown GUI 也不更新；
   - 重复点击退出或重复窗口关闭不会重复关闭设备或出现第二套流程；
   - 正常退出后摄像头可被下一次启动重新打开，inspection-worker 和 camera-capture 线程不残留。

3. 用户必须执行目标环境非功能验收并报告量化结果：
   - 真实摄像头持续采集不少于 60 分钟，GUI 可持续操作，Frame 延迟和进程内存不呈持续队列式增长；
   - GUI 人为降低操作/观察频率时仍显示最新预览，不出现逐帧追赶；
   - 检查执行期间预览持续更新；
   - 使用目标允许的最大 Frame 执行 `color_mean_match`，记录正常执行耗时和从取消请求到任务返回/进程退出的延迟；
   - 实测最大取消响应时间加 Core 余量严格小于 10 秒取消宽限期；
   - Camera 停止、Worker 线程退出和 Actor 清理实测均小于各自 10 秒固定截止；
   - 反复进入/离开 EditMode 和 ProductionMode，各不少于 50 次，内存不持续增长；
   - 完整启动并优雅关闭不少于 20 次，摄像头和线程每次均释放；
   - 日志包含稳定错误 code、关键标识和关机阶段信息，但程序行为不依赖日志文本。

4. GUI 和硬件测试必须由用户操作。Worker 和主智能体不得以自动点击、截图识别、虚拟 compositor、模拟摄像头或单元测试替代上述手工证据。
5. 用户应返回逐项结果、实际时长/次数、关键测量值、失败现象和必要日志。证据不完整时，对应条目保持未通过。
6. 如果发现问题，只允许修复 v1 规约内缺陷；不得增加恢复、重试、可调截止、强制终止或范围外能力。
7. 修复后必须联系用户复测所有受影响项目，不得使用修复前结果覆盖复测。
8. 验证记录逐项对应阶段 8 的实施范围、系统测试矩阵、非功能验收、系统不变量和完成标准，只记录实际证据。

**完成条件**

- 用户返回完整 GUI 关机和目标硬件量化证据；
- 固定截止和取消关系由目标环境数据确认；
- 长时间运行、模式循环和反复关机通过；
- 未使用自动化冒充 GUI/真实硬件手工验收。

### 步骤 11：项目级门禁、发布候选审查和最终验证记录

**目标**

执行最终全项目门禁，核对证据与范围，形成可标记 v1 的发布候选结论。

**文件范围**

- `docs/plan/v1/exec/08-shutdown-and-acceptance-verification.md`
- `docs/plan/v1/exec/08-system-invariants-evidence.md`，仅限最终状态更新
- 仅限修复最终门禁暴露问题所需的 v1 源码和测试

**执行要求**

1. 汇总步骤 1～10 的实际提交、自动命令、用户手工证据、偏差、阻塞项和残余风险。
2. 核对阶段 8 第 3.1～3.9、4.1～4.5、目标环境非功能验收、九类系统不变量和完成标准；未取得证据的项目不得标记通过。
3. 明确记录十个用例、关机故障注入、配置算法回归、资源释放和 fatal 审计结果。
4. 审查完整 diff，确认未增加整体关机截止、强制终止、恢复、重试或其他范围外能力。
5. 实际执行：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因。自动门禁不得替代步骤 10 的 GUI 和真实硬件证据。

6. 若任何自动门禁失败，只记录失败并修复后重新执行完整门禁；不得只运行失败测试后宣称全项目通过。
7. 只有全部完成标准具有实际证据时，验证记录才能结论为“v1 发布候选通过”。

**完成条件**

- 全项目格式、Clippy、测试、构建和 diff 检查通过；
- 系统不变量证据清单完整；
- 用户手工 GUI/硬件验收完整；
- 验证记录只陈述实际证据；
- 发布候选未越过 v1 范围。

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
- 需要新增 AppState、ApplicationLifecycle 状态、可观察关机业务模式、整体关机截止或未定义命令结果；
- 无法保持 App Controller 为 lifecycle、AppState、模式资源和关机顺序的唯一领域所有者；
- ApplicationRuntime 或 GUI 必须成为第二个关机协调者；
- GUI 必须直接访问 Camera Actor、Inspection Actor、Worker、Store Writer/clear owner 或 Scheme Manager 才能退出；
- Shutdown 必须越过当前未完成 Scheme Manager 命令；
- ShuttingDown 后普通命令无法立即可靠返回，或必须执行部分业务内容才能拒绝；
- 重复 Shutdown、Stop 或 Close 必须重复执行副作用；
- 必须通过 projection 推断 Stop、Idle、Close 或 Shutdown 完成；
- CameraStopped 前必须取消检查，或 InspectionBecameIdle 前必须关闭 Worker/Actor；
- 必须强制终止 Worker 线程、伪造 WorkerOutcome、重置首次取消原因或延长取消截止；
- 必须新增 App Controller 的检查取消截止、配置操作截止或整体关机截止；
- 截止先到、关闭失败或通信失败必须被转换为业务错误、InspectionError、Terminated 或 ShutdownCompleted；
- Store 清理只能通过向 GUI 暴露写能力或允许 App Controller 发布 Frame 实现；
- 正常关机只能依赖 abort、进程直接退出、Drop 隐式副作用或日志文本实现；
- 需要自动启动 GUI、自动点击、读取截图、使用虚拟 compositor 或访问真实摄像头完成 Worker 验证；
- 目标平台或 iced API 无法在 ShutdownCompleted 前拦截窗口退出；
- 需要实现恢复、重试、可调截止或其他范围外能力；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差，以及生命周期所有权、FIFO 顺序、可靠响应、截止竞争、关闭顺序、事件过滤和资源释放。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 手工 GUI/硬件验收前不得把待用户项目写为通过；修复后必须取得用户复测。
7. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `test: qualify shutdown configuration`
2. `feat: add component shutdown resource boundaries`
3. `feat: define application shutdown protocol`
4. `refactor: centralize shutdown ownership`
5. `feat: coordinate graceful application shutdown`
6. `test: inject shutdown failures and deadlines`
7. `feat: exit gui through graceful shutdown`
8. `test: add v1 acceptance matrix`
9. `docs: map system invariant evidence`
10. `test: verify target shutdown behavior`
11. `docs: record v1 acceptance evidence`

## 7. 最终验收

必须同时满足：

- App Controller 是 ApplicationLifecycle、AppState、模式资源和关机顺序的唯一领域所有者；
- 首个 Shutdown 在 FIFO 顺序中提交 ShuttingDown，先前命令完成，后续普通命令立即返回 ShuttingDown；
- ShuttingDown 独立于 AppState，快照为 Unavailable/Idle，GUI 不再具有业务操作入口；
- 重复 Shutdown 附着唯一流程，全部等待同一 ShutdownCompleted；
- Camera 先进入 Stopping、停止发布、关闭 SDK 和采集线程，再可靠确认 CameraStopped；
- CameraStopped 前不发送 CancelCurrentForShutdown；
- 关机取消在 Idle 立即响应，在 Running 固定 Shutdown，在 Cancelling 附着且不重置首次原因或截止；
- 只有匹配 WorkerOutcome 已处理、任务资源释放且 Idle 提交后才 InspectionBecameIdle；
- Worker 只在 Idle 且无待处理输出时关闭，任务入口关闭且工作线程退出后才确认；
- Inspection Actor 只在 Idle 时关闭，内部计时器和通信资源释放后才确认；
- Camera、Worker、Actor 各用独立应用级固定截止，确认与截止按协调方实际处理顺序裁决；
- 不存在整体关机截止、强制终止、关闭重试、伪造确认或恢复路径；
- 原 AppState、配置、草稿、Plan、Presentation、Store、发布边界和核心句柄按依赖顺序释放；
- Terminated 只在核心运行组件和核心资源释放后提交，不等待 GUI 本地不可变引用物理销毁；
- panic 不产生 Terminated 或 ShutdownCompleted；业务错误、检查错误和 fatal 出口保持分离；
- GUI 显式退出和窗口关闭均等待可靠 ShutdownCompleted，关机期间界面可响应且业务控件禁用；
- 十个用例、生命周期/模式矩阵、检查竞争矩阵、关机故障注入和配置算法回归全部通过；
- `SystemInvariants.md` 每条不变量均有可追溯实现与测试或目标环境证据；
- 用户已在目标 Wayland/真实摄像头环境完成 GUI 关机、60 分钟运行、最大 Frame/取消延迟、50 次模式循环和 20 次启动关机验收；
- 固定 10 秒取消宽限期、Camera Stop、Worker Close 和 Actor Close 截止均由目标环境数据确认具备余量；
- 阶段 8 未增加摄像头恢复、任务恢复、配置截止、整体关机截止、数据库、历史、多摄像头、自动触发或其他范围外能力；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
