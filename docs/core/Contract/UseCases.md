# 用例与命令规约

本文按触发条件、处理顺序和完成边界描述端到端用例。整体规约索引见[行为规约](../Contract.md)。

App Controller 按命令接收顺序串行处理应用命令。可能阻塞的 Scheme Manager 操作在独立执行环境中完成，App Controller 异步等待期间可以处理 InspectionEvent 和维持 GUI 状态发布，但不得开始处理后续应用命令；后续命令包括 ReturnHome 和 Shutdown 均保持排队。当前实现不为该等待设置截止时间，操作永久不返回时，当前命令及其后的命令可以永久等待，但不得阻塞 GUI、Actor 或异步运行时执行线程。模式切换仍是不可中断的原子提交：准备期间保持原状态，全部准备成功后一次性提交新状态，失败时释放未提交资源。

除重复关机请求外，ApplicationLifecycle 不是 `Running` 时，应用命令按生命周期规则拒绝。ApplicationLifecycle 为 `Running`、但命令与当前 AppState 不匹配时，统一返回携带命令、实际模式和允许的模式集合的 `InvalidMode`；Home 中返回主页也有效，有配对时先回收，无配对时幂等成功。状态不匹配时不执行命令内容。ApplicationLifecycle 为 `ShuttingDown` 时，重复关机请求附着到当前关机流程。

ApplicationLifecycle 为 `Running` 时，App Controller 开始和结束前台命令必须按消息规约发布 `Executing(command_seq, operation)` 和 `Idle`。该投影只用于 GUI 展示，不改变命令串行顺序，也不替代可靠命令响应。

## 1. 启动应用

- **处理过程**：创建非设备核心组件、初始为空的 Latest Frame Store，并由应用核心持有摄像头工厂；不得创建 Camera Actor、枚举或打开设备、等待首帧。
- **成功结果**：Home 与 `ApplicationLifecycle::Running` 在非摄像头组件准备完成后提交；`StartedApplication` 向 GUI 提供 App Controller、快照、Latest Frame Reader 和只读算子目录，不提供摄像头工厂。
- **失败结果**：非摄像头核心组件初始化的未声明内部失败按通用致命错误规则处理；无设备不影响启动。
- **资源变化**：启动后的 Home 无配对上下文和采集会话。候选路径、暂存分配及最近连接错误属于 GUI 本地状态。

### 1.1 选择通道和设备

生产前，GUI 在 Home 发送 `ListSchemeChannels(config_path)`。Scheme Manager 读取并校验产品方案，按方案顺序返回通道 ID 和展示名。该查询不构建 Plan、不打开设备，也不在 Home 留存产品数据。失败返回 `ConfigLoadFailed` 或 `ConfigInvalid`。编辑时直接使用草稿快照中的通道。

配对是 Home 或 EditMode 上的工作空间，不切换模式。App Controller 至多持有一个配对上下文，GUI 暂存分配，不按名称、序号或上次选择自动配对。命令结果和一次性错误均走可靠响应。

1. GUI 发送 `BeginPairing(source)`，Home 使用 `Production(config_path)`，EditMode 使用 `Edit(mode_session_id)`。Controller 在独立阻塞执行环境枚举设备，不开流、不自动重试。成功建立上下文，返回 `PairingStarted(pairing_id, devices)`，每次使用唯一 `PairingId`，设备按后端顺序列出 `CameraDeviceSummary { device_id, display_name }`。失败返回 `EnumerationFailed`，不建立上下文。
2. `StartDevicePreview(pairing_id, device_id)` 复用该设备的活动采集会话，否则按固定模式打开，成功返回 `PreviewStarted(capture_id)`，不等待首帧。打开失败返回 `PreviewUnavailable(device_id, reason)`，不影响其他设备和配对。
3. `StopDevicePreview(pairing_id, device_id)` 只释放临时占用，无正式绑定时等待该采集停止，返回 `PreviewStopped`。同一有效上下文和设备重复启动或停止均幂等；已在预览时返回原 `CaptureId`。可逐台组合、分批预览，切批保留暂存。
4. `CancelPairing(pairing_id)` 结束配对，等待回收临时资源后返回 `PairingCancelled`。GUI 清除暂存，保留仍有效的正式绑定，不回滚草稿。刷新或换方案先取消再开始；Home 配对期间进入编辑也须先取消。

**守卫。** 先检查生命周期、模式，再检查配对身份和来源。已有配对时再次开始或从 Home 进入编辑返回 `PairingInvalid(AlreadyActive)`；携带 `pairing_id` 但无当前配对或 ID 不符时返回 `PairingInvalid(StalePairing)`，旧 ID 不适用幂等规则；来源与模式、编辑会话或生产路径不符返回 `PairingInvalid(SourceMismatch)`。启动和停止预览只接受本次枚举的设备或仍有有效正式绑定的设备，否则返回 `PairingInvalid(UnknownDevice)`。

**整批确认。** GUI 可先显式停止多余临时预览。编辑和生产均按以下顺序处理：

1. 通过上述守卫后，编辑核对草稿版本，生产重读方案并构建 Plan，再校验完整目标映射 `assignments`。每个当前通道恰一项 `ChannelAssignment { channel_id, device_id: Option<String> }`，不得多出通道；仅编辑可用 `None` 显式离线。指定的设备 ID 须非空、互不重复，且属于本次枚举或仍有效的正式设备。未知设备等映射错误返回带通道和原因的 `BindingInvalid`，不打开设备。
2. 只复用采集身份匹配且仍在 `Capturing` 的目标会话，按通道顺序补开缺少的设备。每次打开用唯一 `CaptureId` 隔离最新帧。提交时复核每个目标会话的实际有效性。打开失败或提交前目标采集中断返回 `CameraUnavailable(channel_id, reason)`，不自动替换设备、分辨率或采集模式。
3. 全部就绪后原子提交正式映射及目标模式状态，结束配对，等待回收多余会话并发布快照后响应。不等待首帧；`ChannelId` 指向目标会话，可立即读取其已有最新帧，不沿用原设备残帧。只有正式映射可用于提取和检查，切换不影响已固定输入。
4. 确认失败不提交部分映射，只回收本次新增资源，保留原模式、配对、暂存及仍有效的旧绑定和预览，可修正后重试。

## 2. 进入编辑模式

App Controller 在无配对的 Home 接收 `EnterEditMode(config_path)`，读取并校验产品方案，创建草稿，提交新的 `ModeSessionId`、`draft_version = 0` 和空设备会话集合。读取或校验失败时返回 `ConfigLoadFailed` 或 `ConfigInvalid`，保持 Home。离线时仍可编辑、校验和保存。

编辑配对沿用原会话和草稿。GUI 可暂存换机、互换和解除，用 `ApplyEditBindings(pairing_id, expected_draft_version, assignments)` 整批确认。版本不符返回 `DraftVersionConflict(expected, actual)`。成功返回 `EditBindingsApplied(bindings)`，按草稿顺序只列生效的 `CameraBinding`，不改变草稿及版本。完整测试须有全部所需通道的正式绑定。

增删通道是独立的[草稿操作](#5-修改配置草稿)。取消配对不恢复已删通道或已中断的绑定。重建同一 `ChannelId` 仍须重新选择设备。

颜色目标和轮廓模板提取只固定目标通道的最新帧。已有阶段按 `StageId` 确定所属通道，新阶段显式指定 `ChannelId`。候选归属包括目标通道，确认时沿用原有会话、草稿版本及候选身份校验，不能把另一通道的候选应用到当前阶段。

## 3. 进入生产模式

GUI 在 Home 提交 `EnterProductionMode(config_path, pairing_id, assignments)`。核对配对身份和来源路径后，重新读取并校验产品方案，构建不可变生产 Plan。读取或校验失败返回 `ConfigLoadFailed` 或 `ConfigInvalid`。以本次读取结果为准，按 1.1 整批确认，全部方案通道须同时有可用采集会话。成功一并提交新的 `ModeSessionId`、生产方案和正式映射，返回 `EnteredProductionMode(mode_session_id)`；失败释放本次临时 Plan，保持 Home 和原配对。

### 3.1 采集中断与恢复

采集中断独立于配对提交或取消。该会话立即停止发布、清空最新帧并关闭设备，关联预览失效；如有正式绑定也立即失效，保留通道和中断原因供展示。模式不变，其他设备继续采集，已固定输入不变。系统不自动重连，须人工重选；编辑可重新确认映射，生产须返回 Home 全量重配。

## 4. 返回主页

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：任意 AppState。
- **输入**：无。
- **处理过程**：结束配对并清除暂存，即使已在 Home 也须回收临时预览。停止并等待全部 Camera Actor 释放设备，清空 Latest Frame Store，再提交 Home、释放本次绑定及其他模式资源。仅离开编辑或生产时发送旧 `ModeSessionId` 的检查取消通知。
- **成功结果/完成边界**：Home 已提交且设备已释放；可靠响应只在该边界后完成，不等待检查取消结束。
- **并发关系**：检查事件和 ReturnHome 按 App Controller 顺序裁决；Home 后旧会话事件不得更新展示。

## 5. 修改配置草稿

本节不改变只读算子目录职责；目录仅用于 GUI 编辑辅助，草稿修改仍由 App Controller 独占。

本用例所称完整草稿及其快照使用同一结构：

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
├── editors: Map<StageId, EditorValues>
└── decision_rule: DecisionRule

StageConfig
├── stage_id: StageId
├── display_name: String
├── operator_id: OperatorId
├── enabled: bool
└── parameters: ParameterValue
```

`display_name` 只用于展示；阶段身份、引用和执行裁决仍使用 `stage_id`。App Controller 是草稿和 `draft_version` 的唯一提交者，GUI 只持有完整不可变快照。当前阶段名称编辑只提交单个 `SetStageDisplayName`，名称定位与提交边界见配置、方案与算子规约。GUI 的 `EditFormState.display_name` 只是本地输入副本，权威值始终来自最新 `DraftConfigSnapshot`；阶段名称提交与其他草稿修改共用同一单次 `EditDraft` 在途锁和响应/快照协调。实际离开会话或进入关机后，GUI 清除原会话的输入、错误、引用选择和表达式本地状态；新编辑会话从权威快照建立表单。

### 编辑对象与未提交输入

GUI 按编辑会话、面板、目标对象和提交单元保存本地输入。通道和已有阶段使用 `ChannelId`、所属通道及 `StageId`，新建使用所属上下文和本地表单代次；名称、参数和整件判定分别管理。编辑路径、观察来源、结果通道互相独立。折叠、隐藏、切换画面、查看结果或出入同会话配对不替换表单。

切换通道或阶段（含新建）、删除对象或替换算子前，仅对将被替换且有未提交输入或待确认候选的表单列明对象和影响，提供：

- **先提交**：留在原对象逐项确认或提交。每次草稿提交均须收到可靠成功响应和同会话不低于返回版本的快照；仅填表不算已提交。全部处理完再复核目标并继续。校验、提交或保存失败停在原处，不清空输入，不回滚已成功的独立提交。
- **明确放弃**：只放弃受影响的输入和候选，再继续原操作；不撤销已提交草稿。删除仍须说明阶段、绑定及引用影响。
- **取消切换**：保留路径、输入和仍有效的候选，不发起替换操作。

返回主页或关闭窗口前对全部待替换表单执行同样协调，再独立处理草稿未保存确认；取消退出不发离开命令。校验、测试和保存只读取已提交草稿，不隐式提交或清空输入。快照刷新仅同步未编辑字段及已确认提交项，无关提交保留其他输入、失效引用和错误。若本地输入所依据的字段或对象已变化，提示冲突并由用户核对，不自动覆盖、改投同名对象或重试。

### 单次草稿提交

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：EditMode。
- **输入**：GUI 通过 `EditDraft` 发送 `expected_draft_version` 和 `EditRequest`。应用适配器将请求转换为单个 `DraftMutation`。兼容命令 `ModifyDraft` 直接接收版本和单个 `DraftMutation`。
- **处理过程**：
  1. 确认当前 AppState 为 EditMode；
  2. 比较 `expected_draft_version` 与当前 `draft_version`；不一致时停止并返回 `DraftVersionConflict(expected, actual)`；
  3. 基于当前草稿形成只包含该 mutation 的候选值；对于 `SetStageDisplayName { stage_id, display_name }`，必须先按 `stage_id` 定位目标，目标不存在时立即返回 `stage.not_found`，即使名称本身无效也不得提前校验名称；
  4. 按 mutation 类型执行字段级校验；目标名称只在成功定位后按阶段展示名称规则校验，并使用 `StageLocation::DisplayName`；该位置由 GUI 映射到独立的 `StageErrorArea::DisplayName`，仅在名称控件附近展示；
  5. 校验成功后，原子提交候选 Draft Config 和递增后的 `draft_version`。`RemoveChannel` 在同一边界移除该通道的正式绑定，使关联采集的预览和最新帧位置失效，并请求停止该采集；
  6. 按提交后的草稿和映射更新快照。若本次删除需要停止采集，等待 `CameraStopped` 确认设备已释放；
  7. 发布 `Idle`，返回 `DraftModified(draft_version)`。GUI 同时观察到成功响应和版本不低于响应版本的快照后标记未保存。
- **成功结果**：内存草稿和新编辑屏幕快照均包含新字段值及相同的新 `draft_version`。`SetStageDisplayName` 只替换目标阶段的 `display_name`，并与仅递增一次的 `draft_version` 在单一提交边界提交；StageId、全部引用、阶段顺序、OperatorId、参数、启用状态和 DecisionRule 均保持不变。
- **失败结果**：AppState 不是 EditMode 时返回 `InvalidMode`；版本不一致时返回 `DraftVersionConflict(expected, actual)`；否则返回字段级 `ConfigInvalid`。上述 `DraftVersionConflict`、`ConfigInvalid` 和模式错误均不得由 GUI 自动重试；只有用户修正输入或重新发起操作后才能产生新请求。失败时原草稿和 `draft_version` 保持不变，不发布包含失败修改的草稿快照或任何部分草稿快照；同一会话内 GUI 保留输入并在对应对象提示原因，版本冲突须先观察到实际或更高版本再重新构造提交。
- **状态转换**：成功时保持 EditMode，原子更新其 Draft Config 和 `draft_version`；失败时保持命令处理前的 AppState。
- **完成边界**：新草稿、版本及快照已提交，关联采集回收已完成，随后发布 `Idle` 并返回 `DraftModified(draft_version)`。
- **异步后续**：GUI 对快照与响应的观察顺序不确定；可靠成功响应可以先于或后于对应 `draft_version` 的快照被观察，最新值通道可以跳过中间快照，观察到更高版本也表示目标提交已被观察。GUI 持有旧快照可延长其中 `display_name` 值的物理存活期，但不得延长旧草稿版本的逻辑有效期或据此绕过版本协议。
- **资源变化**：删除通道时释放其绑定会话及最新帧位置，GUI 在观察到删除后清除该通道的暂存分配。新快照持有完整草稿和版本的不可变值投影。配置文件、生产方案和既有检查展示对象保持不变。
- **并发关系**：App Controller 串行处理修改、校验、保存和测试命令。单次修改不可中断。GUI 同时最多有一个 `EditDraft` 在途。成功后，GUI 收到可靠响应和版本不低于响应版本的快照后才恢复编辑。失败后，GUI 收到响应即可继续使用当前快照。

字段级校验允许草稿暂时存在跨阶段引用错误，不替代完整配置校验；每种 mutation 的输入、校验范围、稳定错误码和原子边界由配置、方案与算子规约定义。

## 5.1 提取颜色目标候选

- **触发方/接收方**：GUI / App Controller。
- **前置状态**：ApplicationLifecycle 为 `Running`，AppState 为 EditMode。
- **输入**：`expected_draft_version` 和 `ColorExtractionSource`。`ExistingStage` 携带 `stage_id`，`NewStage` 携带候选 `stage_id` 和显式 ROI。
- **严格处理顺序**：
  1. 检查生命周期；进入 `ShuttingDown` 时返回 `ShuttingDown`；
  2. 检查 EditMode，否则返回 `InvalidMode`；
  3. 比较 `expected_draft_version`，不一致返回 `DraftVersionConflict`；
  4. 对于 `ExistingStage`，按 StageId 定位阶段，不存在时返回 `StageNotFound`；
  5. 已有阶段必须使用 `color_mean_match`，否则返回 `OperatorMismatch`。已有阶段使用草稿中已提交的 ROI，新增阶段使用请求 ROI；
  6. 从 Latest Frame Store 固定目标通道在命令处理边界的最新 `Shared<Frame>`，无帧返回 `NoFrame`；
  7. 固定当前 `ModeSessionId`、草稿版本、ChannelId、StageId、来源 ROI 和 Frame，在独立阻塞执行环境调用共享 ROI 颜色测量；显式测量错误返回 `ExtractionFailed`，任务 panic 或 Join 失败直接 `panic`；
  8. 完成后重新确认生命周期仍为 Running、仍为同一 EditMode 会话，且草稿版本仍匹配。对于已有阶段，还要复核目标阶段和算子；不匹配时释放测量结果和 Frame，并按当前守卫返回对应失败；
  9. 先发布 `Idle`，再通过可靠响应把候选及固定 Frame 引用转移给 GUI。
- **成功结果**：候选记录来源会话、草稿版本、ChannelId、StageId、ROI、FrameId、固定 Frame、RGB/HSV 均值和像素数；不携带或计算 tolerance。
- **失败结果**：按上述首个适用分类返回；不得读取失败点之后的输入，也不得修改草稿、`draft_version`、配置文件或 Presentation。
- **并发关系**：该命令是 `ForegroundOperation::ExtractingColorTarget`。等待阻塞测量时 App Controller 可以继续处理 InspectionEvent、Camera/Inspection 投影并发布保持同一 Executing 状态的快照，但不得开始后续应用命令；ReturnHome 和 Shutdown 保持 FIFO 排队。本功能不请求或修改 Inspection Actor/Worker 协议，也不强制终止已经开始且有界的测量。

### GUI 候选确认协议

颜色和轮廓候选是 GUI 本地编辑辅助状态，不是领域草稿。预览使用候选固定的 Frame 和 ROI，最新帧或观察通道变化不得替换来源。GUI 发起提取时绑定会话、`draft_version`、目标通道、算子、已有阶段 `StageId` 或新建表单代次，以及本次提取序号和来源参数。新建颜色还核对预分配的 StageId；新建轮廓不要求预建阶段。接收提取响应、确认前及将确认响应填入本地表单前均复核归属与来源（已有颜色看已提交 ROI，新建颜色看表单 ROI，轮廓看表单 ROI 与阈值），只允许当前有效请求的候选确认。

取消、实际替换所属表单、重新提取、来源失效或版本变化（含保存）后，撤销仍登记的旧令牌并释放候选；迟到响应不得复活旧候选或影响后续令牌。应用成功或失败都释放候选引用；失败或过期说明原因、保留其他输入并提供重新提取入口。取消尚在计算的提取只放弃本地请求，不中止计算。

已有颜色：GUI 通过 `EditRequest::ConfirmColor` 提交令牌，Controller 校验登记后由应用适配器仅替换 target，保留 ROI 与 tolerance，执行一次 `ReplaceStageParameters`。响应/快照协调继续由 `ModifyObservation` 负责。取消通过 `CancelAuthoring` 撤销令牌，产生零个 mutation；丢弃最后一个候选或令牌引用即释放资源。新增颜色确认只填写新增表单，明确插入时才修改草稿。返回 Home、会话变化、阶段删除或改算子、关机均清除本地候选。

## 5.2 提取轮廓模板候选

- **输入**：`expected_draft_version` 和 `ShapeExtractionSource`；`NewStage` 与 `ExistingStage` 均显式携带用户当前选择的 `search_roi`、`low_threshold`、`high_threshold`。
- **处理顺序**：生命周期 → EditMode → `draft_version` → 来源校验 → 目标通道最新 Frame。ExistingStage 先确认阶段存在且算子为 `shape_template_match`，再校验显式 ROI/阈值；NewStage 不生成 StageId 或半成品 StageConfig。固定 Frame 后在独立阻塞环境调用共享生产提取 API。
- **成功**：返回自包含 `ShapeTemplateCandidate`，包含固定 Frame、模板、模板/栅格化 ROI 左上角坐标系中的闭区间 `ShapeTemplateBounds`、过滤后 `edge_count`、按栅格 ROI 像素数计算的 `edge_density`、原始边缘数、4 px 边界保护带过滤数和过滤比例；该 bounds 不是 inspection Visualization PixelRect；不修改草稿或 Presentation。轮廓接触或穿过 ROI 不构成失败。
- **失败**：无帧、版本冲突、阶段不存在、算子不匹配、ROI/阈值无效、过滤后无有效边缘、有效边缘少于 32、有效边缘超过 8192、尺寸/容量超限和内部提取失败均是可靠结构化响应；GUI 必须显示对应明确中文原因，不得只显示“提取失败”。边界过滤比例只展示，不作为失败门限。
- **并发/取消**：命令投影为 `ForegroundOperation::ExtractingShapeTemplate`；等待时可处理 InspectionEvent 和投影，后续应用命令 FIFO。GUI 取消只放弃本地请求，已开始的有界计算继续完成，迟到候选立即释放。

候选确认前复核 ModeSessionId、来源版本和来源类型。GUI 通过 `EditRequest::ConfirmShape` 提交令牌和新增表单值，不构造参数树或 mutation。Controller 校验登记后，NewStage 由应用适配器构造一个包含完整名称、算子身份、enabled=true 和参数的 `InsertStage`；ExistingStage 以权威参数为基础，只替换 ROI、两个阈值和模板，通过一次 `ReplaceStageParameters` 提交，保留六项匹配值、名称、身份及 enabled。版本冲突不得自动重试；取消撤销令牌，产生零个额外 mutation。

### GUI-only 容错度与目录新增协议

百分比输入只接受 0..=100 整数。颜色映射仅替换 `tolerance.h_deg=30.0×p`、`tolerance.s=0.20×p`、`tolerance.v=0.20×p`；轮廓仅替换 `maximum_match_distance=6.0×p`、`minimum_edge_coverage=1.0-0.46×p`、`maximum_missing_ratio=0.46×p`。反向识别枚举 101 个整数并用同一正向函数逐字段精确比较。新表单默认 50%；不精确匹配时显示“自定义”。打开、模式切换或加载均不得修改权威字段；用户主动改百分比才更新映射字段，提交仍是一次 `ReplaceStageParameters` 与既有 `draft_version` 协议。

新增候选仅取自 `OperatorEditorCatalog`，保持目录顺序、显示 `display_name`、保存 `OperatorId`；初始不选择。颜色和轮廓进入各自现有专用流程并使用 50% 默认值。成功后须等待目标 `draft_version` 快照，再按新 `StageId` 选择；失败保留选择、输入和草稿。无专用表单的目录项仍显示，但添加禁用并明确提示，且不得构造默认参数。

## 6. 校验配置草稿

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：EditMode。
- **输入**：当前 Draft Config。
- **处理过程**：对草稿执行纯配置校验，遇到首个问题时停止并返回。
- **成功结果**：返回成功。
- **失败结果**：AppState 不是 EditMode 时返回 `InvalidMode`；否则返回首个 `ConfigInvalid` 原因。
- **状态转换**：无。
- **完成边界**：校验结果已返回。
- **异步后续**：无。
- **资源变化**：不修改草稿、配置文件、展示对象或任何缓存。
- **并发关系**：按 App Controller 的串行顺序读取命令处理时的当前草稿。

该命令不构建 Inspection Plan。保存配置和发起测试检查仍按各自用例实际构建方案。

## 7. 保存配置草稿

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：EditMode。
- **输入**：当前 Draft Config 和原配置文件路径。
- **处理过程**：
  1. 校验草稿；
  2. Scheme Manager 构建一次不可变可执行 Inspection Plan，使保存提交以实际编译成功为前提；
  3. 计算单调递增的新 `revision` 和新 `draft_version`；
  4. 使用新 `revision` 生成待保存配置，并在 `Serialize` 阶段按配置文件格式规约序列化为完整字节内容；
  5. 在 `WriteTemporaryFile` 阶段创建、写入并关闭临时文件；
  6. 在 `ReplaceOriginal` 阶段以临时文件原子替换原配置文件；
  7. 将内存草稿的 `revision` 和编辑会话 `draft_version` 原子地同步为新值，`draft_content_id` 不变；
  8. 根据同一提交后的完整 Draft Config 和 `draft_version` 生成并提交新的编辑屏幕快照；
  9. 按命令状态终止边界发布 `Idle`，返回 `DraftSaved(scheme_id, revision, draft_version)`。
- **成功结果**：磁盘配置、内存草稿和新编辑屏幕快照逻辑一致并具有相同的新 `revision`；内存草稿和快照具有相同的新 `draft_version`；应用继续处于 EditMode。
- **失败结果**：AppState 不是 EditMode 时返回 `InvalidMode`；否则按处理阶段返回 `ConfigInvalid` 或携带稳定 `ConfigSavePhase` 的 `ConfigSaveFailed`，且不发布包含未提交 `revision` 或 `draft_version` 的快照。
- **状态转换**：成功时保持 EditMode，并原子更新 Draft Config 的 `revision` 与 `draft_version`；失败时保持命令处理前的 AppState。
- **完成边界**：原子替换、内存草稿 `revision` 与 `draft_version` 更新、对应编辑屏幕快照和 `Idle` 已经依次提交，成功响应随后完成。
- **异步后续**：GUI 对快照与响应的观察顺序不确定。
- **资源变化**：构建出的方案不进入模式状态；新快照持有完整草稿和版本的不可变值投影；业务失败时原文件及内存草稿的 `revision` 和 `draft_version` 保持不变。
- **并发关系**：修改、校验、保存和测试命令按 App Controller 的串行顺序执行。

`revision` 从 `1` 开始，使用 `u64` 单调递增，不循环复用；编辑会话 `draft_version` 的规则见配置、方案与算子规约。App Controller 必须在产生保存副作用前计算并确认两个新值均不溢出，发生溢出时直接 `panic`。保存时覆盖路径当前指向的配置文件，不检测编辑期间发生的外部文件修改。

完整校验成功的草稿无法构建为完整 Inspection Plan 时直接 `panic`，不返回业务错误。构建出的方案在保存命令结束时释放。

保存成功后，同一运行环境中的后续读取可见原子替换后的文件，内容与内存草稿一致。

## 8. 检查范围与测试检查

| 操作 | 模式 | 固定的方案 | 所需图像 | 成功输出 |
| --- | --- | --- | --- | --- |
| 测试指定通道 | 编辑 | 当前草稿中指定的 `ChannelPlan` | 指定通道 | 本路阶段输出和图元 |
| 测试完整工件 | 编辑 | 从当前草稿构建的完整 Plan | 全部方案通道 | 各路输出和工件结论 |
| 生产检查 | 生产 | 进入生产时固定的完整 Plan | 全部方案通道 | 各路输出和工件结论 |

测试和生产均按[最近受理与最近结果](./Messages.md#81-最近受理与最近结果)固定来源、关联可靠响应和展示终态。单通道测试和只有一条通道的完整检查是两种操作。后者仍执行工件判定规则。

### 取图时点

工人通过各路实时预览确认当前工件就位，手动触发检查，并保持工件静止直到检查完成。系统按以下顺序处理：

1. Controller 确认模式并准备本次操作所需的 Plan。检查按正式映射读取目标采集会话的最新帧，不读取暂存分配。
2. 处理命令时，按方案顺序逐路读取一次最新 `Shared<Frame>`，用 `ChannelId` 组成不可变 `FrameSet`。读取时该路未打开或已中断，返回 `CameraUnavailable(channel_id, reason)`；已开但没有首帧，返回 `NoFrame(channel_id)`。两者均释放已取引用，不提交部分任务。
3. 将帧组、方案与检查范围一起提交给 Inspection Actor。申请被拒绝时释放本次临时资源；受理后该任务只使用这组图像。

各路读取不要求发生在同一时刻。检查可使用工人已看到的帧，也可使用之后发布的帧。系统不等待触发后的新帧，不比较帧龄、帧序号或通道间时间差。后续预览覆盖最新帧不会改变已固定的输入。

各路以本次取图成功为界。已固定的某路随后中断，仍使用该帧完成本次组帧和检查；中断不取消已受理任务。后续请求必须重新读取所需通道。具备有效输入即可手动触发，系统不要求额外的视野确认。

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：ApplicationLifecycle 为 `Running`，且 AppState 为 EditMode。
- **输入**：`Channel(channel_id)` 或 `Workpiece`，使用当前 Draft Config。
- **处理过程**：
  1. Scheme Manager 按测试范围校验草稿；
  2. 构建临时 ChannelPlan 或完整 Inspection Plan；
  3. App Controller 固定当前 `ModeSessionId`；
  4. App Controller 按检查范围固定 FrameSet；
  5. App Controller 向 Inspection Actor 提交检查申请。
- **成功结果**：Inspection Actor 接受申请、进入 `Running`，并成功将任务提交给 Inspection Worker。
- **失败结果**：AppState 不匹配时先返回 `InvalidMode`；模式匹配后，按处理顺序可能返回 `ConfigInvalid`、`CameraUnavailable`、`NoFrame` 或 `Busy`。
- **状态转换**：成功时 AppState 保持 EditMode，Inspection Actor 从 `Idle` 转入 `Running`；失败时保持命令处理前的状态。
- **完成边界**：Actor 已受理，Controller 已登记 `latest_accepted`、发布快照及前台命令 `Idle`，再返回 `InspectionAccepted(metadata)`。执行计时仍始于 Worker 接受任务，`started_at` 仍由 Actor 在受理时读取。
- **异步后续**：发布最新检查状态；后续产生检查完成、检查失败或检查超时事件。
- **资源变化**：临时方案只属于本次命令和对应任务，不进入 EditMode；申请被拒绝时，申请携带的 FrameSet 和方案 共享引用随申请销毁而释放。任务一经接受，Plan 中每个可执行阶段在构建时固定的 `display_name` 随 Plan 保持不变；后续草稿名称修改或配置文件变化不改变该任务的展示身份。
- **并发关系**：App Controller 开始处理命令后先校验模式；模式不匹配时不校验草稿、不构建方案、不读取帧，也不联系 Inspection Actor。模式匹配时，方案构建完成后才申请检查并判断 `Busy`。旧展示在新结果或失败展示到达前继续保留。

完整校验成功的草稿无法构建为完整 Inspection Plan 时直接 `panic`。内部任务提交失败属于内部基础设施失效，同样直接 `panic`。

## 9. 发起生产检查

- **触发方**：GUI。
- **接收方**：App Controller。
- **前置状态**：ApplicationLifecycle 为 `Running`，且 AppState 为 ProductionMode。
- **输入**：无；使用命令处理时的当前生产方案。
- **处理过程**：
  1. App Controller 固定当前 `ModeSessionId`；
  2. 取得当前不可变生产方案的共享引用；
  3. 按检查范围固定 FrameSet；
  4. 向 Inspection Actor 提交检查申请。
- **成功结果**：Inspection Actor 接受申请、进入 `Running`，并成功将任务提交给 Inspection Worker。
- **失败结果**：AppState 不匹配时先返回 `InvalidMode`；模式匹配后，按处理顺序可能返回 `CameraUnavailable`、`NoFrame` 或 `Busy`。
- **状态转换**：成功时 AppState 保持 ProductionMode，Inspection Actor 从 `Idle` 转入 `Running`；失败时保持命令处理前的状态。
- **完成边界**：Actor 已受理，Controller 已登记 `latest_accepted`、发布快照及前台命令 `Idle`，再返回 `InspectionAccepted(metadata)`。执行计时仍始于 Worker 接受任务，`started_at` 仍由 Actor 在受理时读取。
- **异步后续**：发布最新检查状态；后续产生检查完成、检查失败或检查超时事件。
- **资源变化**：任务获得 FrameSet 和生产方案的独立共享引用；申请被拒绝时只释放本次申请持有的引用，ProductionMode 继续持有生产方案。任务一经接受，Plan 中每个可执行阶段在构建时固定的 `display_name` 随 Plan 保持不变；后续配置文件变化不改变该任务的展示身份。
- **并发关系**：App Controller 开始处理命令后先校验模式；模式不匹配时不取得方案、不读取帧，也不联系 Inspection Actor。模式匹配时，检查申请到达 Inspection Actor 后才判断 `Busy`。旧展示在新结果或失败展示到达前继续保留。

模式匹配检查以 App Controller 开始处理命令时的 AppState 为准。“立即返回 `InvalidMode`”不越过此前排队的命令。

### 9.1 工件检查示例

以[两端标记方案](./ConfigFileFormat.md)为例，规则要求至少一端匹配。

| 左端 | 右端 | 操作结果 |
| --- | --- | --- |
| 匹配 | 未匹配 | 检查完成，工件合格。 |
| 未匹配 | 未匹配 | 检查完成，工件不合格。 |
| 已有图像 | 无帧 | 申请前返回右端 `NoFrame`，没有工件结论。 |
| 匹配 | 算子执行失败 | 整次检查失败，报告右端阶段，没有工件结论。 |

## 10. 优雅关机

- **触发方**：应用运行环境或 GUI。
- **接收方**：App Controller。
- **前置状态**：ApplicationLifecycle 为 `Running` 或 `ShuttingDown`；首次请求时 AppState 可以为任意模式。
- **输入**：无。
- **处理过程**：
  1. ApplicationLifecycle 已为 `ShuttingDown` 时，将请求附着到当前关机流程并跳过后续启动步骤；
  2. ApplicationLifecycle 为 `Running` 时，App Controller 将其原子地切换为 `ShuttingDown`，异步启动唯一的关机协调流程；
  3. 拒绝队列中排在首次关机命令之后及之后新到达的普通应用命令；
  4. 结束配对，请求所有 Camera Actor（含临时预览）停止采集并关闭设备，使用同一应用级停止截止，异步等待全部确认 `Stopped`；
  5. Camera Actor 停止后发送 `CancelCurrentForShutdown`，异步等待 `InspectionBecameIdle`；Actor 已为 `Idle` 时立即响应；
  6. 关闭 Inspection Worker 和各 Actor，并为每个关闭操作启动应用级固定截止；同一阶段内无依赖的关闭操作可以并行发起并统一等待；
  7. 释放原 AppState、Latest Frame Store、状态发布边界及其他核心应用资源；
  8. 将 ApplicationLifecycle 切换为 `Terminated`，完成所有附着的关机请求。
- **成功结果**：应用核心运行组件已停止，核心所有者持有的运行期资源已释放；不等待 GUI 本地不可变共享引用物理销毁。
- **失败结果**：无业务失败；组件关闭失败、内部通信失效、取消宽限期耗尽，或 Camera、Worker、Actor 的关闭截止先于对应确认被协调方处理时直接 `panic`。
- **状态转换**：首次请求使 ApplicationLifecycle 从 `Running` 经 `ShuttingDown` 转入 `Terminated`；重复请求保持 `ShuttingDown` 并等待同一转换。`ShuttingDown` 不属于 AppState。
- **完成边界**：ApplicationLifecycle 已进入 `Terminated`。
- **异步后续**：关机命令发起后由异步协调流程推进，直到进入 `Terminated`；等待不得阻塞 Actor 或异步运行时执行线程。
- **资源变化**：按处理过程释放核心应用所有者持有的运行期资源。当前 AppState 不必先转换为 Home。GUI 本地快照和预览 Frame 可以存活到 GUI 替换或退出，但从进入 `ShuttingDown` 起不再具有业务逻辑有效性，也不得触发业务操作。
- **并发关系**：关机命令之前的命令先完成；之后的普通命令返回 `ShuttingDown`；重复关机请求等待同一完成结果。关机开始后不可撤销，Camera Actor 停止前不得发送检查取消。

关机与检查完成或失败的竞争由 Inspection Actor 的串行处理顺序裁决：

- Actor 先处理完成或失败输出时，任务正常结束，随后关机取消请求立即响应 `InspectionBecameIdle(None)`；
- Actor 先处理关机取消请求时，进入 `Cancelling`；之后到达的匹配 `Completed`、`Failed` 或 `Cancelled` 均证明当前检查任务执行已经终止，其中完成输出和失败错误一律丢弃；
- 因关机取消的检查不生成正常结果、失败展示或面向 GUI 的超时结果；
- Worker 的匹配终止输出到达后，Inspection Actor 释放任务资源、回到 `Idle`，并完成 `InspectionBecameIdle` 响应。

摄像头先于检查取消停止。检查已经固定 Frame，不依赖后续采集。
