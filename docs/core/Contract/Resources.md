# 资源生命周期规约

本文规定运行期资源的创建、持有、共享、转移和释放边界。整体规约索引见 [行为规约](../Contract.md)，所有权术语见 [文档通用约定](../../README.md#资源与所有权术语)。

资源的逻辑有效期与底层对象的物理存活期相互独立。组件释放自身持有的共享引用后，不得再把对应资源视为当前领域状态；其他事件、快照或 GUI 本地值持有的共享引用可以使不可变对象继续存活。

## 1. 通用约束

- 跨组件传递的 Frame、Inspection Plan、InspectionPresentation 和状态快照必须不可变，不得携带发送方内部状态的借用；
- 状态所有者必须使状态转换与资源变化在同一提交边界保持一致；
- 状态外准备产生的临时资源只有在操作成功提交后才能成为领域状态资源；
- 操作失败、申请被拒绝、消息被丢弃或事件被过滤时，未提交资源随当前操作或消息释放；
- 释放共享引用只结束当前持有者的所有权；底层对象在最后一个共享引用释放后销毁；
- 借用不得越过所属同步调用、采集回调或单次 GUI `view` 构造边界；
- App Controller、Actor 和 GUI 不得依靠对象仍然存活来推断对应模式、任务或组件仍然有效；
- 内部通信基础设施失效或既定的组件致命错误可以直接 `panic`，不要求执行可观察的业务级资源回滚。

## 2. Frame 与采集缓冲区

### 2.1 创建与发布

采集会话中，Camera Actor 是 Camera SDK 及其采集缓冲区的唯一访问者。每次成功采集后：

1. 在 SDK 允许复用或释放采集缓冲区前，将完整图像转换并复制为应用拥有的规范 Rgb8Image；
2. 复制摄像头元数据，生成应用运行期间唯一的 `frame_id`；
3. 构造不可变 Frame；
4. 取得 Frame 的共享引用并发布到 Latest Frame Store。

Frame 的图像类型和转换规则见[规范 Frame 规约](./FrameFormat.md)。Frame 不得保存对 SDK 缓冲区的借用。转换、复制、元数据构造或 Frame 构造未完成时不得发布部分 Frame。设备打开失败按封闭业务错误清理并返回；未声明的采集/关闭内部错误按通用致命错误规则处理。

### 2.2 发布后的所有权

- 已发布 Frame 的图像数据和元数据不得修改或复用；
- Camera Actor 发布后不等待消费者，也不维护待消费帧队列；
- Store、GUI 预览、检查任务、InspectionPresentation 和状态快照可以分别持有同一 Frame 的独立共享引用；
- 任一持有者释放自己的引用不影响其他持有者；
- Frame 在最后一个共享引用释放后销毁；
- Camera Actor 停止不使已经发布或固定的 Frame 失效。

### 2.3 Camera SDK 会话资源

- 应用核心持有摄像头工厂。启动、`ListSchemeChannels` 和 `BeginPairing` 均不创建 Camera Actor；枚举在独立阻塞环境进行，不开流。
- App Controller 按设备管理采集会话。同一设备至多一个活动会话，正式绑定与临时预览可以共用；每次实际打开都使用新 `CaptureId` 和新 Camera Actor，沿用固定采集模式。
- 打开失败必须关闭部分初始化资源并退出临时 Actor；失败 Actor 不进入活动状态。
- `Capturing` 中 Actor 唯一持有设备和采集循环；`Stopping` 只关闭一次；`Stopped` 已释放资源且该 Actor 不可重启，新会话使用新 Actor。

## 3. Latest Frame Store

Latest Frame Store 在应用启动时创建，按 `CaptureId` 隔离各次打开的最新值。每个位置初始为空，对应 Camera Actor 是唯一写入者；GUI 和 App Controller 只能读取。以下替换和清空规则针对单个位置。

- 每个位置只持有一个最新 Frame 的共享引用；
- 发布新帧时，以新引用原子替换旧引用，并释放 Store 对旧帧的引用；
- 替换不得修改旧帧，也不得等待仍持有旧帧的消费者；
- 读取时必须匹配当前有效的 `CaptureId`，只返回该位置最新 Frame 的独立共享引用；不匹配、位置失效或尚未发布时均视为无帧；
- Camera Actor 进入 `Stopping` 后不得再更新 Store；迟到的采集结果必须丢弃；
- 每次打开都分配新的空位置。采集中断或会话结束时使原位置失效，迟到的更新不能写入新位置；
- 关机资源释放阶段清空并释放 Store。该操作只释放 Store 自己的引用，不使其他合法持有者的 Frame 失效。

## 4. GUI 预览 Frame

高频预览 Frame 不进入 AppViewSnapshot。GUI 按自身刷新节奏从 Latest Frame Store 读取，并使用替换式最新值语义。

配对预览按 `pairing_status` 中的当前配对和设备定位会话，正式预览按 `camera_status` 中的通道定位会话。只读算子编辑目录也不进入快照，只作为 GUI 查询资源。

- GUI 每个预览位置最多持有一个当前预览 Frame 的共享引用，不建立预览历史队列；
- 读取到新的 `frame_id` 时，以新引用替换旧引用并释放旧引用；
- 仅同一 `CaptureId` 且 `frame_id` 未变化时可继续使用已有引用；换源、解绑或预览结束时立即清除该位置的旧缓存；
- Store 为空时，GUI 释放本地预览引用并展示无预览帧；
- GUI 退出或不再提供预览界面时释放本地预览引用；
- 预览引用与检查固定引用互不转移，也互不影响。

## 5. 模式状态资源

App Controller 唯一持有 AppState、正式映射（`ChannelId` → 采集会话）及独立于模式资源的临时配对上下文。映射不写入产品方案。

| AppState | 持有的模式资源 |
| --- | --- |
| Home | 不持有配置路径、配置、草稿、方案、展示对象、`ModeSessionId`、绑定或摄像头会话 |
| EditMode | `ModeSessionId`、配置路径、Draft Config、已提交的通道绑定和摄像头会话、最近受理投影、可选 InspectionPresentation 及其来源 |
| ProductionMode | `ModeSessionId`、配置路径、已加载配置、不可变生产 Inspection Plan、本次通道绑定和摄像头会话、最近受理投影、可选 InspectionPresentation 及其来源 |

### 5.1 进入模式

Home 上的生产配对可临时持有来源路径和预览会话，不属于 Home 模式资源。进入编辑前须先取消该配对。编辑入口在状态外读取、解析和校验方案，成功后提交新 `ModeSessionId`、草稿和空映射，失败保留 Home。

- `BeginPairing` 成功后建立唯一临时上下文，使用新的 `PairingId`，来源为 Home 的 `Production(config_path)` 或 EditMode 的 `Edit(mode_session_id)`。GUI 持有候选路径、通道查询结果、枚举结果和暂存分配。切批保留暂存，刷新或换方案先取消再重建并清除暂存。迟到响应不得将旧选择带入新会话。
- `StartDevicePreview` 复用有效会话或打开设备。`StopDevicePreview` 只释放该设备的临时占用；`CancelPairing` 结束配对并释放全部临时占用。仅临时占用的设备须停止并等待释放，不停用正式绑定。
- `ApplyEditBindings` 校验草稿版本，`EnterProductionMode` 重读并校验方案、构建完整 Plan。完整映射每通道恰一项，设备不得重复，仅编辑可显式离线。复用有效目标会话，只打开缺少的设备。
- 成功时原子替换正式映射并结束配对；生产同时提交新模式、`ModeSessionId`、配置和 Plan。等待多余会话释放后才响应。失败只回收本次新增资源，保留配对及仍有效的旧绑定和预览。
- 删除编辑通道时立即移除该路绑定并回收关联会话，包括其临时预览。断流独立使对应会话、绑定和最新帧失效，不由回滚恢复；重开须人工重选。其他设备不受影响。

只有已提交映射可用于提取和检查。按通道读取时须匹配映射指向的有效 `CaptureId`；复用或交换设备时可直接取目标会话已有的最新帧，不得沿用通道旧源缓存。

### 5.2 离开模式

`ReturnHome` 先结束配对，停止全部临时和正式会话并等待设备释放，清空 Store，再提交 Home、释放模式资源，最后通知取消旧 `ModeSessionId` 的检查并响应。已在 Home 也须先完成配对回收，但不发送检查取消；无配对时重复返回无副作用。

回收会话不影响已固定的 FrameSet 和执行方案。关机顺序见第 12 节。

进入 `ShuttingDown` 后，原 AppState 不再是有效业务状态。App Controller 只为推进关机而暂时持有其资源，并在关机资源释放阶段统一释放，不必先转换为 Home。

## 6. Draft Config 与配置临时资源

跨组件所称完整草稿及其只读投影使用同一内容结构：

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

`display_name` 是完整 StageConfig 的必填展示值；它不替代 `stage_id` 的身份和引用职责。

- EditMode 同时维护[草稿内容标识](./SchemeAndOperators.md)，随内容变更提交，保存不变，离开会话时释放；
- Draft Config 和编辑会话 `draft_version` 由 EditMode 唯一持有，是当前草稿内容与提交版本的唯一权威可变状态；`draft_version` 不进入配置文件；
- 编辑屏幕投影携带当前 Draft Config 和 `draft_version` 的完整不可变值快照，GUI 可以独立持有旧快照，但不得通过快照修改草稿；
- 草稿快照可以使用不可变共享引用或结构共享实现，不要求每次深拷贝，但不得借用 EditMode 内部状态，也不得与可变 Draft Config 形成可变别名；GUI 只能持有不可变快照，App Controller 仍是 Draft Config 与 `draft_version` 的唯一提交者；
- 修改草稿采用候选值先校验、单个 DraftMutation 后提交；`SetStageDisplayName` 必须先定位目标阶段，目标不存在时即使名称无效也先返回 `stage.not_found`，定位成功后才校验名称；成功时只修改目标名称，Draft Config 与只递增一次的 `draft_version` 全有或全无地提交，失败不得改变二者或发布部分草稿快照；
- 进入 EditMode 时发布 `draft_version = 0` 的草稿快照；成功修改草稿，或成功保存并更新 `revision` 时，App Controller 必须递增 `draft_version`，并根据同一提交后的 Draft Config 和版本生成新的编辑屏幕投影；可靠成功响应与对应版本快照不保证 GUI 观察顺序，观察到更高版本也表示目标提交已被观察；
- 修改、校验和测试检查不写配置文件，也不创建或修改生产方案；
- 测试检查的方案构建输入来自命令处理边界上的当前草稿快照；后续草稿修改不影响已接受任务；
- 返回 Home 或关机资源释放时，EditMode 释放 Draft Config 和 `draft_version`；已经发布且仍被 GUI 持有的不可变草稿快照可以独立存活，直至对应 `AppViewSnapshot` 引用被替换或释放；旧快照可延长其中 `display_name` 值的物理存活期，但不得延长旧草稿版本的逻辑有效期，也不得绕过 `draft_version` 的乱序观察协议；
- 配置读取结果、解析中间值、部分构建结果和待保存配置均为同步操作的临时资源，失败时不得进入 AppState。

保存草稿时：

1. 保存提交前构建的 Inspection Plan 只属于当前保存命令，不进入 EditMode；
2. 临时文件在原子替换成功前属于保存事务资源；
3. 保存失败时释放构建出的方案及保存临时资源，内存草稿、`draft_version` 和原文件保持未提交状态；
4. 原子替换成功后，内存草稿的 `revision` 和编辑会话 `draft_version` 在同一命令完成边界同步为已提交值；
5. 构建出的方案在保存命令结束时释放，不成为生产方案。

保存成功后，同一运行环境中的后续读取可见原子替换后的文件。保存器无需额外同步文件或目录。

### 6.1 颜色目标候选与固定 Frame

`ExtractColorTarget` 在通过生命周期、模式和版本守卫后，从目标通道已绑定的采集会话取得最新 Frame 的独立共享引用。现有阶段来源继续校验阶段和算子，并固定权威草稿中的 ROI；新增阶段来源固定请求携带的显式 ROI。两种来源都与会话、版本和候选 StageId 一起构成本次测量输入。Store 后续替换 Frame 不改变该来源。

- App Controller 在阻塞测量和完成后复核期间临时持有固定 Frame；任一失败或复核不匹配均释放该引用；
- 成功响应把唯一候选值及其 Frame 共享引用转移给 GUI，App Controller 不保留候选副本；响应被丢弃时随响应释放；
- GUI 候选引用独立于当前预览引用，必须用于候选来源预览；Latest Frame 更新只替换普通预览，不替换或清除候选；
- 用户取消、确认应用成功或失败、版本、会话或所属表单与提取来源不再匹配、阶段删除或改算子、返回 Home、关机或 GUI 退出时，GUI 必须清除候选并释放 Frame 引用；
- 候选不进入 Draft Config、AppViewSnapshot、DraftConfigSnapshot、InspectionPresentation、最近检查结果或配置文件；它不因物理存活而成为领域状态；
- 新增颜色确认只填表，已有阶段确认只通过一次既有 `ReplaceStageParameters` 提交 target，提交后草稿资源继续遵守既有 `draft_version` 和快照协议，候选自身不转移进草稿。

进入 `ShuttingDown` 时 GUI 候选立即失去逻辑有效性并应释放；核心关机不等待遗留 GUI 引用的物理销毁，但该引用不得再触发业务操作。

### 6.2 轮廓模板候选与固定 Frame

`ExtractShapeTemplate` 固定命令边界的 ModeSessionId、`draft_version`、目标通道、显式来源 ROI/阈值和该通道最新完整 `Shared<Frame>`。App Controller 只在阻塞提取及完成复核期间持有资源；成功响应将 `ShapeTemplateCandidate`（固定 Frame、不可变 ShapeTemplate、有效边缘摘要和边界过滤统计）转移给 GUI 且不保留副本。候选不进入草稿、配置文件、AppViewSnapshot、DraftConfigSnapshot 或 InspectionPresentation。
候选的 `ShapeTemplateBounds` 是模板/栅格化 ROI 左上角为原点的闭区间 u16 min/max 摘要，随候选值持有；它不是固定 Frame 坐标或 inspection Visualization PixelRect，不进入检查图元资源。

GUI 本地取消、迟到响应、模式、会话、版本、所属表单或提取来源变化、应用成功或失败、ReturnHome、关机和退出均释放候选 Frame 与模板。GUI 取消不终止已开始的有界阻塞任务。NewStage 模板仅随确认的单个 InsertStage 转移进草稿；ExistingStage 模板仅随单个 ReplaceStageParameters 转移。提取临时图像和缓冲不跨命令缓存。

正常完成或失败的 Presentation 持有固定 FrameSet、对应 outcome 和从该任务固定 Plan 克隆的 `PresentationStageIdentity[]`；身份按 Plan 顺序保存 ChannelId、StageId 和 display_name。后续草稿或生产快照变化不改变它。Core 的图元为 CPU 纯值且只随该 Presentation 固定 Frame 存活，不跨任务缓存；Failed 或 Cancelled 不持有部分 stage_outputs、测量、缺陷或图元。

## 7. Inspection Plan

Inspection Plan 由 Scheme Manager 从有效配置完整构建，是不可变的跨组件资源。部分构建结果不得作为 Inspection Plan 发布。

Plan 的每个可执行阶段克隆并固定构建时的 `stage_id` 与 `display_name`。`display_name` 只作为展示身份；后续草稿名称修改或配置文件变化不得改变已构建 Plan，也不得改变已接受任务所见的展示身份。引用、输出关联和执行裁决继续只使用 `stage_id`。

### 7.1 生产方案

- ProductionMode 持有生产方案的共享引用；
- 发起生产检查时，申请取得独立共享引用；
- 申请返回 `Busy` 时只释放申请引用，ProductionMode 继续持有生产方案；
- 返回 Home 或关机释放 ProductionMode 时，释放模式引用；已接受任务持有的引用继续有效。

### 7.2 测试方案

- 测试方案在 `StartTestInspection` 命令中根据当前草稿临时构建；
- 完整校验成功的草稿无法构建为完整 Inspection Plan 时，释放构建临时资源并直接 `panic`，不得提交检查申请；
- 申请被拒绝时，申请引用释放；没有其他持有者时方案随之销毁；
- 申请成功后，方案只由对应任务相关持有者继续持有，不进入 EditMode。

生产方案和测试方案均不得使用空引用表示缺少方案，但其可执行阶段列表可以为空。Inspection Actor 和 Inspection Worker 不构建或组装方案。

## 8. 检查申请与任务上下文

### 8.1 提交前

App Controller 完成模式级准备后，逐路读取本次操作所需的最新 Frame，按 `ChannelId` 固定为不可变 FrameSet：

- 任一路无帧时释放已取得的引用并返回 `NoFrame(channel_id)`，不构造或提交检查申请；
- Inspection Actor 不再次读取 Latest Frame Store；
- 后续发布的新帧不影响该申请或已接受任务；
- SubmitInspection 独立持有 FrameSet 和本次执行方案 的共享引用；
- 申请返回 `Busy` 时，申请及其共享引用随响应处理结束而释放。

### 8.2 接受与运行

Inspection Actor 在 `Idle` 接受申请后创建完整任务上下文：

```text
InspectionTaskContext
├── InspectionMetadata
├── pinned_frame_set: FrameSet
├── pinned_plan: Shared<ChannelPlan> | Shared<InspectionPlan>
├── CancellationSignal
├── execution timer
├── optional cancellation timer
└── attached shutdown waiters
```

- Actor 向 Worker 提交 metadata、FrameSet、执行方案和取消信号；Actor 与 Worker 分别持有执行期间所需的独立引用；
- Worker 成功接受任务后，Actor 才将任务上下文提交为 `Running`；
- 申请成功响应中的 InspectionMetadata 是不可变值，不向 App Controller 转移任务资源，也不得被用作任务状态的第二可信来源；
- Worker 提交失败属于内部通信基础设施失效，直接 `panic`，不定义业务级回滚。

CancellationSignal 是单任务、协作式同步资源：

- Inspection Actor 持有触发端，Worker 和 Inspection Core 只持有观察端；
- 只有 Inspection Actor 可以设置取消状态，Worker 和 Inspection Core 不得复位或替换该状态；
- 信号不得存入全局状态，也不得跨任务复用；
- 任务结束后，Actor 与 Worker 分别释放自身句柄；最后一个句柄释放后销毁信号。

### 8.3 取消期间

进入 `Cancelling` 时保留完整运行上下文，并增加固定取消原因和取消截止时间：

- 首次取消设置现有 CancellationSignal，不创建第二个任务上下文；
- 重复取消不覆盖原因、不延长截止时间，也不增加 FrameSet 或执行方案 的持有副本；
- 关机等待者只附着到当前取消流程，不取得任务资源所有权；
- `Cancelling` 持续到收到当前 `inspection_id` 匹配的 Worker 终止输出；系统不强制终止 Worker 线程。

### 8.4 任务终止

Worker 对每个已接受任务只产生一个终止输出，并在执行结束后释放自身持有的 FrameSet、执行方案和执行资源。Inspection Actor 处理输出时：

- 不匹配、过期或 Actor 已为 `Idle` 的输出整体丢弃，并释放其中的核心输出或错误载荷；
- `Running` 中匹配的 `Completed` 或 `Failed` 先构造独立的领域事件，再撤销或失效任务计时器、释放 Actor 的任务上下文并进入 `Idle`；
- `Cancelling` 中匹配的任一终止输出只证明当前检查任务执行已经终止，Completed 的核心输出和 Failed 的错误均被释放，不构造正常结果或失败展示；
- 取消完成后撤销或失效全部任务计时器，释放 Actor 的任务上下文并进入 `Idle`；
- 附着的关机等待响应只在任务资源已释放且 Actor 已进入 `Idle` 后完成；
- 因 Timeout 取消时，只发布不携带 Frame 或 InspectionPresentation 的 InspectionTimedOut；ReturnHome 或 Shutdown 取消不发布领域事件；
- Actor 在匹配 WorkerOutcome 之前先处理适用的取消截止消息时直接 `panic`。

过期计时器消息只携带标识，不持有任务 FrameSet 或执行方案；撤销失败但可通过标识判定为过期的计时器消息必须被忽略。

Inspection Core 的阶段中间值和算子临时资源只由当前 Worker 调用持有，不进入 Actor、AppState 或全局缓存。正常完成时只有 InspectionCoreOutput 随终止输出转移；失败或取消时释放全部中间值。

## 9. Worker 输出与领域事件载荷

- WorkerOutcome 的业务载荷由 Worker 转移给 Inspection Actor；发送后 Worker 不再访问该载荷；
- Actor 丢弃 Completed 或 Failed 输出时必须同时释放对应的 InspectionCoreOutput 或 InspectionError；
- 正常完成或失败事件一经构造，必须能够独立于 Actor 的任务上下文继续存活；
- Inspection Actor 发送领域事件后不保留事件或 InspectionPresentation 的领域副本；
- App Controller 按[生命周期、模式、会话、检查身份与受理展示状态](./Messages.md#8-领域事件过滤)过滤领域事件；被过滤事件的全部载荷随事件释放；
- 请求响应、关闭确认和关机等待响应不属于模式领域事件，不适用模式事件过滤规则。

## 10. InspectionPresentation

InspectionPresentation 是不可变展示对象，其结构为：

```text
InspectionPresentation
├── metadata: InspectionMetadata
├── frame_set: FrameSet
├── stage_identities: PresentationStageIdentity[]
└── outcome
    ├── Completed(InspectionResult)
    └── Failed(InspectionError)
```

Presentation 是正常完成或执行失败的检查身份、关联 Frame 和展示载荷的唯一组合边界。InspectionResult 和 InspectionError 不重复携带 InspectionMetadata。

### 10.1 创建与转移

- Inspection Actor 只在 `Running` 中处理匹配的 Completed 或 Failed 输出时构造 InspectionPresentation；
- Presentation 取得关联 FrameSet 的独立共享引用，因此 Actor 随后释放任务引用不会使展示帧失效；
- Actor 通过领域事件将 Presentation 转移给 App Controller，不在 Actor 状态中保留副本；
- 超时、返回 Home 或关机取消均不构造 Presentation。

### 10.2 领域所有权与替换

App Controller 当前模式的 `optional_presentation` 是最近一次检查展示的唯一领域真值：

- `latest_accepted` 仅保留最近受理的不可变 metadata、来源与展示状态，不持有任务、Plan 或 Frame。申请遭拒时释放本次准备的来源；下次受理替换这组投影，不清除结果；
- 通过过滤的完成或失败事件使 App Controller 原子替换当前 Presentation 和 `presentation_source`。后者独立保留该次有序通道身份、名称和测试内容标识，不从后续受理或当前草稿重建；
- 替换时释放 AppState 对旧 Presentation 及关联 FrameSet 的共享引用；其他旧快照仍可使对象继续存活；
- 未通过过滤的事件不改变两组投影，释放事件载荷；
- InspectionTimedOut 不替换现有 Presentation；
- 发起新检查、修改草稿、校验草稿或保存草稿不清除现有 Presentation；
- 返回 Home 或关机资源释放时，App Controller 释放最近受理投影、Presentation 和对应来源。

展示规则：成功且存在可视化数据时在关联帧上显示标记；成功但没有可视化数据时显示关联帧和文字结果；失败时显示关联帧和错误。

## 11. 状态投影与 AppViewSnapshot

Actor Projection 和 AppViewSnapshot 是不可变最新值资源：

- Actor Projection 不得持有任务 Frame、Inspection Plan、CancellationSignal、计时器或响应句柄；
- App Controller 将领域状态、当前命令状态和组件投影纯组合为 AppViewSnapshot；组合过程不产生副作用；

只读算子编辑目录不属于 AppViewSnapshot。
- AppViewSnapshot 不得借用 AppState，可以持有独立值或不可变共享引用；编辑屏幕中的 DraftConfigSnapshot 必须是包含 `draft_version` 的完整草稿值投影；

OperatorEditorCatalog 必须由已验证注册表纯构造，并只能以只读共享引用交给 GUI，不得回流为注册表或执行对象；
- App Controller 的发布边界只保留最新快照，被替换或被跳过的快照释放其引用；
- GUI 收到快照后以替换方式更新本地值，不积压快照历史；
- GUI 只在单次 `view` 构造中借用本地快照；
- GUI 持有旧快照可以延长 DraftConfigSnapshot、InspectionPresentation 和其关联 FrameSet 的物理生命周期，但不得延长旧草稿、旧模式或旧会话的逻辑有效期；

只读算子编辑目录也必须保持不可变，且不得含执行能力。
- 一次性命令响应不进入可跳过的快照，高频预览 Frame 也不进入完整快照；
- `command_status` 是不持有命令响应句柄、Scheme Manager 临时资源或检查申请资源的纯值投影；`command_seq` 只标识投影世代；
- 发布方关闭和 GUI 退出时，各自释放持有的最新快照。

## 12. 组件资源与关机释放顺序

优雅关机严格按以下资源依赖顺序执行：

1. 结束配对，等待全部临时和正式 Camera Actor 停止；每个 Actor 进入 `Stopping` 后停止发布 Frame，停止采集循环并关闭 Camera SDK，最后进入 `Stopped`。无活动会话则跳过停止等待；
2. 摄像头停止后，Inspection Actor 取消当前任务或确认已经 `Idle`；任务终止后释放任务上下文和计时器资源；
3. 任务为 `Idle` 后关闭 Inspection Worker 和各 Actor；关闭确认表示任务入口、内部计时器、通信资源和对应执行线程已经释放；
4. App Controller 释放原 AppState 及其模式资源，清空并释放 Latest Frame Store，关闭状态投影发布边界并释放其他核心应用运行期资源；
5. 提交 ApplicationLifecycle 的 `Terminated`，完成关机等待者。

Camera 停止、Inspection Worker 关闭和各 Actor 关闭分别使用应用级固定截止。对应确认与截止以关机协调方的实际处理顺序裁决：先处理确认则该操作完成，先处理适用截止则直接 `panic`。同一关闭阶段内无依赖的组件可以并行关闭，但不得颠倒上述资源依赖。

`Terminated` 不等待 GUI 本地快照、预览 Frame 或其中不可变共享对象物理销毁。GUI 在替换或退出时释放本地引用；这些引用从进入 `ShuttingDown` 起不再具有业务逻辑有效性，也不得允许 GUI 继续执行业务操作。

组件关闭失败、内部通信基础设施失效、取消宽限期耗尽或组件关闭截止先于确认被处理时直接 `panic`；`panic` 不是资源正常释放完成或 `Terminated` 的替代状态。

## 13. 资源生命周期不变量

1. 已发布 Frame、Inspection Plan、InspectionPresentation 和状态快照始终不可变。
2. Camera SDK 缓冲区的借用不得进入 Frame。
3. 每个 `CaptureId` 的 Camera Actor 是对应最新帧位置的唯一写入者，且进入 `Stopping` 后不得再写入。
4. Latest Frame Store 和 GUI 均不积压 Frame。
5. App Controller 是 AppState 及模式资源的唯一领域所有者。
6. 状态外准备失败不得改变原状态或其已提交资源。
7. 每个被接受的检查在 Worker 终止前固定 FrameSet 和本次执行方案。
8. `Running` 和 `Cancelling` 均持有完整任务上下文并拒绝新任务。
9. 每个被接受的任务最终必须释放 Actor 和 Worker 持有的 FrameSet、执行方案、取消及计时器资源，或因致命错误终止进程。
10. InspectionPresentation 的领域真值只存在于当前模式状态；GUI 快照不是第二状态所有者。
11. 过期 Worker 输出、计时器消息和领域事件不得恢复已释放资源或改变当前资源所有权。
12. ApplicationLifecycle 只有在核心运行组件停止且核心应用所有者已按关机顺序释放其运行期资源后才能进入 `Terminated`；GUI 本地不可变共享引用的物理存活不阻止该转换。
13. Camera 停止、Inspection Worker 关闭和各 Actor 关闭必须在对应应用级固定截止前由关机协调方处理到确认，否则直接 `panic`。
14. 颜色目标候选只由可靠响应转移给 GUI，固定来源 Frame 不受 Latest Frame 更新影响；候选不得成为草稿、快照或 Presentation，所有取消、应用、模式变化和关机路径必须释放持有者的引用。
15. `shape_template_match` 的解码模板构建后不可变，不持有原文本、Frame、GUI 对象或外部路径；Inspection Plan 持有该模板，任务经固定 Plan 共享读取并在任务终止时释放自身引用。图像、距离图、候选和反向标记仅属于当前调用；最大输入的保守临时内存为 18,624,512 bytes，公式见[具体算子规约](../Operators/ShapeTemplateMatch.md#6-取消资源与所有权)。最后一个 Plan 引用释放后模板销毁。
