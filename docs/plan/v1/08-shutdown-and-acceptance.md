# 阶段 8：关机、异常路径与 v1 验收

## 1. 阶段目标

完成严格分阶段的优雅关机，系统性补齐致命错误、资源释放、并发竞争和目标硬件验证，并以用例与系统级不变量为依据完成 v1 验收。

本阶段不是集中偿还所有测试债务。前七个阶段的正常路径和阶段测试应已完成，本阶段负责跨组件收口。

## 2. 前置条件

- 阶段 1～7 的交付物和阶段完成标准均已满足；
- Camera、Worker、Actor 已提供可靠停止/关闭协议；
- 取消延迟和组件停止时间已有目标环境测试数据；
- App Controller 已能拒绝不合法生命周期和模式命令。

## 3. 实施范围

### 3.1 关机固定配置资格确认

- [ ] 根据目标环境数据确定 Camera 停止截止。
- [ ] 根据 Worker 线程退出数据确定 Worker 关闭截止。
- [ ] 根据 Actor 清理数据确定 Actor 关闭截止。
- [ ] 确认所有正式算子的最大取消响应时间加 Core 余量小于取消宽限期。
- [ ] 检查执行超时、取消宽限期和各组件关闭截止均为应用级固定值。
- [ ] v1 不增加独立的整体关机截止。
- [ ] 配置不满足上述静态关系时，注册表或应用初始化失败并直接 panic。

### 3.2 Shutdown 命令与生命周期

- [ ] 首个 Shutdown 在 App Controller 串行命令顺序中提交 ShuttingDown。
- [ ] ShuttingDown 独立于 AppState，原 AppState 不再作为可观察或可操作业务状态。
- [ ] 首次请求只启动一个异步关机协调流程。
- [ ] 重复 Shutdown 附着到同一流程并等待同一个 ShutdownCompleted。
- [ ] 首次 Shutdown 后的普通命令立即返回 ShuttingDown，不执行业务内容。
- [ ] 排在尚未完成 Scheme Manager 命令之后的 Shutdown 不得越过该命令。
- [ ] ShuttingDown 后到达的 InspectionEvent 不更新 GUI 或模式 Presentation。
- [ ] 快照 screen 切换为 Unavailable，command_status 为 Idle，GUI 禁止业务操作。

### 3.3 第一步：停止 Camera Actor

- [ ] 发送 StopCamera 并启动 Camera 停止截止。
- [ ] 异步等待可靠 CameraStopped，不使用状态投影替代确认。
- [ ] Camera Actor 先进入 Stopping，停止发布，再结束采集循环并关闭 SDK。
- [ ] Stopping 后迟到采集结果不得写入 Store。
- [ ] 确认与截止按关机协调方实际处理顺序裁决。
- [ ] 截止先被处理或关闭失败时直接 panic，不伪造 Stopped。
- [ ] 在 CameraStopped 前不得发送检查关机取消。

### 3.4 第二步：取消并等待当前检查

- [ ] CameraStopped 后发送 CancelCurrentForShutdown。
- [ ] Actor 已 Idle 时立即可靠响应 BecameIdle(None)。
- [ ] Running 时触发 Shutdown 取消并开始既定取消宽限期。
- [ ] 已 Cancelling 时关机等待附着现有流程，不重置原因和截止。
- [ ] 等待匹配 WorkerOutcome；不得强制终止 Worker 线程。
- [ ] 只有任务资源释放且 Idle 已提交后才完成 BecameIdle。
- [ ] 首次原因若为 Timeout，仍按既定规则产生 TimedOut，但 App Controller 在 ShuttingDown 中过滤。
- [ ] 首次原因若为 ReturnHome 或 Shutdown，不产生模式领域事件。
- [ ] 取消截止先于 WorkerOutcome 被 Actor 处理时直接 panic。

### 3.5 第三步：关闭 Worker 与 Actor

- [ ] Inspection Actor 已 Idle 后再发起组件关闭。
- [ ] 关闭 Worker 任务入口并等待工作线程退出。
- [ ] 关闭 Inspection Actor，取消内部计时器并释放通信资源。
- [ ] 根据实际依赖关闭其他 Actor；无依赖组件可在同阶段并行。
- [ ] 每个关闭请求使用独立应用级固定截止。
- [ ] 使用可靠关闭确认，不使用投影推断完成。
- [ ] 确认与截止仍按协调方处理顺序裁决。
- [ ] 活动任务期间关闭、通信失败、截止先到或关闭失败直接 panic。
- [ ] 重复关闭保持幂等，不重复执行线程或设备关闭副作用。

### 3.6 第四步：释放应用资源

在核心运行组件均关闭后：

- [ ] 释放原 AppState 及配置、草稿、生产 Plan 和 Presentation；
- [ ] 清空并释放 Latest Frame Store；
- [ ] 关闭 Actor 投影和 AppViewSnapshot 发布边界；
- [ ] 释放 App Controller 持有的组件句柄和其他运行期资源；
- [ ] 不等待 GUI 本地快照、预览 Frame 或不可变共享对象物理销毁；
- [ ] 确保这些 GUI 本地值从 ShuttingDown 起不再具有业务逻辑有效性。

### 3.7 第五步：提交 Terminated

- [ ] 仅在前四步成功后提交 Terminated。
- [ ] 完成全部附着的 Shutdown 请求。
- [ ] GUI 根据核心终止结果退出应用。
- [ ] `panic` 不得伪装成 Terminated 或 ShutdownCompleted。

### 3.8 致命错误审计

逐项确认以下情况不会被降级为业务错误：

- [ ] 组件、注册表或设备初始化失败；
- [ ] 摄像头采集、转换、复制、停止或关闭失败；
- [ ] 完整校验后 Plan 构建失败；
- [ ] Worker 提交失败、内部通信失效或未声明 panic；
- [ ] Running 中收到匹配 Cancelled；
- [ ] 取消截止先于匹配 WorkerOutcome；
- [ ] 标识、revision、draft_version 或 command_seq 溢出；
- [ ] StageOutput、判定字段或描述符不变量破坏；
- [ ] 组件关闭顺序错误、关闭失败或关闭截止先到。

业务错误、检查执行错误和致命错误必须保持不同出口。

### 3.9 跨组件资源审计

- [ ] Frame、Plan、Presentation、metadata 和快照发布后不可变。
- [ ] Camera SDK 缓冲区未越过采集边界。
- [ ] Store 和 GUI 均不积压 Frame。
- [ ] 模式进入失败不提交临时资源。
- [ ] 每个接受任务固定 Frame、Plan 和完整上下文。
- [ ] Running/Cancelling 的资源持有和 Busy 守卫一致。
- [ ] 过期消息、Busy、事件过滤和取消会释放载荷。
- [ ] Presentation 是当前模式最近展示的唯一领域真值。
- [ ] Terminated 前核心资源按依赖顺序释放。

## 4. 系统级测试矩阵

### 4.1 十个用例验收

- [ ] 启动应用；
- [ ] 进入编辑模式；
- [ ] 进入生产模式；
- [ ] 返回主页；
- [ ] 修改配置草稿；
- [ ] 校验配置草稿；
- [ ] 保存配置草稿；
- [ ] 发起测试检查；
- [ ] 发起生产检查；
- [ ] 优雅关机。

每个用例至少覆盖成功、规定业务失败、状态变化、资源变化和并发关系。

### 4.2 生命周期与模式矩阵

- [ ] Starting、Running、ShuttingDown、Terminated 下的全部命令；
- [ ] Home、EditMode、ProductionMode 下的命令守卫；
- [ ] Home 中 ReturnHome 幂等；
- [ ] 关机后的普通命令拒绝和重复关机附着；
- [ ] 旧模式事件与新模式隔离。

### 4.3 检查竞争矩阵

- [ ] 完成/失败与 ReturnHome；
- [ ] 完成/失败与 Shutdown；
- [ ] WorkerOutcome 与执行截止；
- [ ] WorkerOutcome 与取消截止；
- [ ] Timeout、ReturnHome、Shutdown 多源竞争；
- [ ] 旧 inspection_id、旧 ModeSessionId 和迟到计时器；
- [ ] BusyWithPreviousSession 到 Idle 的投影变化。

### 4.4 关机故障注入

- [ ] Camera 确认先到和截止先到；
- [ ] Idle 响应先到和取消截止先到；
- [ ] Worker 关闭确认先到和截止先到；
- [ ] Actor 关闭确认先到和截止先到；
- [ ] 每个可靠通道意外关闭；
- [ ] 重复 Shutdown、Stop 和 Close；
- [ ] 关机期间迟到 InspectionEvent 和采集结果。

### 4.5 配置与算法回归

- [ ] 严格 JSON corpus 全部通过；
- [ ] 配置稳定序列化 golden tests 通过；
- [ ] Expression 类型和求值测试通过；
- [ ] `color_mean_match` 参数、数值和取消测试通过；
- [ ] 空执行方案、禁用阶段和多阶段顺序通过；
- [ ] 保存失败不产生部分提交。

## 5. 目标环境非功能验收

- [ ] 摄像头长时间持续采集，内存不因 Frame 队列持续增长；
- [ ] GUI 刷新慢于采集时仍保持可响应；
- [ ] 检查执行期间预览持续更新；
- [ ] 最大允许 Frame 上的算子执行和取消延迟满足固定配置；
- [ ] 反复进入/离开模式没有模式资源持续增长；
- [ ] 反复启动和优雅关闭能够释放摄像头与线程；
- [ ] 日志足以定位稳定错误 code、标识和关闭阶段，但程序行为不解析日志文本。

## 6. 系统不变量验收

按 `SystemInvariants.md` 九类性质建立实现与测试对应关系：

- [ ] A1 权威与状态所有权；
- [ ] A2 状态合法性与守卫；
- [ ] A3 身份、关联与作用域；
- [ ] A4 原子性与提交一致性；
- [ ] A5 顺序、串行化与竞争裁决；
- [ ] A6 资源生命周期与隔离；
- [ ] A7 协议基数与交付语义；
- [ ] A8 不可变性、确定性与副作用边界；
- [ ] A9 进展、终止与故障边界。

对每条跨组件不变量记录至少一种证据：类型约束、状态机守卫、单元测试、集成测试或目标环境验收。仅靠代码注释不算验收证据。

## 7. 交付物

- 完整应用生命周期与严格关机协调；
- 组件停止/关闭截止和故障注入测试；
- 十个用例的端到端测试矩阵；
- 系统级不变量证据清单；
- 目标摄像头、最大 Frame、取消延迟和长时间运行验收记录；
- 可标记为 v1 的发布候选版本。

## 8. 完成标准

- 关机严格遵守 Camera → 当前检查 → Worker/Actor → 应用资源 → Terminated；
- 所有确认与截止竞争按状态所有者实际处理顺序裁决；
- 业务错误、检查错误和致命错误没有互相降级；
- Scope 中十个用例全部通过；
- 系统级不变量均有实现和测试证据；
- 目标硬件长时间运行和反复关机验收通过；
- 全部格式、Clippy、单元测试和集成测试通过。

## 9. 非目标

- 不增加摄像头故障恢复或无法协作取消的任务恢复；
- 不增加数据库、历史结果或持久化日志；
- 不增加多摄像头、自动触发或批量检查；
- 不增加配置迁移、热重载或兼容读取；
- 不为赶发布而把规约定义的致命错误伪装成可恢复错误。

## 10. 主要参考规约

- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Scope.md`
