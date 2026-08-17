# 阶段 4：Worker 与 Inspection Actor

## 1. 阶段目标

将同步 Inspection Core 放入独立 Worker 执行环境，并实现 Inspection Actor 的单任务状态机、消息协议、超时、协作式取消、领域事件和竞争裁决。

阶段完成后，应能用固定 Frame、固定 Plan 和可控时钟完整验证检查执行引擎，而不依赖 GUI、App Controller 或真实摄像头。

## 2. 前置条件

- 阶段 3 的 Inspection Core、Plan、取消观察端和结果类型已完成；
- 阶段 1 的可控 UTC/单调时钟、计时器和 ID 生成器可用；
- 已明确可靠消息与最新值投影使用不同通道语义。

## 3. 实施范围

### 3.1 检查消息和元数据

- [ ] 实现 `InspectionMetadata`，字段在任务期间不可变。
- [ ] 实现 `SubmitInspection` 及 Accepted/Busy 响应。
- [ ] 实现 `ExecuteInspection` 和恰好一个 `WorkerOutcome`。
- [ ] 实现 `CancellationReason`：Timeout、ReturnHome、Shutdown。
- [ ] 实现执行截止、取消截止和会话取消消息。
- [ ] 实现关机取消等待、Worker 关闭和 Actor 关闭协议的类型基础。
- [ ] 请求响应使用可靠一次性边界，不通过状态投影确认完成。

### 3.2 Inspection Worker

- [ ] 建立独立工作线程或等价的专用同步执行环境。
- [ ] Worker 同一时间最多接受并执行一个任务。
- [ ] 任务入口接受 metadata、Frame、Plan 和取消观察端的独立持有值。
- [ ] 只在 Worker 中调用 Inspection Core。
- [ ] 将 Core 的 Completed、Failed、Cancelled 映射为带 inspection_id 的唯一 WorkerOutcome。
- [ ] Worker 不发送进度、不隐式重试、不直接发布领域事件。
- [ ] 发送终止输出后释放自身任务资源。
- [ ] 实现关闭入口：任务为空闲且无待交付输出时退出工作线程，重复关闭幂等。
- [ ] 活动任务期间关闭或关闭后提交任务按内部协议错误处理。

### 3.3 Actor 生命周期与任务状态

- [ ] 分离 `InspectionActorLifecycle` 与 `InspectionTaskState`。
- [ ] 实现 Active → Closing → Closed。
- [ ] 实现 Idle、Running、Cancelling，状态由 Actor 单点持有和串行裁决。
- [ ] Running 保存 metadata、单调执行起点/截止、取消信号、固定 Frame 和固定 Plan。
- [ ] Cancelling 保留完整 Running 上下文，并增加固定原因、取消截止和关机等待者。
- [ ] 状态投影不得携带 Frame、Plan、计时器或响应句柄。

### 3.4 申请接受边界

- [ ] Idle 中接受申请时生成唯一 inspection_id 并读取 started_at。
- [ ] 从申请和 Plan 构造完整 metadata。
- [ ] 创建仅属于本任务的 CancellationSignal。
- [ ] 向 Worker 成功提交任务后，才读取单调时间并提交 Running。
- [ ] Accepted 返回时确保 Actor 已为 Running 且 Worker 已接受任务。
- [ ] Worker 提交失败直接进入致命错误路径，不伪造业务回滚。
- [ ] Running 或 Cancelling 中返回 Busy(active_metadata)，不生成新 ID，不提交 Worker。
- [ ] Busy 后释放被拒绝申请持有的 Frame 和 Plan 引用。

### 3.5 计时器和时间语义

- [ ] started_at 只使用业务 UTC 时钟。
- [ ] execution_started、execution_deadline、cancellation_deadline 只使用单调时钟。
- [ ] 执行超时从 Worker 接受任务后开始。
- [ ] 首次取消处理时才启动取消宽限期。
- [ ] 截止消息携带 inspection_id，且不得早于对应截止产生。
- [ ] 状态不适用、ID 不匹配或任务已终止的计时器消息整体丢弃。
- [ ] 首次进入 Cancelling 后撤销或失效执行计时器；任务终止后撤销或失效全部计时器。

### 3.6 Running 终止处理

- [ ] 匹配 Completed 时构造 InspectionResult 和完成 Presentation。
- [ ] 匹配 Failed 时构造失败 Presentation。
- [ ] Presentation 持有 metadata、固定 Frame 和唯一 outcome，不重复元数据。
- [ ] 先构造可独立存活的领域事件，再释放任务上下文并提交 Idle。
- [ ] 提交 Idle 投影后发送可靠 InspectionCompleted 或 InspectionFailed。
- [ ] Running 中匹配 Cancelled 视为内部不变量破坏并直接 panic。
- [ ] 不匹配或 Idle 中的 WorkerOutcome 连同业务载荷整体丢弃。

### 3.7 首次取消

- [ ] Running 中第一个适用取消输入固定原因和取消截止。
- [ ] 使用已有 CancellationSignal，不创建第二任务上下文。
- [ ] 设置取消信号、撤销执行计时器、提交 Cancelling 并发布投影。
- [ ] Cancelling 继续拒绝所有新申请。
- [ ] 系统不得强制终止 Worker 工作线程。

### 3.8 三种取消来源

- [ ] 匹配执行截止触发 Timeout。
- [ ] `CancelInspectionForSession` 只在当前 metadata 的 ModeSessionId 匹配时触发 ReturnHome。
- [ ] 会话取消无需响应，Idle 中忽略，不匹配时作为过期通知丢弃。
- [ ] `CancelCurrentForShutdown` 在 Idle 中立即响应 BecameIdle(None)。
- [ ] Running 中的关机取消触发 Shutdown，并附着等待者。
- [ ] Cancelling 中的关机请求只附着等待，不覆盖原因或延长截止。
- [ ] 后续取消不得改变第一个原因和截止。

### 3.9 Cancelling 终止处理

- [ ] 匹配 Completed、Failed 或 Cancelled 均只证明 Worker 已终止。
- [ ] Completed 核心输出和 Failed 错误载荷必须丢弃，不生成正常结果或失败展示。
- [ ] 移出 metadata、固定原因和关机等待者后释放完整任务上下文。
- [ ] 撤销计时器，提交 Idle，发布 Idle 投影。
- [ ] Idle 提交后完成全部关机等待响应。
- [ ] 固定原因为 Timeout 时再发送只含 metadata 的 InspectionTimedOut。
- [ ] ReturnHome 和 Shutdown 不产生 InspectionEvent。
- [ ] Actor 先处理匹配取消截止时直接 panic。

### 3.10 Actor 关闭

- [ ] 只有 Active + Idle 才能接受关闭并进入 Closing。
- [ ] Closed 前取消内部计时器并释放通信资源。
- [ ] Running/Cancelling 中关闭视为关机顺序错误。
- [ ] 重复关闭幂等确认 Closed。
- [ ] 暂不实现 App Controller 的完整关机协调，留到阶段 8 集成。

## 4. 测试要求

### 4.1 Worker 协议

- [ ] Core 三种输出分别产生一个且仅一个匹配 WorkerOutcome；
- [ ] Worker 不并发执行两个任务；
- [ ] 无隐式重试和重复终止输出；
- [ ] 关闭后线程退出，重复关闭幂等。

### 4.2 Actor 状态表

- [ ] Idle 接受、Running/Cancelling Busy；
- [ ] Running 的 Completed、Failed、Cancelled；
- [ ] 三种首次取消及全部后续取消组合；
- [ ] Cancelling 的三种 WorkerOutcome；
- [ ] 过期 inspection_id、过期 ModeSessionId 和状态不适用输入；
- [ ] Actor 关闭守卫。

### 4.3 竞争测试

使用可控邮箱顺序和时钟，不通过随机睡眠碰运气：

- [ ] WorkerOutcome 先于执行截止；
- [ ] 执行截止先于 WorkerOutcome；
- [ ] WorkerOutcome 先于取消截止；
- [ ] 取消截止先于 WorkerOutcome；
- [ ] ReturnHome、Shutdown、Timeout 的全部首次来源顺序；
- [ ] 完成事件与迟到取消；
- [ ] 旧任务输出与新任务并存时的身份隔离。

### 4.4 资源测试

- [ ] Busy、过期输出和取消后业务载荷被释放；
- [ ] Running/Cancelling 均保留完整任务上下文；
- [ ] Presentation 独立持有 Frame；
- [ ] 任务结束后 Actor 和 Worker 引用均释放；
- [ ] InspectionTimedOut 不持有 Frame。

## 5. 交付物

- Inspection Worker 及关闭协议；
- Inspection Actor 生命周期和任务状态机；
- 完整检查消息、响应、投影和领域事件；
- 执行与取消计时器；
- 并发竞争和资源释放测试套件。

## 6. 完成标准

- 无 GUI、无 App Controller 条件下可以提交固定检查并取得可靠事件；
- Busy、超时、ReturnHome 和 Shutdown 取消符合状态机；
- 每个已接受任务恰好产生一个 WorkerOutcome；
- 竞争结果只由 Actor 实际处理顺序决定；
- Cancelling 不会产生正常完成或失败展示；
- 关键并发测试不依赖不稳定 sleep。

## 7. 非目标

- 不实现 AppState 或模式事件过滤；
- 不读取 Latest Frame Store；
- 不实现真实摄像头；
- 不实现生产/编辑 GUI；
- 不完成应用级分阶段关机协调。

## 8. 主要参考规约

- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/Resources.md`
