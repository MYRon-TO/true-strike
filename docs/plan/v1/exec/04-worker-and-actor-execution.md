# 阶段 4 执行计划：Worker 与 Inspection Actor

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/04-worker-and-actor.md`。阶段目标是将阶段 3 的同步 Inspection Core 放入独立 Worker 工作线程，并实现 Inspection Actor 的单任务状态机、可靠消息、状态投影、执行超时、协作式取消、领域事件、竞争裁决和组件关闭基础。

阶段完成后，固定 Frame、固定 Inspection Plan、可控时钟和可控邮箱顺序必须能够在无 GUI、无 App Controller、无真实摄像头条件下验证完整检查执行引擎。

本阶段不得实现 AppState、Latest Frame Store、Camera Actor、真实摄像头、生产或编辑流程、GUI、模式事件过滤或完整应用级关机协调。不得让 Worker 或 Actor 构建 Inspection Plan、读取配置文件、访问摄像头或执行 GUI 逻辑。

本阶段不包含 GUI 测试。若实施中出现 GUI 相关验证需求，Worker 必须停止并联系用户手工测试，不得自行以截图、自动点击或替代界面结果证明完成。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/04-worker-and-actor.md`
- `docs/plan/v1/exec/03-inspection-core-verification.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约。

## 3. 已批准决策

### 3.1 模块与职责边界

- `src/inspection/message.rs` 承载检查申请、元数据、Worker 任务与输出、取消、领域事件、状态投影和控制响应等纯协议类型。
- `src/inspection/presentation.rs` 承载不可变 `InspectionPresentation`、展示结果和展示 outcome；允许将 `InspectionResult` 定义为 `InspectionCoreOutput` 的类型别名或透明复用，但不得复制第二套字段语义。
- `src/inspection/worker.rs` 承载专用工作线程、单任务入口、唯一 `WorkerOutcome` 映射、输出交付收据和 Worker 关闭协议。
- `src/inspection/actor.rs` 可以拆为 `src/inspection/actor/` 子模块，承载 Actor 生命周期、任务状态、串行消息处理、计时器管理、领域事件和投影发布。
- `src/domain/time.rs` 只做 Actor 所需的最小通用扩展，不得混合 UTC 与单调时间，不得放入检查状态机。
- `src/config.rs` 中阶段 1 已批准的 30 秒执行超时、10 秒取消宽限期和组件关闭截止保持不变。
- `src/inspection/core.rs`、算子和 Inspection Plan 只允许为 Worker 调用边界进行必要的只读接口调整，不得改变阶段 3 业务语义。

### 3.2 执行与通信模型

- Inspection Worker 使用一个具名专用 OS 工作线程，同步调用 `inspect`；不得使用 GUI 线程、Actor 任务或 Tokio 工作线程执行 Core。
- Inspection Actor 使用 Tokio 异步任务作为唯一串行状态所有者。检查申请、取消、计时器、WorkerOutcome 和关闭请求统一进入同一个可靠 FIFO 邮箱；不得为竞争来源建立可跳过通道。
- 申请与控制请求使用一次性响应通道；WorkerOutcome 和 InspectionEvent 使用可靠队列；`InspectionActorProjection` 使用 Tokio `watch` 或等价替换式最新值通道。
- 内部可靠发送失败、响应端异常丢失、Worker 线程异常退出、UTC 时钟失败、单调截止溢出和协议状态不一致均直接 `panic`，不得转换为 Busy、InspectionError 或伪造事件。
- Actor 驱动任务不得脱离监管。组件所有者必须持有其完成句柄；驱动 panic、意外退出或邮箱异常关闭必须在等待或关闭边界重新 panic，不得仅记录日志后继续运行。
- 所有公开客户端在 Actor 或 Worker 已关闭后不得静默接受新任务。重复关闭按协议幂等确认；非关闭操作在关闭期间或关闭后属于内部协议错误。

### 3.3 Worker 单任务与输出收据

- Worker 任务入口使用有界单消费者通道和显式内部阶段，至少区分 `Idle`、`Running`、`OutcomePending`、`Closing`、`Closed`。
- Actor 只有在 Worker 从 `Idle` 原子接受 `ExecuteInspection` 后才能提交 `Running`。Worker 忙碌、关闭中或关闭后再次提交属于内部协议错误，不形成第二种业务 Busy。
- 每个已接受任务只调用一次 Core，并将 Core 的 `Completed`、`Failed`、`Cancelled` 一一映射为恰好一个携带同一 `inspection_id` 的 `WorkerOutcome`。
- WorkerOutcome 使用内部交付收据或等价确认，使 Worker 能区分“输出已发送”和“Actor 已处理并释放输出”。Actor 对正常、取消或过期输出完成裁决后必须确认收据。
- Worker 只有在 `Idle` 且无待交付输出时才能关闭。活动任务期间关闭、`OutcomePending` 期间关闭或关闭后提交任务均直接进入协议致命路径。
- Worker 关闭确认必须表示任务入口关闭且专用线程已实际退出；异步调用方不得阻塞 Tokio 执行线程等待 `JoinHandle`。

### 3.4 Actor 状态与资源模型

- `InspectionActorLifecycle` 与 `InspectionTaskState` 分离。生命周期为 `Active → Closing → Closed`；任务状态只在 Active 时有效，包含 `Idle`、`Running` 和 `Cancelling`。
- `RunningContext` 持有不可变 metadata、`execution_started`、`execution_deadline`、取消触发端、固定 `Arc<Frame>`、固定 `Arc<InspectionPlan>` 和执行计时器句柄。
- `CancellingContext` 完整保留 `RunningContext`，并增加固定 `CancellationReason`、`cancellation_deadline`、取消计时器句柄和全部关机等待者。
- Actor 与 Worker 分别持有 Frame、Plan 和取消句柄的独立所有权。Worker 只取得取消观察端；只有 Actor 持有触发端。
- 投影只包含 `Idle`、`Running(metadata)` 或 `Cancelling(metadata, reason)`，不得携带 Frame、Plan、CancellationSignal、计时器、Worker 收据或响应句柄。
- Presentation 使用独立 `Arc<Frame>`，包含唯一 metadata 和唯一 completed/failed outcome；InspectionResult 和 InspectionError 不重复携带 metadata。

### 3.5 接受、时间和计时器边界

- `SubmitInspection` 只包含 `ModeSessionId`、`InspectionKind`、固定 `Arc<Frame>` 和固定 `Arc<InspectionPlan>`。
- Idle 接受时依次生成 `InspectionId`、读取 `UtcTimestamp`、由 Frame 与 Plan 构造完整 metadata、创建单任务取消信号并向 Worker 提交。
- Worker 成功接受后才读取单调时间、以 checked 运算得到执行截止、启动执行计时器并提交 `Running`；随后发布 Running 投影并完成 `Accepted(metadata)` 响应。
- 即使 Worker 立即产生输出，统一邮箱也必须保证 Actor 完成当前申请处理、提交 Running 后才处理该输出。
- Running 或 Cancelling 中收到申请只返回 `Busy(active_metadata)`；不得生成 ID、读取 UTC、创建取消信号或提交 Worker。被拒绝申请持有的 Frame 与 Plan 随请求释放。
- `started_at` 只来自 `UtcClock`。执行起点、执行截止、取消起点和取消截止只来自 `MonotonicClock`。
- 每个计时器任务调用 `DeadlineTimer::wait_until`，不得早于截止发送消息。计时器消息只携带 `inspection_id`；撤销失败时仍必须由状态和 ID 使迟到消息失效。

### 3.6 串行裁决与提交顺序

- 所有竞争只以 Actor 从统一邮箱取出并处理消息的顺序裁决。测试不得使用发送时间、Core 返回时间、UTC 或随机 sleep 推断胜负。
- Running 中匹配 Completed/Failed 时，先构造可独立存活的事件，随后撤销计时器、释放完整任务上下文、提交并发布 Idle，最后发送可靠事件并确认 Worker 输出收据。
- Running 中匹配 Cancelled 直接 `panic`。不匹配或 Idle 中的 WorkerOutcome 整体丢弃业务载荷并确认收据。
- 第一个适用取消输入固定原因和取消截止，设置既有取消信号，使执行计时器失效，提交 Cancelling 并发布投影。后续取消不得替换原因、信号、Frame、Plan 或截止。
- Cancelling 中匹配任一 WorkerOutcome 都只证明 Worker 已终止。Completed/Failed 载荷必须丢弃，不构造正常 Presentation；随后释放任务上下文、提交并发布 Idle，再完成全部关机等待响应。
- 固定原因为 Timeout 时，在 Idle 提交后发送只含 metadata 的 `InspectionTimedOut`；ReturnHome 和 Shutdown 不发送 InspectionEvent。
- Cancelling 中先处理匹配取消截止直接 `panic`。其他状态、其他 ID 或任务已经结束后的截止消息整体丢弃。

### 3.7 测试边界

- Actor 核心状态转换与邮箱驱动应能使用可控 Worker、`ManualTimeDriver` 和显式消息注入测试。
- 竞争测试统一把消息按指定顺序放入同一邮箱，并等待每个明确处理屏障；不得通过真实 sleep、线程调度概率或重复运行碰运气。
- 资源释放使用 `Arc::strong_count`、`Weak`、drop 探针或仅测试收据证明，不向正式业务类型增加可观察析构副作用。
- panic 路径使用隔离的同步状态机测试、独立 Tokio 任务或线程捕获；不得让一个预期 panic 污染其他测试的 Worker 或 Actor。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：建立检查协议、元数据和展示纯值

**目标**

定义 Worker 与 Actor 后续实现共同依赖的封闭协议和不可变业务载荷，不引入线程、计时器或状态机副作用。

**文件范围**

- `src/inspection/message.rs`
- `src/inspection/presentation.rs`
- `src/inspection/mod.rs`
- `src/domain/id.rs`，仅限已有标识接口的必要测试可见性调整
- 对应单元测试

**实现要求**

1. 实现 `InspectionKind::{Test, Production}`、`InspectionMetadata` 和 `CancellationReason::{Timeout, ReturnHome, Shutdown}`。
2. Metadata 精确包含 inspection_id、mode_session_id、inspection_kind、frame_id、scheme_id、scheme_revision 和 started_at；构造后只读。
3. 实现 `SubmitInspection`、`SubmitInspectionResponse::{Accepted, Busy}`、`ExecuteInspection` 和 `WorkerOutcome::{Completed, Failed, Cancelled}`。
4. 实现 `CancelInspectionForSession`、执行/取消截止消息、`CancelCurrentForShutdown` 的响应值、`TerminatedTask`、Worker/Actor 关闭确认类型。
5. 实现 `InspectionPresentation`、completed/failed 展示 outcome 和 `InspectionEvent::{InspectionCompleted, InspectionFailed, InspectionTimedOut}`。
6. 实现 `InspectionActorProjection::{Idle, Running, Cancelling}`；投影不得含运行资源。
7. Frame 与 Plan 使用不可变 `Arc`。消息类型不得包含 GUI、AppState、Latest Frame Store、文件路径或摄像头能力。
8. 测试覆盖 metadata 字段完整性、三种取消原因、WorkerOutcome 关联 ID、Presentation 唯一 metadata、超时事件不含 Frame 和投影载荷限制。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::message
cargo test --lib inspection::presentation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 可靠响应、WorkerOutcome、领域事件和最新值投影类型明确分离；
- 公共纯值没有第二份活动任务状态；
- Presentation 可以独立持有 metadata、Frame 和唯一 outcome。

### 步骤 2：实现专用 Inspection Worker 与关闭协议

**目标**

在具名单独工作线程上执行 Inspection Core，保证单任务、唯一终止输出、无重试和可验证关闭。

**文件范围**

- `src/inspection/worker.rs`
- `src/inspection/message.rs`，仅限内部输出 envelope 或收据接入
- `src/inspection/mod.rs`
- 对应 Worker 单元测试

**实现要求**

1. 建立具名专用 OS 线程和有界任务入口；线程循环只处理 ExecuteInspection 与合法关闭。
2. 提交入口原子保证只有 Idle 可以接受任务。第二任务、关闭中提交或关闭后提交直接报告内部协议错误供调用方 panic。
3. Worker 对每个任务只调用一次 `inspect(frame, plan, observer)`，并按原 inspection_id 产生一个且仅一个 WorkerOutcome。
4. 不发送进度、不隐式重试、不发布 InspectionEvent、不读取时钟或 AppState。
5. 输出成功入队后释放 Worker 自身的 metadata、Frame、Plan、取消观察端及 Core 临时资源，只保留内部待处理收据状态。
6. Actor 确认输出已处理后，Worker 才从 OutcomePending 回到 Idle；重复确认或错误任务确认属于协议错误。
7. Close 只允许 Idle 且无待交付输出；完成响应前必须关闭任务入口并确认工作线程实际退出。重复 Close 幂等。
8. 测试使用固定 Frame/Plan 和可控 Core 结果覆盖 Completed、Failed、Cancelled 映射、线程身份、单任务守卫、恰好一个输出、无重试、输出确认和重复关闭。
9. 测试不得把同步 Core 改为异步，也不得通过强制终止线程实现取消。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::worker
cargo test --lib inspection::core
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Core 只在专用 Worker 线程执行；
- 一个已接受任务恰好对应一个终止输出；
- 线程关闭确认与任务终止输出语义分离。

### 步骤 3：建立 Actor 状态模型、邮箱和申请接受边界

**目标**

建立 Inspection Actor 的唯一串行状态所有权，并完成 Idle 接受、Running/Cancelling Busy 和 Running 投影边界。

**文件范围**

- `src/inspection/actor.rs` 或 `src/inspection/actor/{mod.rs,state.rs,runtime.rs}`
- `src/inspection/message.rs`，仅限 Actor 邮箱内部封装
- `src/domain/time.rs`，仅限 Actor 组合需要的 trait-object 或测试接口调整
- `src/inspection/mod.rs`
- 对应 Actor 单元测试

**实现要求**

1. 分离 `InspectionActorLifecycle` 和 `InspectionTaskState`，定义完整 Running/Cancelling 上下文，但本步骤只提交申请相关转换。
2. 建立统一可靠邮箱及 Actor client；申请使用 oneshot 响应，投影使用替换式最新值通道。
3. Idle 申请严格按第 3.5 节顺序构造 metadata、取消信号、固定资源、提交 Worker、读取单调时间、启动执行计时器、提交 Running、发布投影和响应 Accepted。
4. Worker 提交失败、UTC 时钟失败、单调截止溢出或可靠通道失败直接 panic，不伪造回滚或业务错误。
5. Running/Cancelling 申请返回 `Busy(active_metadata)`；不生成 InspectionId，不读取 UTC，不触碰 Worker。
6. Actor 只持有一个任务上下文。Worker 立即输出只能排入邮箱，不能在 Running 提交前被处理。
7. 投影值从已提交状态构造，不借用 Actor 内部状态，不携带任务资源。
8. 使用阻塞/可控 Worker 测试 Accepted 完成边界、Busy、唯一 ID、metadata 来源、固定 Frame/Plan 和申请资源释放。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::actor::state
cargo test --lib inspection::actor::tests::submit
cargo clippy --all-targets --all-features -- -D warnings
```

如果实际测试模块路径不同，Worker 必须报告等价命令和原因。

**完成条件**

- Actor 是任务状态唯一所有者；
- Accepted 返回时状态已为 Running 且 Worker 已接受；
- Busy 不产生任务副作用。

### 步骤 4：实现执行计时器、首次取消与三种取消来源

**目标**

实现严格区分 UTC/单调时间的执行截止，以及 Timeout、ReturnHome、Shutdown 的首次原因固定和后续取消规则。

**文件范围**

- `src/inspection/actor/` 或 `src/inspection/actor.rs`
- `src/domain/time.rs`，仅限计时器撤销/测试控制所需的通用扩展
- `src/inspection/message.rs`，仅限计时器内部消息接入
- 对应 Actor 计时器和取消测试

**实现要求**

1. Worker 接受后才计算执行截止并启动执行计时器；计时器等待到对应单调截止后发送携带 inspection_id 的消息。
2. Running 中匹配 ExecutionDeadlineElapsed 触发 Timeout；Idle、Cancelling、不匹配 ID 和迟到执行截止整体丢弃。
3. `CancelInspectionForSession` 只用 ModeSessionId 匹配当前 metadata。Idle 忽略；Running 匹配时触发 ReturnHome；不匹配时丢弃。
4. `CancelCurrentForShutdown` 在 Idle 立即响应 `InspectionBecameIdle(None)`；Running 时触发 Shutdown 并附着等待者。
5. 首次取消读取单调时间并 checked 计算取消截止，设置已有触发端，使执行计时器失效，启动取消计时器，提交 Cancelling 并发布投影。
6. Cancelling 中后续执行截止失效；匹配会话取消保持原状态；不匹配会话取消丢弃；关机请求只附着等待者。任何后续来源均不得改变固定原因或截止。
7. CancellationDeadlineElapsed 只有在 Cancelling 且 ID 匹配时 panic；其他状态或 ID 丢弃。
8. 使用 ManualTimeDriver 证明计时器不早发、执行超时从 Worker 接受后开始、取消宽限期从首次取消处理开始，并覆盖三种首次来源的全部后续组合。
9. 取消只设置协作信号，不中止 Worker 线程或 Tokio 任务。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::actor::tests::timers
cargo test --lib inspection::actor::tests::cancellation
cargo test --lib domain::time
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- UTC 时间不参与截止和竞争；
- 首次取消原因和截止固定；
- 三种取消来源的匹配与等待语义符合规约。

### 步骤 5：实现 Running/Cancelling 的 WorkerOutcome 裁决与领域事件

**目标**

完成正常终止、失败终止和取消终止的提交顺序、展示对象、领域事件及输出丢弃规则。

**文件范围**

- `src/inspection/actor/` 或 `src/inspection/actor.rs`
- `src/inspection/presentation.rs`
- `src/inspection/worker.rs`，仅限输出确认衔接
- 对应 Actor 终止处理测试

**实现要求**

1. Running 中匹配 Completed 时构造 completed Presentation 和 InspectionCompleted；匹配 Failed 时构造 failed Presentation 和 InspectionFailed。
2. Presentation 取得独立 Frame 共享引用；InspectionResult/InspectionError 不重复 metadata。
3. 正常终止严格执行：先构造独立事件，再撤销计时器、释放上下文并提交 Idle，发布 Idle 投影，发送可靠事件，最后确认 Worker 输出收据。
4. Running 中匹配 Cancelled 直接 panic；不匹配输出或 Idle 中输出整体丢弃载荷并确认收据。
5. Cancelling 中匹配 Completed、Failed 或 Cancelled 均只结束任务；Completed/Failed 载荷必须丢弃，不构造 Presentation 或正常完成/失败事件。
6. 取消终止时先移出 metadata、固定原因和关机等待者，再撤销计时器、释放上下文、提交并发布 Idle，然后完成全部关机等待响应并确认输出。
7. 固定原因为 Timeout 时在 Idle 后发送 InspectionTimedOut(metadata)；ReturnHome 和 Shutdown 不发送事件。
8. WorkerOutcome、投影与事件不得假设跨通道观察顺序。可靠事件发送失败直接 panic。
9. 测试覆盖 Running/Cancelling × 三种 WorkerOutcome、不匹配 ID、Idle 迟到输出、Presentation 独立存活、超时事件载荷和事件发送顺序屏障。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::actor::tests::outcomes
cargo test --lib inspection::presentation
cargo test --lib inspection::worker
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Running 只产生正常完成或失败事件；
- Cancelling 不产生正常展示；
- 所有终止路径释放任务上下文并回到 Idle，或按规定 panic。

### 步骤 6：实现 Actor 生命周期和 Worker/Actor 关闭基础

**目标**

完成阶段 8 可复用的组件关闭协议，但不实现 App Controller 的完整关机协调。

**文件范围**

- `src/inspection/actor/` 或 `src/inspection/actor.rs`
- `src/inspection/worker.rs`
- `src/inspection/message.rs`
- 对应关闭协议测试

**实现要求**

1. Actor 只有 Active + Idle 可以接受首次 Close，并按 Active → Closing → Closed 转换。
2. Closed 前撤销或失效内部计时器，关闭申请入口及内部通信资源，并等待 Actor 驱动任务实际退出后返回 `InspectionActorClosed`。
3. Running/Cancelling 中 Actor Close 直接 panic，表示关机协调顺序错误。
4. Actor 重复 Close 和 Worker 重复 Close 均幂等返回对应 Closed 确认，不重复关闭副作用。
5. Worker 在活动任务或待确认输出期间 Close 直接 panic；Idle Close 等待专用线程实际退出。
6. Actor 关闭与 Worker 关闭是两个独立控制协议。不得在 Actor Close 内擅自执行阶段 8 的完整应用关机顺序。
7. 关闭确认使用可靠响应，不通过 projection 证明完成；关闭后的普通申请或控制消息不得被接受。
8. 测试覆盖全部关闭守卫、重复关闭、关闭确认后的线程/任务退出和通信资源释放。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::worker::tests::close
cargo test --lib inspection::actor::tests::close
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Worker Closed 表示任务入口和专用线程已关闭；
- Actor Closed 表示驱动、计时器和通信资源已关闭；
- 关闭顺序错误不会被降级或伪装成功。

### 步骤 7：补齐确定性状态表、竞争和资源释放测试

**目标**

用可控邮箱顺序和 drop 证据覆盖阶段 4 的完整状态表、竞争矩阵和资源生命周期。

**文件范围**

- `src/inspection/actor/` 与 `src/inspection/worker.rs` 中的模块测试
- `tests/support/`
- `tests/inspection_actor.rs` 或等价阶段集成测试
- 仅限修复测试暴露问题所需的阶段 4 源码

**实现要求**

1. 覆盖 Idle 接受、Running/Cancelling Busy、Running 三种 WorkerOutcome、Cancelling 三种 WorkerOutcome 和 Actor/Worker 关闭守卫。
2. 覆盖 WorkerOutcome 先于执行截止、执行截止先于 WorkerOutcome、WorkerOutcome 先于取消截止、取消截止先于 WorkerOutcome。
3. 覆盖 Timeout、ReturnHome、Shutdown 的全部首次来源顺序及后续来源组合，断言原因和取消截止不变。
4. 覆盖完成/失败事件与迟到取消、旧 inspection_id 输出与新任务并存、旧 ModeSessionId 取消与新会话任务并存。
5. 每个竞争样例按明确顺序注入同一邮箱，并在下一输入前等待处理屏障；禁止真实 sleep、随机循环或依赖线程调度概率。
6. 使用 Arc/Weak/drop 探针证明 Busy 请求、过期输出、Cancelling 中 Completed/Failed 载荷、任务终止后的 Actor/Worker Frame 与 Plan 引用均释放。
7. 证明 Running/Cancelling 在任务终止前都保留完整上下文；Presentation 独立持有 Frame；InspectionTimedOut 不持有 Frame。
8. 证明一个任务的计时器、取消信号、输出或收据不能影响后续任务。
9. 测试失败路径不修改正式消息类型的业务语义，不增加仅为测试存在的生产状态。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::actor
cargo test --lib inspection::worker
cargo test --test inspection_actor
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 状态表、竞争矩阵和资源矩阵均有确定性自动化证据；
- 关键竞争测试不依赖 sleep；
- 过期输入和被丢弃载荷不改变状态或延长资源寿命。

### 步骤 8：阶段集成验收与验证记录

**目标**

在无 GUI、无 App Controller、无真实摄像头条件下验证阶段 4 完整交付，并记录实际证据。

**文件范围**

- `tests/inspection_actor.rs` 或等价阶段集成测试
- `tests/support/`
- `docs/plan/v1/exec/04-worker-and-actor-verification.md`
- 仅限修复阶段 4 集成问题所需的源码

**实现要求**

1. 使用固定 Frame、正式或固定 Plan、专用 Worker、Actor、可控 UTC/单调时钟完成 Accepted → Running → WorkerOutcome → Idle → 可靠事件闭环。
2. 建立 Completed(Pass/Fail)、Failed、Timeout、ReturnHome 和 Shutdown 取消样例。
3. 验证 Worker 在独立线程执行、Actor 保持可响应、同一时间最多一个任务、每个任务恰好一个 WorkerOutcome。
4. 验证 Busy、首次取消固定、Cancelling 输出丢弃、过期身份隔离、关闭协议和资源释放。
5. 验证状态投影只作观察，申请响应、关机等待、WorkerOutcome、领域事件和关闭确认均使用可靠边界。
6. 验证记录逐项对应 `04-worker-and-actor.md` 的实施范围、测试要求、交付物和完成标准；只记录实际执行结果。
7. 不修改核心规约、阶段计划原文或阶段 3 验证记录。
8. 本步骤不运行 GUI，不访问真实摄像头。若发现必须通过 GUI 才能验证的行为，停止并联系用户手工测试。

**验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因，不得伪造 Nix 结果。

**完成条件**

- 阶段 4 自动化验收矩阵完整；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录只陈述实际证据；
- 未引入 GUI、App Controller、真实摄像头或完整应用关机协调。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读本计划中对应步骤和列出的相关规约。除非步骤明确允许，不得修改 `Cargo.toml`、`Cargo.lock`、核心规约、其他阶段计划或既有验证记录。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约与本计划已批准决策冲突；
- 需要新增未定义的状态、取消原因、默认值、重试、错误恢复或业务响应；
- 无法用单一 Actor 串行邮箱裁决申请、取消、计时器和 WorkerOutcome；
- Worker 不能在不阻塞 Actor/Tokio 的前提下使用专用线程；
- 需要强制终止 Worker 线程或以取消 Tokio 任务伪造 Core 终止；
- 可靠响应、事件或 WorkerOutcome 只能通过最新值通道实现；
- 无法保证每个已接受任务恰好一个 WorkerOutcome；
- 无法在 Accepted 前完成 Worker 接受和 Running 提交；
- 计时器需要使用 UTC、真实 sleep 或产生时间裁决竞争；
- Presentation 必须借用 Actor 状态或重复保存 metadata；
- 需要访问 AppState、Latest Frame Store、配置文件、摄像头或 GUI；
- GUI 相关验证成为必要条件；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差和关键状态/资源边界。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: define inspection execution messages`
2. `feat: run inspection core on a dedicated worker`
3. `feat: accept inspection tasks in the actor`
4. `feat: cancel inspection tasks by deadline and intent`
5. `feat: arbitrate inspection worker outcomes`
6. `feat: close inspection worker and actor components`
7. `test: cover inspection actor races and resources`
8. `test: verify stage-four inspection execution`

## 7. 最终验收

必须同时满足：

- InspectionMetadata 字段完整、任务期间不可变，UTC 只用于 started_at；
- SubmitInspection 的 Accepted/Busy、ExecuteInspection、WorkerOutcome、取消、计时器、事件、投影和关闭类型完整；
- Inspection Worker 在专用线程中同步调用 Core，同一时间最多一个任务；
- 每个已接受任务恰好产生一个匹配 WorkerOutcome，无进度、重复输出或隐式重试；
- Worker 终止输出与工作线程关闭语义明确分离；
- Actor 生命周期与任务状态分离，Actor 是任务状态唯一所有者；
- Accepted 返回时 Actor 已为 Running、Worker 已接受且执行计时器已启动；
- Running/Cancelling 均返回 Busy，并释放被拒绝申请引用；
- 执行超时和取消宽限期只使用单调时间，计时器不早于截止发送；
- Timeout、ReturnHome、Shutdown 的首次适用来源固定原因和取消截止；
- 后续取消不覆盖原因、不延长截止、不创建第二任务上下文；
- Running 中 Completed/Failed 产生独立 Presentation 与可靠事件，Cancelled 直接 panic；
- Cancelling 中任一匹配 WorkerOutcome 只结束取消，不产生正常完成或失败展示；
- Timeout 只在任务终止且 Idle 提交后产生不含 Frame 的 InspectionTimedOut；
- WorkerOutcome、执行截止、取消截止和多个取消来源只按 Actor 实际处理顺序裁决；
- 过期 inspection_id、过期 ModeSessionId 和状态不适用输入整体丢弃；
- Busy、过期输出、取消输出和任务终止后的 Frame、Plan、信号、计时器及载荷按规约释放；
- Presentation 独立持有 Frame，投影不持有任务资源；
- Worker 与 Actor 关闭守卫、实际退出确认和重复关闭幂等符合规约；
- 未实现 AppState、Latest Frame Store、真实摄像头、GUI、模式事件过滤或完整应用级关机协调；
- GUI 测试不是本阶段需要；若实施中出现 GUI 验证需求，已停止并联系用户手工测试；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
