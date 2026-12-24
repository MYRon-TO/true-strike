# 消息规约

本文定义当前视觉检测系统的异步组件消息、请求响应、领域事件和最新值投影。整体规约索引见 [行为规约](../Contract.md)，状态转换见 [状态机规约](./StateMachines.md)。

Scheme Manager 的配置读取、校验、方案构建和保存属于同步组件调用，不属于本文所称消息。

## 1. 通用约定

### 1.1 消息类别

本文使用以下类别：

- **命令**：GUI 或应用运行环境向 App Controller 发出的操作请求；
- **申请**：App Controller 向 Actor 发出的、可能被业务状态拒绝的操作请求；
- **控制请求**：应用生命周期协调方要求组件停止或关闭的请求；
- **任务**：Actor 向 Worker 提交的工作；
- **输出**：Worker 向 Actor 返回的任务终止结果；
- **事件**：Actor 向 App Controller 发送的领域事实；
- **投影**：组件或 App Controller 发布的可替换最新状态。

请求与响应是逻辑契约，不限定使用一次性通道、Actor 回复句柄或其他实现形式。消息类型不限定 Rust 枚举、结构体或序列化表示。

### 1.2 请求、响应与关联

- 每个命令、申请和控制请求都携带逻辑上的一次性响应句柄，因此不额外要求 `request_id`；
- 每个被接收的请求必须恰好完成一次响应，进程因致命错误终止时除外；
- 请求响应只交付给请求方，不作为广播领域事件；
- 检查任务及其异步输出使用 `inspection_id` 关联；
- 模式领域事件使用其中 InspectionMetadata 的 `mode_session_id` 隔离模式会话；
- 实现不得依赖状态投影确认请求是否成功、任务是否终止或组件是否已经关闭。

系统不进行隐式重试。进程内可靠消息基础设施对每次成功发送必须恰好入队一次，不得自行复制或重试；发送成功只表示消息已入队，不表示接收方已经处理。发送失败、接收能力意外关闭或其他内部通信基础设施失效直接 `panic`。业务层只处理规约明确允许的重复请求，调用方不得通过自动重发制造重复副作用。

### 1.3 顺序与投递

- App Controller 和各 Actor 分别按自身串行处理顺序裁决收到的消息；
- 同一接收方从不同来源收到的消息不定义全局产生时间顺序，以接收方实际处理顺序为准；
- 命令响应、申请响应、控制响应、Worker 终止输出和领域事件不得通过可丢弃的最新值通道传递；
- 状态投影采用替换式最新值语义，可以合并或跳过中间版本，不形成待处理历史队列；
- 过期或身份不匹配的内部输出和计时器消息按本文规则丢弃，不发送补偿消息。

### 1.4 资源所有权

- Frame 和 Inspection Plan 在跨组件消息中使用不可变共享引用；
- 发送消息不修改共享对象，接收方只持有自己取得的共享引用；
- 请求被拒绝或消息被丢弃时，其携带的共享引用随消息销毁而释放；
- Worker 输出中的业务载荷向 Inspection Actor 转移所有权；Actor 丢弃输出时必须同时释放载荷；
- 状态投影和领域事件中的值必须可独立于发送方后续状态继续存活，不得携带发送方状态的借用。

## 2. 公共标识与元数据

### 2.1 标识职责

- `ModeSessionId` 由 App Controller 在每次进入 EditMode 或 ProductionMode 时生成，用于模式事件隔离和返回 Home 时的会话级取消；
- `inspection_id` 由 Inspection Actor 接受检查申请时生成，是具体任务、Worker 输出和计时器的唯一关联标识；
- `frame_id` 由 Camera Actor 生成；
- `PairingId` 标识一次配对，`CaptureId` 标识一次设备打开；复用采集会话沿用原 `CaptureId`，重开必须换新；
- 上述各类标识在同一应用运行期间均必须唯一且不得复用；标识空间耗尽或无法保证唯一时直接 `panic`。

`ModeSessionId` 不替代 `inspection_id` 标识具体检查；会话级取消只匹配 Actor 当前唯一任务，不表示取消该会话及以前的任务集合。

### 2.2 InspectionMetadata

```text
InspectionMetadata
├── inspection_id: InspectionId
├── mode_session_id: ModeSessionId
├── inspection_kind: Test | Production
├── scope: Channel(ChannelId) | Workpiece
├── frame_ids: ChannelId → FrameId
├── scheme_id: SchemeId
├── scheme_revision: u64
└── started_at: UtcTimestamp
```

InspectionMetadata 在一次检查中不可变。`started_at` 使用[行为规约](../Contract.md#24-业务-utc-时间)定义的 `UtcTimestamp`，由 Inspection Actor 接受申请时读取，只用于业务展示、记录和结果关联；执行和取消的单调时间不进入该对象。

取消原因使用封闭类型：

```text
CancellationReason
├── Timeout
├── ReturnHome
└── Shutdown
```

## 3. App Controller 命令

### 3.1 命令集合

```text
AppCommand
├── ListSchemeChannels(config_path)
├── BeginPairing(source)
├── StartDevicePreview(pairing_id, device_id)
├── StopDevicePreview(pairing_id, device_id)
├── CancelPairing(pairing_id)
├── ApplyEditBindings(pairing_id, expected_draft_version, assignments)
├── EnterEditMode(config_path)
├── EnterProductionMode(config_path, pairing_id, assignments)
├── ReturnHome
├── ModifyDraft(expected_draft_version, mutation)
├── EditDraft(expected_draft_version, request: EditRequest)
├── ConfirmColorForInsert(request: ConfirmAuthoring)
├── CancelAuthoring(request: CancelAuthoring)
├── ExtractColorTarget(expected_draft_version, source)
├── ExtractShapeTemplate(expected_draft_version, source)
├── ValidateDraft
├── SaveDraft
├── StartTestInspection(scope)
├── StartProductionInspection
└── Shutdown
```

`ListSchemeChannels` 只查询，按方案顺序返回 `ChannelSummary { channel_id, display_name }[]`。`BeginPairing` 在 Home 接受 `Production(config_path)`，在 EditMode 接受 `Edit(mode_session_id)`。它只枚举不开流，`devices` 按后端顺序列出 `CameraDeviceSummary { device_id, display_name }`。GUI 同时展示名称和定位值 `device_id`（可为当前视频节点路径）。

`assignments` 是 `ChannelAssignment { channel_id: ChannelId, device_id: Option<String> }[]`。草稿或生产方案每通道恰一项，仅编辑允许用 `None` 显式解除或保持离线。设备须在本次枚举中或仍有有效正式绑定。缺少、未知或重复通道，生产离线，设备定位值为空、未知或重复使用，均返回 `BindingInvalid(channel_id, reason)`。按完整目标映射判重，允许换机和互换。

编辑界面自动沿用正式绑定时，随 `ApplyEditBindings` 附加各沿用通道的 `(ChannelId, CaptureId)` 前提。正式绑定、采集身份或目标设备不再匹配时，返回 `CameraUnavailable(channel_id, CaptureInterrupted)`，不自动重开。用户明确选择的设备不附加此前提，仍可按整批分配重新打开。

`CameraUnavailable(channel_id, reason)` 区分 `OpenFailed(CameraOpenError)`、`NotOpened` 和 `CaptureInterrupted`。临时预览启动失败用 `PreviewUnavailable(device_id, reason)`。枚举和打开均不自动重试。后端诊断仅写 tracing，GUI 按错误类别展示原因。

`AppCommand` 是公共命令接口。`ModifyDraft` 和 `AppControllerClient::modify_draft` 接受单个 `DraftMutation`。GUI 通过 `EditDraft` 提交编辑 DTO，Controller 调用注入的适配器生成并执行一次 `DraftMutation`。`expected_draft_version` 标识提交所依据的草稿版本。文件选择对话框及候选路径属于 GUI 本地状态。

`AppCommand::kind()` 沿用稳定的操作分类：`ConfirmColorForInsert` 映射为 `ExtractColorTarget`，`EditDraft` 与 `CancelAuthoring` 映射为 `ModifyDraft`。其余命令映射到同名 `AppCommandKind`。GUI 使用除兼容 `ModifyDraft` 外的上述应用命令；`Shutdown` 也可由应用运行环境发送。接收方均为 App Controller，每条命令都携带第 1.2 节定义的一次性响应句柄。

### 3.2 命令响应

| 命令 | 成功响应 | 业务失败响应 |
| --- | --- | --- |
| `ListSchemeChannels` | `SchemeChannels(channels)` | `InvalidMode`、`ConfigLoadFailed`、`ConfigInvalid` |
| `BeginPairing` | `PairingStarted(pairing_id, devices)` | `InvalidMode`、`PairingInvalid`、`EnumerationFailed` |
| `StartDevicePreview` | `PreviewStarted(capture_id)` | `InvalidMode`、`PairingInvalid`、`PreviewUnavailable` |
| `StopDevicePreview` | `PreviewStopped` | `InvalidMode`、`PairingInvalid` |
| `CancelPairing` | `PairingCancelled` | `InvalidMode`、`PairingInvalid` |
| `ApplyEditBindings` | `EditBindingsApplied(bindings)` | `InvalidMode`、`PairingInvalid`、`DraftVersionConflict`、`BindingInvalid`、`CameraUnavailable` |
| `EnterEditMode` | `EnteredEditMode(mode_session_id)` | `InvalidMode`、`PairingInvalid(AlreadyActive)`、`ConfigLoadFailed`、`ConfigInvalid` |
| `EnterProductionMode` | `EnteredProductionMode(mode_session_id)` | `InvalidMode`、`PairingInvalid`、`ConfigLoadFailed`、`ConfigInvalid`、`BindingInvalid`、`CameraUnavailable` |
| `ReturnHome` | `ReturnedHome` | 无 |
| `ModifyDraft` | `DraftModified(draft_version)` | `InvalidMode`、`DraftVersionConflict(expected, actual)`、`ConfigInvalid` |
| `EditDraft` | `DraftModified(draft_version)` | `ShuttingDown`、`InvalidMode`、`DraftVersionConflict`、`ConfigInvalid` |
| `ConfirmColorForInsert` | 固定来源的颜色候选 | `ShuttingDown`、`StaleCandidate` |
| `CancelAuthoring` | 是否撤销当前候选令牌 | 旧令牌、已消费令牌及关机返回 `false` |
| `ExtractColorTarget` | `Candidate(ColorTargetCandidate)` | `ShuttingDown`、`InvalidMode`、`DraftVersionConflict { expected, actual }`、`StageNotFound`、`OperatorMismatch`、`NoFrame`、`ExtractionFailed` |
| `ExtractShapeTemplate` | `Candidate(ShapeTemplateCandidate)` | `ShuttingDown`、`InvalidMode`、`DraftVersionConflict`、`StageNotFound`、`OperatorMismatch`、`InvalidRoi`、`InvalidThresholds`、`NoFrame`、`NoEdges`、`TooFewEdges`、`TooManyEdges`、`ResourceLimitExceeded`、`ExtractionFailed` |
| `ValidateDraft` | `DraftValid` | `InvalidMode`、`ConfigInvalid` |
| `SaveDraft` | `DraftSaved(scheme_id, revision, draft_version)` | `InvalidMode`、`ConfigInvalid`、`ConfigSaveFailed` |
| `StartTestInspection` | `InspectionAccepted(metadata)` | `InvalidMode`、`ConfigInvalid`、`CameraUnavailable`、`NoFrame`、`Busy(active_metadata)` |
| `StartProductionInspection` | `InspectionAccepted(metadata)` | `InvalidMode`、`CameraUnavailable`、`NoFrame`、`Busy(active_metadata)` |
| `Shutdown` | `ShutdownCompleted` | 无 |

除 `Shutdown` 外，ApplicationLifecycle 不是 `Running` 时先按生命周期规则处理；进入 `ShuttingDown` 后统一返回 `ShuttingDown`，不执行命令内容。首次 `Shutdown` 异步启动唯一关机流程，重复请求附着等待同一个 `ShutdownCompleted`。

配对命令先核对生命周期、模式，再核对配对身份和来源。开始配对、启停预览和取消限 Home、EditMode；编辑确认限 EditMode，生产确认限 Home。超出允许模式返回 `InvalidMode`，因此 ProductionMode 拒绝所有配对命令。配对错误见[业务错误表](../Contract.md#92-应用命令业务错误)。

- 重复 `BeginPairing` 或 Home 配对期间请求 `EnterEditMode`，返回 `PairingInvalid(AlreadyActive)`。在 Home 或 EditMode 尚无配对时，`BeginPairing` 的来源与当前模式或编辑会话不符，返回 `PairingInvalid(SourceMismatch)`。持 ID 的命令在无配对或 ID 不匹配时返回 `PairingInvalid(StalePairing)`，编辑会话或生产路径不符时返回 `PairingInvalid(SourceMismatch)`。其他命令沿用原守卫。
- 启停预览只接受本次枚举或仍有有效正式绑定的设备，否则返回 `PairingInvalid(UnknownDevice)`。同一有效上下文和设备上，重复启动返回同一活动 `capture_id`，未预览时停止也成功。启动复用活动会话，停止只释放临时占用。可逐台组合、分批预览，切批保留 GUI 暂存。
- 取消结束配对并释放临时占用，清除暂存，不撤销独立的草稿修改，也不恢复已删除通道或中断绑定。刷新或换方案先取消再开始。`ReturnHome`（含已在 Home）和 `Shutdown` 也回收全部临时资源。
- 确认时，编辑先校验 `expected_draft_version`，生产先重读并校验方案，再校验完整目标映射。GUI 可事先显式停止多余预览。Controller 复用有效目标会话，只打开缺少的设备。全部就绪后原子切换，结束配对，等待多余会话释放后响应。编辑保持原会话和草稿版本，`bindings` 按草稿顺序只列生效的 `CameraBinding { channel_id: ChannelId, device_id: String }`；生产成功才进入新会话。
- 确认失败只回收本次新增资源，保留配对、仍有效的旧绑定和预览。断流独立使绑定失效，重开须人工重选。提取和检查只读正式映射；新绑定可读目标会话已有的最新帧，不改变已固定的输入。

`InspectionAccepted` 中的 metadata 可用于命令结果展示和诊断，但 App Controller 不以其中的 `inspection_id` 缓存 Inspection Actor 的运行状态，也不使用它发起返回 Home 取消。

`DraftVersionConflict` 表示命令依据的草稿版本已经过期，不属于配置内容错误；App Controller 不执行 mutation，也不改变草稿、`draft_version` 或快照。`DraftModified` 和 `DraftSaved` 返回的 `draft_version` 标识各自已经提交的草稿版本。

`EditDraft` 的本地 GUI 观察状态由 `ModifyObservation` 维护：它记录当前是否存在单次在途草稿修改、目标 `draft_version`、以及是否已观察到满足提交条件的快照。该观察状态只用于 GUI 去抖和未保存提示，不影响 App Controller 的权威草稿状态。返回主页、进入或离开编辑/生产模式、以及关机时，GUI 必须清除名称输入错误、引用选择和表达式本地状态。

`ColorExtractionSource` 区分 `ExistingStage { stage_id }` 与 `NewStage { channel_id, stage_id, roi }`。现有阶段来源由 App Controller 从权威草稿读取 ROI；新增阶段来源携带 GUI 本地表单中的显式 ROI，`stage_id` 用于候选关联，不表示该阶段已进入草稿。

### 3.3 颜色目标提取响应

```text
ColorTargetCandidate
├── token: AuthoringToken
├── channel_id: ChannelId
├── 固定 Frame 的只读预览访问
├── source_roi: NormalizedRoi
├── mean_r, mean_g, mean_b: Float64
├── target_h_deg, target_s, target_v: Float64
└── pixel_count: Int64

ExtractColorTargetResponse
├── Candidate(ColorTargetCandidate)
├── ShuttingDown
├── InvalidMode(InvalidMode)
├── DraftVersionConflict { expected, actual }
├── StageNotFound(StageId)
├── OperatorMismatch { stage_id, actual_operator_id }
├── NoFrame
└── ExtractionFailed(ColorExtractionFailure)
```

该命令使用一次性可靠响应，成功候选不携带 tolerance。公共守卫顺序为：生命周期 → EditMode → `draft_version`。现有阶段来源随后校验阶段存在及 `operator_id == color_mean_match`，并从权威草稿读取 ROI；新增阶段来源使用命令携带的显式 ROI。之后固定 Latest Frame 并执行阻塞测量。失败时不读取后续输入。候选通过响应转移给 GUI；令牌持有不可变来源资源，Controller 只登记弱引用，不延长候选资源的物理生命周期。候选不是草稿、快照或检查结果，不得进入 AppViewSnapshot、DraftConfigSnapshot、InspectionPresentation 或 Inspection Actor/Worker 消息。

### 3.4 轮廓模板提取响应

```text
ShapePreprocessing
├── low_threshold: Int64
└── high_threshold: Int64

ShapeExtractionSource
├── NewStage { channel_id: ChannelId, search_roi: NormalizedRoi, preprocessing: ShapePreprocessing }
└── ExistingStage { stage_id: StageId, search_roi: NormalizedRoi, preprocessing: ShapePreprocessing }

ShapeTemplateCandidate
├── token: AuthoringToken
├── channel_id: ChannelId
├── 固定 Frame 的只读预览访问
├── search_roi: NormalizedRoi
├── preprocessing: ShapePreprocessing
└── preview: ShapeCandidatePreview

ShapeCandidatePreview
├── canonical_width, canonical_height: u32
├── edge_points: List<PixelPoint { x: u32, y: u32 }>
├── bounds: PixelBounds { min_x, min_y, max_x, max_y: u32 }
├── edge_count, raw_edge_count, border_filtered_edge_count: usize
└── edge_density, border_filtered_edge_ratio: Float64

ExtractShapeTemplateResponse
├── Candidate(ShapeTemplateCandidate)
├── ShuttingDown
├── InvalidMode(InvalidMode)
├── DraftVersionConflict { expected, actual }
├── StageNotFound(StageId)
├── OperatorMismatch { stage_id, actual_operator_id }
├── InvalidRoi
├── InvalidThresholds
├── NoFrame
├── NoEdges
├── TooFewEdges
├── TooManyEdges
├── ResourceLimitExceeded
└── ExtractionFailed
```

该命令使用一次性可靠响应。守卫和读取顺序严格为：生命周期 → EditMode → `draft_version` → 来源校验 → 固定目标通道的最新完整 Frame。`ExistingStage` 在 ROI/阈值校验前定位 StageId 并确认 `operator_id == shape_template_match`；两个来源都显式携带当前所选 ROI 和阈值。App Controller 独立校验请求并在独立阻塞边界调用生产 shape 提取 API；panic 或 Join 失败直接 `panic`。成功候选仅经响应转移给 GUI，不进入 AppViewSnapshot、DraftConfigSnapshot、InspectionPresentation 或草稿。`edge_count` 和 `edge_density` 基于过滤后的有效边缘；候选同时携带原始边缘数、边界过滤数和过滤比例。过滤比例只用于展示和验证，不作为候选失败门限。

GUI 必须将每个结构化失败显示为明确中文原因，至少分别为“当前没有可用画面”“草稿版本已变化”“阶段不存在”“所选阶段不是轮廓匹配算子”“搜索区域无效”“阈值无效”“未检测到有效边缘”“有效边缘少于 32 个”“有效边缘超过 8192 个”“尺寸或容量超限”“轮廓提取内部失败”；不得统一显示“提取失败”。

`ShapeCandidatePreview.bounds` 是闭区间整数边界：原点为候选 canonical extracted template / 栅格化 search ROI 的左上角，X 向右、Y 向下；`min_x <= max_x < template.canonical_width` 且 `min_y <= max_y < template.canonical_height`。它只概括模板边缘点的 ROI-local 范围，不是 Frame 坐标，不是 inspection `VisualizationPrimitive` 的 `PixelRect`，也不得直接送入公共检查图元契约。

### 3.5 候选确认与取消

- `AuthoringToken` 固定候选代次、会话、草稿版本、通道、Frame、来源类型、适用的 StageId 和算子身份；令牌关联的不可变载荷固定 ROI、阈值和计算结果。同一 Frame 重复提取也产生不同代次。
- `EditRequest::ConfirmColor` 和 `ConfirmShape` 提交令牌，不携带可变模板或参数树。Controller 校验当前登记、会话、版本、通道、来源及算子身份；重复、已取消及旧会话令牌不得提交。
- 现有颜色确认仅替换目标值；现有轮廓确认仅替换候选模板、ROI 和阈值，保留权威草稿中的六个匹配值。新增轮廓确认校验 ROI/阈值未变，并执行一次插入。
- 新增颜色分两步：`ConfirmColorForInsert` 确认后只填写本地新增表单，不改变草稿；明确点击插入时，`EditDraft` 执行一次插入。
- `CancelAuthoring` 只撤销匹配令牌，不修改草稿。成功提交、保存和离开会话清除登记；旧令牌不能取消后续候选。最后一个候选或令牌引用释放后，固定 Frame 和模板资源随之释放。
- GUI 在接收和确认时还须核对[本地表单归属](./UseCases.md#gui-候选确认协议)，不得将新建与已有、不同通道或不同代次的候选互换。
- GUI 的 ROI 与参数表单读取 `DraftConfigSnapshot.editors`，生产预览继续读取应用展示 DTO；具体参数解析和编码由注入适配器负责。

## 4. 检查申请

`FrameSet` 是按 `ChannelId` 索引的不可变帧引用集合。`Production` 只允许 `Workpiece`。申请、Worker 任务和结果使用同一范围与帧组；`frame_ids` 从固定帧组取得。`Channel(id)` 携带单个 ChannelPlan，`Workpiece` 携带完整 InspectionPlan。两种方案都保留来源 `scheme_id` 和 `revision`，以便生成检查元数据。

### 4.1 SubmitInspection

```text
SubmitInspection
├── mode_session_id: ModeSessionId
├── inspection_kind: Test | Production
├── scope: Channel(ChannelId) | Workpiece
├── frame_set: FrameSet
└── plan: Shared<ChannelPlan> | Shared<InspectionPlan>

SubmitInspectionResponse
├── Accepted(metadata: InspectionMetadata)
└── Busy(active_metadata: InspectionMetadata)
```

发送方是 App Controller，接收方是 Inspection Actor。

处理规则：

- Actor 处于 `Idle` 时生成 `inspection_id`，读取 `started_at`，从请求和方案构造完整且不可变的 InspectionMetadata；
- Actor 创建取消信号并向 Worker 提交任务；
- Worker 成功接受任务后，Actor 读取单调时间，设置 `execution_started` 和 `execution_deadline`，单点提交 `Running`，发布状态投影并返回 `Accepted`；
- Actor 处于 `Running` 或 `Cancelling` 时返回 `Busy`，不生成新 `inspection_id`，也不提交 Worker 任务；
- `Accepted` 返回时 Actor 已处于 `Running`，Worker 已接受任务；
- Worker 任务提交失败属于内部通信基础设施失效，直接 `panic`。

Actor 接受申请后，后续采集和方案修改均不改变任务的固定帧组与执行方案。申请被拒绝时，申请持有的共享引用随申请销毁而释放。

## 5. Worker 消息

### 5.1 执行任务

```text
ExecuteInspection
├── metadata: InspectionMetadata
├── frame_set: FrameSet
├── plan: Shared<ChannelPlan> | Shared<InspectionPlan>
└── cancellation: CancellationSignal
```

发送方是 Inspection Actor，接收方是 Inspection Worker。任务成功提交到 Worker 任务入口即为 Worker 已接受，不增加异步接受确认。

WorkerOutcome 的发送方是 Inspection Worker，接收方是 Inspection Actor。

Worker 对每个已接受任务必须恰好产生一个终止输出：

```text
WorkerOutcome
├── Completed(inspection_id, InspectionCoreOutput)
├── Failed(inspection_id, InspectionError)
└── Cancelled(inspection_id)
```

Worker 不发送进度消息。Inspection Actor 只处理与当前任务 `inspection_id` 匹配的输出；不匹配或 Actor 已为 `Idle` 时丢弃整个输出及其载荷。

### 5.2 关闭 Worker

```text
CloseInspectionWorker -> InspectionWorkerClosed
```

该控制请求只在 Inspection Actor 已为 `Idle`、不存在尚待交付的 Worker 输出时发送。响应表示任务入口已经关闭且工作线程已经退出。重复关闭幂等返回 `InspectionWorkerClosed`；关闭期间提交新任务属于内部协议错误，直接 `panic`。关机协调方发送请求时启动应用级固定 Worker 关闭截止；响应与截止按协调方实际处理顺序裁决，截止先被处理时直接 `panic`。

发送方是 App Controller 的关机协调流程，接收方是 Inspection Worker。

## 6. Inspection Actor 消息

### 6.1 返回 Home 的会话级取消

```text
CancelInspectionForSession
├── mode_session_id: ModeSessionId
└── reason: ReturnHome
```

该消息是 App Controller 离开 EditMode 或 ProductionMode 后发送的无需响应通知。App Controller 不先查询 Actor 状态，也不等待取消完成。

处理规则：

- `Idle`：忽略；
- `Running` 且当前 metadata 的 `mode_session_id` 匹配：进入 `Cancelling`；
- `Running` 但会话不匹配：作为过期通知忽略；
- `Cancelling` 且会话匹配：保持当前取消原因和截止时间；
- `Cancelling` 但会话不匹配：作为过期通知忽略。

该消息只匹配当前唯一任务，不维护会话任务集合，也不使用“该会话及以前”的范围取消语义。迟到的旧会话取消不得影响新会话任务。

### 6.2 关机取消与等待

```text
CancelCurrentForShutdown
    -> InspectionBecameIdle(terminated_task?)

TerminatedTask
├── inspection_id: InspectionId
└── fixed_cancellation_reason: CancellationReason
```

该控制请求由关机协调流程在全部 Camera Actor 确认 `Stopped` 后发送：

- Actor 为 `Idle` 时立即响应 `InspectionBecameIdle(None)`；
- Actor 为 `Running` 时进入 `Cancelling`，固定原因为 `Shutdown`，在任务终止并释放资源后响应；
- Actor 已为 `Cancelling` 时，关机等待附着到当前取消流程，不覆盖原因，不延长取消截止时间；任务终止后响应实际 `inspection_id` 和最先固定的取消原因；
- 多个等待者附着到同一取消流程时，在同一 `Idle` 边界全部完成。

该响应是控制响应，不是模式领域事件，不受 Home、`ModeSessionId` 或 GUI 事件过滤规则影响。

### 6.3 计时器消息

```text
ExecutionDeadlineElapsed(inspection_id)
CancellationDeadlineElapsed(inspection_id)
```

计时器向 Inspection Actor 发送消息：

- `Running` 中匹配的执行超时使 Actor 进入 `Cancelling`，固定原因为 `Timeout`；
- `Cancelling` 中匹配的取消宽限期超时直接 `panic`；
- 状态不适用、已经过期或 `inspection_id` 不匹配时丢弃；
- 首次进入 `Cancelling` 后必须撤销或忽略原执行计时器；任务终止后必须撤销或忽略全部任务计时器。

### 6.4 关闭 Inspection Actor

```text
CloseInspectionActor -> InspectionActorClosed
```

发送方是 App Controller 的关机协调流程，接收方是 Inspection Actor。

- 只有任务状态为 `Idle` 时才能接受关闭请求并从 `Active` 进入 `Closing`；
- 响应表示 Actor 已进入 `Closed`、内部计时器已取消且通信资源已释放；
- `Running` 或 `Cancelling` 时收到关闭请求表示关机协调顺序错误，直接 `panic`；
- 重复关闭幂等返回 `InspectionActorClosed`。
- 关机协调方发送首次关闭请求时启动应用级固定 Actor 关闭截止；关闭确认与截止按协调方实际处理顺序裁决，截止先被处理时直接 `panic`。

## 7. Inspection Actor 领域事件

```text
InspectionEvent
├── InspectionCompleted
│   └── presentation: InspectionPresentation
├── InspectionFailed
│   └── presentation: InspectionPresentation
└── InspectionTimedOut
    └── metadata: InspectionMetadata
```

发送方是 Inspection Actor，接收方是 App Controller。

- `InspectionCompleted` 只由 `Running` 中匹配的 `Completed` 输出产生；
- `InspectionFailed` 只由 `Running` 中匹配的 `Failed` 输出产生；
- `InspectionTimedOut` 只在取消原因为 `Timeout`，且 Actor 在适用的取消截止消息之前处理到匹配 WorkerOutcome 后产生；
- `InspectionTimedOut` 不携带 Frame 或 InspectionPresentation，不替换当前模式已有的最近一次展示对象；
- 因 `ReturnHome` 或 `Shutdown` 取消的任务不产生领域事件；
- Actor 进入 `Cancelling` 后收到的匹配 `Completed` 或 `Failed` 只证明当前检查任务执行已经终止，其业务载荷被丢弃。

`InspectionCompleted` 和 `InspectionFailed` 的 `mode_session_id` 通过 `presentation.metadata` 携带；`InspectionTimedOut` 直接通过 metadata 携带。事件一经构造便不再依赖 Actor 持有的任务资源。

## 8. 领域事件过滤

App Controller 只有同时满足以下条件时，才允许 InspectionEvent 更新当前模式的展示或提示状态：

1. ApplicationLifecycle 为 `Running`；
2. AppState 为 EditMode 或 ProductionMode；
3. `InspectionCompleted` 或 `InspectionFailed` 的 `presentation.metadata.mode_session_id`，或者 `InspectionTimedOut` 的 `metadata.mode_session_id`，与当前模式一致；
4. 当前模式的 `latest_accepted` 存在、仍为 `Accepted`，且其 metadata 与事件的 `mode_session_id`、`inspection_id` 均相同。

其他 InspectionEvent 一律丢弃。丢弃事件只释放事件载荷，不影响 Inspection Actor 已经完成的状态转换和资源释放。

请求响应、关机等待响应和组件关闭确认不属于 InspectionEvent，不应用上述过滤规则。

### 8.1 最近受理与最近结果

```text
AcceptedInspectionView
├── metadata: InspectionMetadata
├── source: InspectionSource
└── status: Accepted | Completed | Failed | TimedOut

InspectionSource
├── channels: ChannelSummary[]
└── draft_content_id: Option<DraftContentId>
```

Controller 在申请时从本次构建方案所用的已提交草稿或固定生产配置，按方案顺序截取检查范围内的通道身份与名称。单路仅列目标通道；整件包括无可执行阶段的通道。测试同时固定同一草稿的[内容标识](./SchemeAndOperators.md)，生产为 `None`。来源是只读值，不向 GUI 传递 Plan，不改变 `SubmitInspection` 或 Actor 的 metadata。

- 仅在 Actor 返回 `Accepted(metadata)` 后，Controller 将 metadata、该来源和 `Accepted` 一并提交为 `latest_accepted`，先发布快照再完成 `InspectionAccepted(metadata)`。须先登记该受理再处理其终止事件，不能因跨通道顺序丢失快速完成。拒绝只返回可靠错误，不覆盖任何一组反馈。
- 通过过滤的完成或失败事件在同一快照中更新受理展示状态，并将 `optional_presentation` 和 `presentation_source` 原子换为事件展示对象与该受理的来源。二者同有同无，检查编号、帧组、阶段身份和结果取自该 Presentation；即使失败也不从当前配置补查。`Failed` 表示执行失败，不含部分成功；业务不合格仍属 `Completed`。
- 匹配的 `InspectionTimedOut` 只把状态改为 `TimedOut`。状态保留至下次受理或离开模式，跳过中间快照仍可见。取消不产生新结果，不增设取消事件。`Accepted` 仅表示尚未处理匹配的终止事件，不证明任务在运行；`inspection_status` 仍按 Actor 投影组合，不能从 `Idle`、计时结束或 `Cancelling` 推断超时。

### 8.2 GUI 本次请求

GUI 发起测试或生产检查时，以当前 `ModeSessionId`、本地递增发起序号和范围记录“等待响应”，绑定该次可靠响应句柄。仅同一会话最后发起的请求可更新本次提示，旧响应即使后到也不能覆盖；离开会话清除关联。不以 `command_seq`、时间、帧号或快照出现顺序关联。

- 拒绝显示本次原因，无本次检查编号。`Busy(active_metadata)` 描述占用者，不是本次受理；即使旧任务随后完成，也只能更新最近结果，不能冲掉拒绝提示。
- 受理以响应 metadata 中的会话和检查编号关联 `latest_accepted`。快照先到仍等待响应；响应先到显示已受理，等匹配快照，不借用旧状态。两者齐备直接读最新展示状态，不要求观察执行中快照。仅当结果身份也匹配本次受理时才作为本次结果展示；否则标明上次结果或暂无结果。
- 测试结果用其自身 `presentation_source.draft_content_id` 与同会话当前 `DraftConfigSnapshot.draft_content_id` 比较，不同则仅作参考并提示重测。不得用最近受理的来源覆盖旧结果来源，也不得以修订号或提交版本代替内容比较。

## 9. 状态投影

### 9.1 Inspection Actor 投影

```text
InspectionActorProjection
├── Idle
├── Running(metadata)
└── Cancelling(metadata, fixed_cancellation_reason: CancellationReason)
```

Inspection Actor 在任务状态提交后发布对应投影。App Controller 将该投影与当前模式纯组合：投影中的会话与当前模式不一致且 Actor 非 `Idle` 时，对 GUI 展示为 `BusyWithPreviousSession`。

投影发送方是 Inspection Actor，接收方是 App Controller。

投影只用于观察和 GUI 组合，不用于决定是否发送取消、是否接受检查、任务是否终止或关机是否可以继续。

### 9.2 Camera Actor 投影

```text
CameraActorProjection
├── NotStarted
├── Capturing
├── Stopping(reason: Requested | CaptureInterrupted)
└── Stopped(reason: Requested | CaptureInterrupted)
```

Camera Actor 向 App Controller 发布状态，按 `CaptureId` 关联。打开进度由前台操作表达，不是 Actor 状态。投影只供展示，取图以对应会话及帧位置的实际可用性为准。

### 9.3 AppViewSnapshot

```text
AppViewSnapshot
├── lifecycle
├── screen: Screen
│   ├── Unavailable
│   ├── Home
│   ├── Edit(EditScreenSnapshot)
│   │   ├── mode_session_id: ModeSessionId
│   │   ├── config_path
│   │   ├── draft: DraftConfigSnapshot
│   │   │   ├── draft_version: u64
│   │   │   ├── draft_content_id: DraftContentId
│   │   │   ├── scheme_id: SchemeId
│   │   │   ├── revision: u64
│   │   │   ├── name
│   │   │   ├── channels: ChannelConfig[]
│   │   │   │   └── stage_id + display_name + operator_id + enabled + parameters
│   │   │   └── decision_rule: DecisionRule
│   │   ├── latest_accepted: Option<AcceptedInspectionView>
│   │   ├── presentation_source: Option<InspectionSource>
│   │   └── optional_presentation
│   └── Production(ProductionScreenSnapshot)
│       ├── mode_session_id: ModeSessionId
│       ├── config_path
│       ├── scheme_id: SchemeId
│       ├── scheme_revision: u64
│       ├── scheme_name
│       ├── latest_accepted: Option<AcceptedInspectionView>
│       ├── presentation_source: Option<InspectionSource>
│       └── optional_presentation
├── camera_status: ChannelId → CameraSessionStatus
├── pairing_status: Option<PairingStatus>
├── inspection_status: InspectionStatus
└── command_status

CameraSessionStatus
├── device_id: String
├── capture_id: CaptureId
└── actor: CameraActorProjection

PairingStatus
├── pairing_id: PairingId
└── previews: device_id → { capture_id: CaptureId, actor: CameraActorProjection }
```

`camera_status` 按正式通道展示，`pairing_status` 仅在配对期间存在，按设备展示预览，不含 GUI 暂存分配。共用会话的两项指向同一 `CaptureId`。断流项可保留中断诊断，但不表示有效映射或可用预览；旧会话的迟到帧不能用于新会话。一次性错误只走可靠响应。

`inspection_status` 的完整类型为：

```text
InspectionStatus
├── Unavailable
├── Idle
├── Running(metadata: InspectionMetadata)
├── Cancelling
│   ├── metadata: InspectionMetadata
│   └── reason: CancellationReason
└── BusyWithPreviousSession
    ├── metadata: InspectionMetadata
    └── activity: PreviousSessionActivity

PreviousSessionActivity
├── Running
└── Cancelling(reason: CancellationReason)
```

App Controller 必须按以下规则纯组合 `InspectionActorProjection`、ApplicationLifecycle 和当前模式：

1. ApplicationLifecycle 不是 `Running` 时使用 `Unavailable`；
2. Inspection Actor 为 `Idle` 时使用 `Idle`；
3. Actor 非空闲，当前为 EditMode 或 ProductionMode，且投影 metadata 的 `mode_session_id` 与当前模式相同时，使用对应的 `Running` 或 `Cancelling`；
4. Actor 非空闲且当前为 Home，或者投影会话与当前模式不匹配时，使用 `BusyWithPreviousSession`，并保留 metadata 及其实际活动种类。

`BusyWithPreviousSession` 只表示旧会话任务仍占用唯一检查执行能力。GUI 可以展示其 metadata 和活动种类，但不得根据该投影直接发送取消或推断任务已经终止。

`command_status` 的完整类型为：

```text
CommandStatus
├── Idle
└── Executing
    ├── command_seq: u64
    └── operation: ForegroundOperation

ForegroundOperation
├── ListingSchemeChannels
├── BeginningPairing
├── StartingDevicePreview
├── StoppingDevicePreview
├── CancellingPairing
├── ApplyingEditBindings
├── EnteringEditMode
├── EnteringProductionMode
├── ReturningHome
├── ModifyingDraft
├── ExtractingColorTarget
├── ExtractingShapeTemplate
├── ValidatingDraft
├── SavingDraft
├── StartingTestInspection
└── StartingProductionInspection
```

`command_seq` 由 App Controller 在开始处理一个前台命令时生成，在同一应用运行期间单调递增且不得复用；溢出时直接 `panic`。它只标识命令状态投影的世代，不是请求关联标识，也不替代一次性响应句柄。`Shutdown` 由 ApplicationLifecycle 的 `ShuttingDown` 和 `Terminated` 表达，不进入 ForegroundOperation；ApplicationLifecycle 不是 `Running` 时 `command_status` 必须为 `Idle`。

App Controller 在 ApplicationLifecycle 为 `Running` 时开始处理一个前台命令后，必须先提交并发布对应 `Executing`，再执行可能等待的设备枚举、会话打开与回收、Scheme Manager 调用、帧读取或检查申请。立即产生 `InvalidMode` 或其他业务结果的命令也遵守该边界，但最新值通道可以跳过短暂的 `Executing`。命令等待期间处理 InspectionEvent 或发布其他状态变化时，新快照必须继续携带同一 `Executing(command_seq, operation)`；排队而尚未开始处理的命令不得改变 `command_status`。

命令成功或业务失败时，App Controller 必须先提交该命令规定的领域状态、资源和草稿快照变化，再提交并发布 `Idle`，最后完成可靠命令响应。连续命令之间的 `Idle` 快照可以被最新值通道合并，因此 GUI 可以直接观察到两个不同 `command_seq` 的 `Executing`。`command_status` 只用于展示当前前台命令，不证明命令成功、失败或完成；GUI 必须以可靠命令响应作为完成依据。

Scheme Manager 不报告进度，因此 ForegroundOperation 只表达粗粒度业务操作，不得根据耗时推断读取、解析、构建或写入等内部阶段。该投影不提供取消、截止或恢复能力；操作永久不返回时，对应 `Executing` 可以永久保持。

App Controller 将 AppState、ApplicationLifecycle、当前命令状态和组件投影纯组合为不可变 AppViewSnapshot，以替换式最新值语义发布给 GUI。发送方是 App Controller，接收方是 GUI；GUI 可以跳过中间快照。ApplicationLifecycle 不是 `Running` 时，`screen` 必须为 `Unavailable`；`Running` 中的 `screen` 必须与当前 AppState 对应。只读算子编辑目录不放入 AppViewSnapshot；该目录由启动后单独注入 GUI，只提供查询，不提供注册表或执行能力。

`DraftConfigSnapshot` 是 EditMode 当前 Draft Config 和编辑会话 `draft_version` 的完整只读值投影。为避免“完整草稿”在组件间产生不同解释，其内容结构固定为：

```text
Draft Config
├── scheme_id: SchemeId
├── revision: u64
├── name
├── channels: ChannelConfig[]
│   └── stage_id + display_name + operator_id + enabled + parameters
└── decision_rule: DecisionRule

DraftConfigSnapshot
├── draft_version: u64
├── draft_content_id: DraftContentId
├── scheme_id: SchemeId
├── revision: u64
├── name
├── channels: ChannelConfig[]
│   └── stage_id + display_name + operator_id + enabled + parameters
└── decision_rule: DecisionRule

StageConfig
├── stage_id: StageId
├── display_name: String
├── operator_id: OperatorId
├── enabled: bool
└── parameters: ParameterValue
```

其中 `display_name` 是完整 StageConfig 的必填展示值；身份、引用和执行仍只使用 `stage_id`。快照不得借用 AppState，也不得提供修改 App Controller 所持草稿的能力；实现可以使用不可变共享引用或结构共享。GUI 只持有这种不可变快照，App Controller 仍是 Draft Config 与 `draft_version` 的唯一提交者。

进入 EditMode 时发布 `draft_version = 0` 的草稿快照；`EditDraft` 或 `ModifyDraft` 成功，或 `SaveDraft` 成功并更新 `revision` 时，App Controller 必须递增 `draft_version`，根据同一提交后的完整草稿生成并提交新的 AppViewSnapshot，再按上述命令状态终止边界发布 `Idle` 并完成成功响应。最新值通道可以合并中间快照，且响应通道与快照通道不保证 GUI 的观察顺序：成功响应可能先于或后于对应版本快照被 GUI 观察到；观察到更高版本也表示该提交已被覆盖并已观察。旧快照中的 `display_name` 值可以因 GUI 引用而继续物理存活，但这不延长旧草稿版本的逻辑有效期，也不得用于提交基于旧版本的修改。

一次性响应和提取候选通过可靠通道传递。GUI 按刷新节奏从 Latest Frame Store 读取预览 Frame。`EditDraft` 成功后，GUI 收到可靠响应和版本不低于响应版本的草稿快照后才恢复编辑。

## 10. Camera Actor 会话控制消息

```text
OpenCamera(device_id) -> OpenCameraResponse

OpenCameraResponse
├── CameraCapturing
└── CameraOpenFailed(error: CameraOpenError)

CameraOpenError
├── DeviceNotFound
├── DeviceBusy
├── UnsupportedMode
└── BackendInitializationFailed

StopCamera -> CameraStopped
```

发送方是 App Controller，接收方是为本次打开创建的 Camera Actor。应用启动、查询通道和枚举设备时均不创建 Actor。

- App Controller 按设备管理会话，同一设备至多一个活动会话。每次新开分配独立的 `CaptureId` 和最新帧位置，创建唯一写入该位置的 Camera Actor，并在独立阻塞执行环境按用户所选 `device_id` 打开一次；不复用已经停止的 Actor，也不自动重试。
- `NotStarted` 收到 `OpenCamera(device_id)` 后临时取得后端资源；成功启动采集循环、提交 `Capturing` 后返回 `CameraCapturing`，不等待首帧。
- 后端必须设置并核验 MJPG、1280 × 720 和设备端 15 帧/秒。实际协商结果不符时返回 `UnsupportedMode`。
- 四类设备打开业务失败返回 `CameraOpenFailed`。Actor 必须先关闭部分初始化资源并退出；失败 Actor 不得成为活动会话、不得发布 Frame，App Controller 将预览错误关联到设备，正式提交错误关联到通道。底层 diagnostic 只写 tracing，不进入响应分类。
- 同一 Actor 在 `Capturing` 或 `Stopping` 中再次收到打开请求属于内部控制协议破坏；这不把任何 `CameraOpenError` 转换为 `panic`。内部可靠通信基础设施失效仍按通用致命边界处理。
- 活动会话的 `Capturing` Actor 收到 `StopCamera` 后进入 `Stopping`，先停止发布 Frame，再关闭采集循环和 SDK，最后提交 `Stopped` 并响应 `CameraStopped`；`Stopping` 中重复停止附着同一流程，`Stopped` 中重复停止幂等确认。
- 后端报告采集中断时，Actor 立即停止发布，使该 `CaptureId` 的采集会话和最新帧位置失效，向 App Controller 可靠发送一次 `CaptureInterrupted(capture_id)` 事件，再按 `Stopping → Stopped` 释放设备。与 `StopCamera` 重叠时共用一次停止流程。
- `CameraStopped` 表示采集循环和设备资源均已释放，且该 Actor 此后不再发布 Frame。停止预览、取消、确认或 `ReturnHome` 需回收会话时，可靠响应必须等待对应确认；关机仅在存在活动 Actor 时发送停止请求，不存在则跳过。
- 关机协调方发送停止请求时启动应用级固定 Camera 停止截止；确认与截止按协调方实际处理顺序裁决，截止先处理属于关机内部失败边界。

断流事件按 `CaptureId` 关联。App Controller 收到事件后撤销仍指向该会话的正式绑定和预览，保留中断原因并更新投影。已回收会话的迟到事件直接丢弃。事件到达前，失效会话已不可取图或复用；确认映射时以采集会话的实际有效性为准。断流事件不代替释放设备的 `CameraStopped` 确认。

Camera Actor 的采集结果和 Latest Frame Store 更新属于组件内部数据流，不是应用命令或检查消息。GUI 和 App Controller 均不向 Camera Actor 请求单帧。