# 状态机规约

本文定义应用生命周期、应用模式、Inspection Actor 和 Camera Actor 的状态转换。整体规约索引见 [行为规约](../Contract.md)。

## 1. 通用约定

### 1.1 状态所有权与裁决

- App Controller 串行处理应用命令及其接收的异步事件，并唯一裁决 `ApplicationLifecycle` 和 `AppState` 的转换；
- Inspection Actor 串行处理检查申请、取消请求、计时器事件和 Worker 输出，并唯一裁决检查任务状态；
- Camera Actor 串行处理启动、停止和采集事件，并唯一裁决摄像头状态；
- 竞争事件的先后以对应状态所有者的处理顺序为准，不以事件产生时间为准；
- 状态投影和资源准备可以在状态外完成，但状态转换必须由所有者单点提交。

### 1.2 转换与致命错误

一次状态转换可以包含以下动作：校验守卫条件、取得或释放资源、设置取消信号、发布状态投影、发送响应或事件。转换提交后，对外状态和所持资源必须一致。

`panic` 是异常终止出口，不是 `Terminated` 状态。`Terminated` 仅表示优雅关机完成。过期或身份不匹配的内部事件除非另有规定，均被丢弃且不得改变状态。

### 1.3 时间语义

检查使用两类时间：

- `started_at` 是业务展示时间，使用行为规约定义的 `UtcTimestamp`，随检查元数据和结果传递；它不参与超时或竞争裁决；
- `execution_started`、`execution_deadline` 和 `cancellation_deadline` 使用进程内单调时钟，仅用于超时裁决，不进入业务结果。

Inspection Actor 接受申请时读取业务时间并写入 InspectionMetadata。Worker 成功接受任务时读取单调时间并计算执行截止时间。首次进入 `Cancelling` 时读取单调时间并计算取消截止时间；重复取消不得延长该截止时间。计时器事件必须携带 `inspection_id`，过期或身份不匹配的计时器事件直接丢弃。

## 2. ApplicationLifecycle

应用生命周期独立于 `AppState`：

```text
Starting → Running → ShuttingDown → Terminated
```

- `Starting`：初始化组件，尚不处理 GUI 命令；
- `Running`：`AppState` 有效，正常处理应用命令；
- `ShuttingDown`：关机流程已开始，不再接受新的应用命令；
- `Terminated`：组件已关闭，应用资源已释放。

转换规则：

| 当前状态 | 输入 | 下一状态 | 条件与动作 |
| --- | --- | --- | --- |
| Starting | 非摄像头核心组件初始化完成 | Running | Home 与 `Running` 提交；不创建 Camera Actor、不打开设备或等待首帧 |
| Starting | 非摄像头核心组件初始化失败 | 异常终止 | 按未声明内部错误规则处理 |
| Running | 首个优雅关机请求 | ShuttingDown | 原子提交状态并异步启动关机协调流程 |
| ShuttingDown | 应用命令 | ShuttingDown | 返回 `ShuttingDown`，不执行命令内容 |
| ShuttingDown | 重复关机请求 | ShuttingDown | 附着到同一关机流程，等待同一完成结果 |
| ShuttingDown | 全部关闭步骤完成 | Terminated | 核心运行组件已停止，核心所有者持有的运行期资源已释放；不等待 GUI 本地不可变共享引用物理销毁 |
| ShuttingDown | 组件关闭失败、检查取消宽限期耗尽或组件关闭截止先于确认被处理 | 异常终止 | `panic` |
| Terminated | 迟到的运行期事件 | Terminated | 丢弃 |

### 2.1 关机协调

关机采用异步、严格分阶段的协调流程。等待是逻辑异步等待，不得阻塞 GUI、Actor 或异步运行时的执行线程：

1. 请求全部活动 Camera Actor 停止采集并关闭设备，使用同一应用级固定截止等待全部 `Stopped`；无设备则跳过；
2. Camera Actor 停止后，发送 `CancelCurrentForShutdown` 并等待 `InspectionBecameIdle`；Actor 已为 `Idle` 时立即响应，检查取消继续使用既定取消宽限期；
3. 关闭 Inspection Worker 和各 Actor，并分别启动应用级固定关闭截止；同一阶段内无依赖的关闭操作可以并行发起并统一等待；
4. 释放原 AppState、Latest Frame Store、状态发布边界及其他核心应用资源；
5. 提交 `Terminated`，完成所有附着到本次关机的等待者。

Camera 停止、Worker 关闭或 Actor 关闭的确认与对应截止以关机协调方的实际处理顺序裁决；先处理确认则该阶段完成，先处理适用截止则直接 `panic`。不设置独立的整体关机截止。

关机首次触发 `Running → Cancelling` 时，取消宽限期从 Actor 处理 `CancelCurrentForShutdown` 起算。若 Actor 已在取消中，关机沿用原截止时间。进入 `ShuttingDown` 后，命令接收方立即拒绝后续正常命令。

`ShuttingDown` 是不可逆的生命周期状态。原 `AppState` 失去业务效力，App Controller 仅为关机持有并释放其资源，无需先切换到 Home。

## 3. AppState

`AppState` 仅在 ApplicationLifecycle 为 `Running` 时有效：

```text
Home
EditMode(mode_session_id, config_path, draft_config, draft_version, optional_presentation)
ProductionMode(mode_session_id, config_path, loaded_config, production_plan, optional_presentation)
```

模式转换：

| 当前状态 | 输入 | 下一状态 | 条件 |
| --- | --- | --- | --- |
| Home | 进入编辑模式 | EditMode | 产品方案读取、校验及草稿创建成功，设备按需开启 |
| Home | 进入生产模式 | ProductionMode | 完整 Plan 构建、本次全部通道选择校验和设备打开均成功 |
| Home | 返回主页 | Home | 幂等成功 |
| EditMode | 返回主页 | Home | 无 |
| ProductionMode | 返回主页 | Home | 无 |

进入模式时在状态外准备资源，成功后一次提交目标 AppState 和设备会话集合。进入失败时释放所有临时资源并保持 Home。EditMode 从空集合开始，按需追加会话，打开失败只回收本批新增资源。生产按本次选择一次打开全部所需设备。绑定随会话生效，退出模式时清除。

采集中断不切换模式。中断通道停止采集、清空最新帧、释放绑定，其他通道继续采集。编辑时可为中断通道重新选设备，生产时通过返回 Home 后重新进入恢复。检查无需额外的视野确认状态。

### 3.1 命令与状态矩阵

| 命令 | Home | EditMode | ProductionMode |
| --- | --- | --- | --- |
| 进入编辑模式 | 执行 | `InvalidMode` | `InvalidMode` |
| 进入生产模式 | 执行 | `InvalidMode` | `InvalidMode` |
| 返回主页 | 幂等成功 | 执行 | 执行 |
| 查询方案通道 | 执行 | `InvalidMode` | `InvalidMode` |
| 枚举摄像头设备 | 执行 | 执行 | `InvalidMode` |
| 打开编辑通道 | `InvalidMode` | 执行 | `InvalidMode` |
| 修改草稿 | `InvalidMode` | 执行 | `InvalidMode` |
| 校验草稿 | `InvalidMode` | 执行 | `InvalidMode` |
| 保存草稿 | `InvalidMode` | 执行 | `InvalidMode` |
| 发起测试检查 | `InvalidMode` | 执行 | `InvalidMode` |
| 发起生产检查 | `InvalidMode` | `InvalidMode` | 执行 |

表中的“执行”仍可产生对应命令定义的业务错误。`InvalidMode` 至少应包含命令、实际模式和允许的模式集合。ApplicationLifecycle 不是 `Running` 时，先按生命周期规则拒绝命令，不进入本矩阵裁决。

### 3.2 Home 文件选择状态

Home 不持有文件选择结果。文件选择对话框状态、候选路径和取消结果属于 GUI 本地交互状态。进入编辑模式或生产模式时，GUI 将选定路径作为命令输入提交；只有转换成功后，路径才由新模式持有。

### 3.3 GUI 可观察状态投影

GUI 不持有或长期借用 App Controller 的 `AppState`。各 Actor 以替换式最新值语义发布不可变的组件状态投影，App Controller 将自身领域状态、当前命令状态与这些投影纯组合为不可变 `AppViewSnapshot`；GUI 通过订阅接收快照并替换其本地持有值：

```text
AppViewSnapshot
├── lifecycle
├── screen: Screen
│   ├── Unavailable
│   ├── Home
│   ├── Edit(EditScreenSnapshot)
│   │   ├── mode_session_id
│   │   ├── config_path
│   │   ├── draft: DraftConfigSnapshot
│   │   │   ├── draft_version: u64
│   │   │   ├── scheme_id
│   │   │   ├── revision
│   │   │   ├── name
│   │   │   ├── channels: ChannelConfig[]
│   │   │   │   ├── stage_id
│   │   │   │   ├── operator_id
│   │   │   │   ├── enabled
│   │   │   │   └── parameters
│   │   │   └── decision_rule
│   │   └── optional_presentation
│   └── Production(ProductionScreenSnapshot)
│       ├── mode_session_id
│       ├── config_path
│       ├── scheme_id
│       ├── scheme_revision
│       ├── scheme_name
│       └── optional_presentation
├── camera_status: ChannelId → CameraActorProjection
├── inspection_status: InspectionStatus
└── command_status
```

约束：

`Screen` 必须与生命周期和 AppState 一致：ApplicationLifecycle 不是 `Running` 时为 `Unavailable`；`Running` 中分别由 Home、EditMode 和 ProductionMode 投影为对应变体。`DraftConfigSnapshot` 是当前 Draft Config 和编辑会话 `draft_version` 的完整值投影，不得省略阶段、参数或判定规则。它不是可变领域对象；实现可以使用不可变共享引用或结构共享，但不得借用 AppState 或暴露草稿的可变别名。

- 组件投影和 AppViewSnapshot 的组合计算本身不产生副作用；发布投影或快照是独立的边界副作用；
- GUI 只在单次 `view` 构造期间读取其本地快照，不持有领域状态的锁或借用；
- 快照使用替换式最新值语义，允许跳过中间版本，不得积压状态更新；
- 一次性命令结果和提示使用可靠响应或事件传递；当前模式、摄像头状态、检查状态和当前前台命令使用最新值快照；`command_status` 不得用于证明命令成功、失败或完成；
- 高频预览帧不放入完整快照，GUI 按刷新节奏从 Latest Frame Store 取得不可变 Frame 的共享引用；
- `inspection_status` 的完整类型及组合规则由[消息规约](./Messages.md#93-appviewsnapshot)定义；从旧模式返回 Home 后仍在取消的任务，以及随后进入新模式时遗留任务造成的占用，必须投影为携带原任务 metadata 和实际活动种类的 `BusyWithPreviousSession`，不得错误显示为可发起检查；
- ApplicationLifecycle 为 `Starting`、`ShuttingDown` 或 `Terminated` 时，不提供可操作的业务模式界面，且 `command_status` 为 `Idle`；
- 进入 EditMode 时以 `draft_version = 0` 发布完整草稿；成功执行 `EditDraft` 或 `ModifyDraft`，或成功执行 `SaveDraft` 并更新 `revision` 时，App Controller 必须递增 `draft_version`，从同一提交后的完整 Draft Config 生成新编辑屏幕投影，并在对应成功响应完成前提交快照发布；GUI 不得假定快照与响应的到达顺序；
- GUI 同时最多有一个 `EditDraft` 在途。成功后，GUI 收到可靠响应和版本不低于响应版本的编辑屏幕快照后才恢复编辑。失败后，GUI 收到响应即可继续使用当前快照；
- App Controller 开始处理前台命令时先发布 `Executing(command_seq, operation)`；命令等待期间由 InspectionEvent 触发的新快照保持相同状态；成功或业务失败时先提交命令的领域变化，再发布 `Idle`，最后完成可靠响应；排队命令不改变当前状态；
- 最新值通道可以跳过短暂的 `Executing` 或连续命令之间的 `Idle`。`command_seq` 只区分投影世代，不是请求关联 ID；永久不返回的 Scheme Manager 操作可以使对应 `Executing` 永久保持，且该投影不提供取消或恢复能力。

## 4. Inspection Actor

Inspection Actor 的组件生命周期与任务状态分离：

```text
InspectionActorLifecycle:
Active → Closing → Closed

InspectionTaskState（仅 Active 时有效）:
Idle

Running
├── metadata
├── execution_started
├── execution_deadline
├── cancellation
├── pinned_frame_set
└── pinned_plan

Cancelling
├── running_context
├── cancellation_reason: CancellationReason
└── cancellation_deadline
```

`CancellationReason` 是消息规约定义的 `Timeout | ReturnHome | Shutdown` 封闭类型。

### 4.1 申请与 Worker 提交

Inspection Actor 在 `Idle` 中接受合法申请时：

1. 生成 `inspection_id` 并读取业务时间 `started_at`；
2. 使用申请字段、`inspection_id` 和 `started_at` 构造完整且不可变的 InspectionMetadata；
3. 创建取消信号并准备固定帧和固定方案的任务；
4. 向 Worker 提交任务；
5. Worker 成功接受任务后, Actor 读取单调时间，设置执行截止时间并单点提交 `Running`；
6. 发布最新状态投影并返回包含 InspectionMetadata 的申请成功响应。

Worker 成功接收任务即定义为 Worker 接受任务，不增加 `Submitting` 状态。任务提交失败属于内部基础设施失效，直接 `panic`，不执行状态回滚。

| 当前状态 | 检查申请 | 结果 |
| --- | --- | --- |
| Idle | 合法申请 | 接受并转入 `Running` |
| Running | 任意申请 | 保持 `Running`，返回 `Busy` |
| Cancelling | 任意申请 | 保持 `Cancelling`，返回 `Busy` |

### 4.2 运行终止

| 当前状态 | 输入 | 下一状态 | 对外结果 |
| --- | --- | --- | --- |
| Running | 匹配的 `Completed` | Idle | 发布检查完成事件 |
| Running | 匹配的 `Failed` | Idle | 发布检查失败事件 |
| Running | 匹配的 `Cancelled` | 异常终止 | 未请求取消却收到取消结果，视为内部不变量破坏 |
| Running | 匹配的执行超时事件 | Cancelling | 设置取消信号，原因固定为 `Timeout` |
| Idle | Worker 输出或计时器事件 | Idle | 作为过期事件丢弃 |
| 任意任务状态 | 身份不匹配的 Worker 输出或计时器事件 | 保持原状态 | 丢弃 |

正常完成或失败时，Actor 组装对应事件、释放其持有的帧和方案，并发布 `Idle` 投影。

### 4.3 会话级取消与关机取消

`ModeSessionId` 用于模式事件隔离，并在返回 Home 时限定取消意图；`inspection_id` 用于唯一标识具体任务、Worker 输出和计时器。两者不得互相替代。

返回 Home 时，App Controller 离开原模式并无条件发送：

```text
CancelInspectionForSession(mode_session_id, ReturnHome)
```

该通知不携带 `inspection_id`，也不要求响应。Inspection Actor 只将 `mode_session_id` 与当前唯一任务的 metadata 比较；它不维护会话任务集合，不使用“取消该会话及以前任务”的范围语义。

优雅关机在全部 Camera Actor 已停止后发送：

```text
CancelCurrentForShutdown -> InspectionBecameIdle
```

该请求取消 Actor 当前唯一任务或在 `Idle` 时立即响应。响应在任务终止、资源释放且 Actor 回到 `Idle` 后完成；如果 Actor 已在取消中，关机等待附着到原取消流程。

取消处理规则：

| 当前状态 | 输入 | 下一状态 | 结果 |
| --- | --- | --- | --- |
| Idle | 会话取消 | Idle | 忽略 |
| Idle | 关机取消 | Idle | 立即响应 `InspectionBecameIdle(None)` |
| Running | 会话匹配的会话取消 | Cancelling | 设置取消信号，原因固定为 `ReturnHome` |
| Running | 会话不匹配的会话取消 | Running | 作为过期通知忽略 |
| Running | 关机取消 | Cancelling | 设置取消信号，原因固定为 `Shutdown`，关机请求等待 |
| Cancelling | 会话匹配的会话取消 | Cancelling | 保持原原因和截止时间 |
| Cancelling | 会话不匹配的会话取消 | Cancelling | 作为过期通知忽略 |
| Cancelling | 关机取消 | Cancelling | 关机请求附着等待；不覆盖原因，不延长截止时间 |

第一个被 Actor 处理并触发 `Running → Cancelling` 的原因固定为最终取消原因。后续取消只能保持或附着等待。迟到的旧会话取消不得影响新会话任务。

### 4.4 Cancelling 的终止语义

Worker 对每个任务只产生一个终止输出：`Completed`、`Failed` 或 `Cancelled`。Actor 已进入 `Cancelling` 后，匹配当前 `inspection_id` 的任一终止输出都证明当前检查任务执行已经终止：

| 输入 | 下一状态 | 处理 |
| --- | --- | --- |
| 匹配的 `Completed` | Idle | 丢弃核心输出，完成取消 |
| 匹配的 `Failed` | Idle | 丢弃执行错误，完成取消 |
| 匹配的 `Cancelled` | Idle | 完成取消 |
| 匹配的取消宽限期超时 | 异常终止 | `panic` |
| 不匹配的终止输出或计时器事件 | Cancelling | 丢弃 |

进入 `Cancelling` 后不得再生成正常检查结果或失败展示。Actor 在 Worker 停止后释放任务资源、切换为 `Idle`，并完成附着的关机等待响应。

- 取消原因为 `Timeout` 时，发布携带 InspectionMetadata 的 `InspectionTimedOut`；该事件只在 Worker 已于宽限期内停止后发布，不携带 Frame 或 InspectionPresentation，也不替换最近一次展示对象；
- 取消原因为 `ReturnHome` 或 `Shutdown` 时，不生成领域事件；
- 返回 Home 不等待取消完成；
- 优雅关机必须等待 `InspectionBecameIdle` 响应。

### 4.5 完成与取消的竞争

- Actor 先处理匹配的完成或失败输出时，任务按对应结果结束；随后到达的会话取消被忽略，关机取消立即响应 `InspectionBecameIdle(None)`；
- Actor 先处理取消请求并进入 `Cancelling` 时，之后到达的任一匹配终止输出只用于证明当前检查任务执行已经终止，其业务输出一律丢弃；
- Actor 先处理执行超时时，超时成为固定取消原因；
- App Controller 进入 `ShuttingDown` 后不得用迟到的检查事件更新 GUI。

### 4.6 Actor 关闭

- 只有任务状态为 `Idle` 时才能从 `Active` 进入 `Closing`；
- `Running` 或 `Cancelling` 时的关闭请求表示关机协调顺序错误；
- `Closed` 表示不再接收检查请求、内部计时器已取消、通信资源已释放；
- 重复关闭可以幂等确认 `Closed`；
- 具体关闭消息和确认类型在消息规约中定义。

## 5. Camera Actor

模式会话内每个活动通道创建独立 Camera Actor：

```text
NotStarted → Capturing → Stopping → Stopped
```

`NotStarted` 按本次选择的设备定位值执行一次打开；成功才进入 `Capturing`。打开失败完成内部清理并终止该临时 Actor，以封闭业务错误返回，不能进入活动 AppState。`Stopping` 停止发布并关闭采集循环和 SDK；`Stopped` 表示资源已释放且本 Actor 不可重启。再次进入模式创建新 Actor，因此“Stopped 不可重启”不限制建立新会话。

枚举不是 Actor 状态转换，不创建采集流。打开、枚举、采集和关闭等阻塞后端调用必须位于独立阻塞执行环境。迟到采集结果在 `Stopping/Stopped` 丢弃。打开错误仅为 `DeviceNotFound | DeviceBusy | UnsupportedMode | BackendInitializationFailed`；不得解析 diagnostic 分支或自动重试。
