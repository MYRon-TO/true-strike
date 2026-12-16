# v3 工作单元

[实施顺序和 MVP 决策](README.md)统一维护依赖、状态和审查点。[验证清单](acceptance.md)列出各验证编号对应的命令。下文 `application/` 等路径表示 `crates/true-strike-application/src/` 等对应源码目录。每个单元的验证包含受影响的既有测试及下列验收条件。

## 一、设备和帧基础

### WU01　定义通道和帧组

**入口：** `domain/id.rs`、`domain/frame.rs`、`domain/lib.rs`；[Frame 规约](../../core/Contract/FrameFormat.md)。

- 复用 `text_identifier!` 定义独立的 `ChannelId`。`FrameSet` 封装 `ChannelId → Arc<Frame>`，构造时拒绝重复键，提供只读查询和帧 ID 提取。由检查申请边界核对所需的精确通道集合。
- 单张 `Frame`、像素格式和算子输入维持原语义。通道顺序由配置或 Plan 提供，映射只负责身份关联。

**验收 D：** 通道标识遵守 `[a-z][a-z0-9_]{0,63}`。反序构造左右两路后，按键取回的图像与帧 ID 对应；替换外部引用不改变已构造的帧组。

### WU02　按本次选择打开 V4L 设备并固定采集模式

**入口：** `adapters/v4l_camera.rs` 的 `V4lCameraFactory::{enumerate,open}`、`V4lCamera::capture`；`tools/bin/camera_verification.rs`。

- 沿用 V4L 视频节点路径作为当前 `device_id`，保留采集能力过滤，排除元数据节点及同一设备的重复入口。枚举时提供可区分同名设备的定位值。仅打开用户选择的节点；打开失败按原错误返回，不按名称、顺序或其他节点替代。
- 沿用生产 V4L 路径，将当前 30 帧/秒改为设备端 10 帧/秒。配置并核验 MJPG、1280 × 720、帧间隔和启动结果，按有理数比较等价帧间隔。持续逐帧解码和复制为应用自有 RGB 图像。失败释放本次资源，沿用四类打开错误，原始诊断只记日志。
- 更新 `camera-verification` 的设备选择和模式报告，使用生产工厂验证明确指定的设备。保留 `camera-probe` 作为独立实验工具。`data/camera.yaml` 仅作为开发环境记录。

**验收 V：** 同名且无唯一序列号的设备可按当前节点分别选择。所选节点不可用时报告失败；非等价模式不会被静默接受。实际设备并发能力留给 WU14。

### WU03　校验本次设备选择

**入口：** `application/app_controller/` 中的设备选择类型与校验逻辑；[设备选择用例](../../core/Contract/UseCases.md#11-选择通道和设备)、[命令契约](../../core/Contract/Messages.md)。

- 定义 `CameraBinding { channel_id, device_id }`。以通道 ID 集合、本批选择和已占用设备为输入，校验后给出按方案或草稿顺序排列的待打开项。直接处理列表以发现重复项，保持纯值校验，不做 I/O。
- 生产要求恰好覆盖全部所需通道；编辑允许子集，同一活动配对可复用。拒绝缺失或未知通道、重复通道、空设备定位值、重复设备及与活动绑定的冲突。`BindingInvalid` 标明通道和原因。绑定不进入产品数据或持久化层。

**验收 B：** 选择顺序与方案顺序相反时仍按 ID 正确配对。缺路、多路、重复和占用冲突均在打开前失败。编辑批次能区分复用项与新增项，失败不改变已提交集合。

### WU04　隔离每路最新帧和采集故障

**入口：** `application/frame_store.rs`、`application/camera/{actor,message,fake}.rs`、`crates/true-strike-application/tests/camera_actor.rs`；[资源规约](../../core/Contract/Resources.md)。

- 复用单路 `ArcSwapOption` 和读写能力分离。为每次打开分配独立空位置，提供按通道发布已提交读端的能力；准备中的位置对 GUI 不可见。所有 Actor 共用启动层的 `FrameIdGenerator`。移除或重开时旧写端和迟到通知只能作用于原会话。
- 改造 `spawn_capture_thread` 目前对 `capture` 一律 `expect` 的路径。后端报告采集中断时，立即使该路旧帧不可用于新请求，通知所属会话，停止、清理并保留可展示的原因。处理与主动停止同时发生的情况，保证只关闭一次。转换、构帧、真正的关闭失败及内部通信错误仍遵守[致命错误边界](../../core/Contract.md)。
- 扩展现有 fake，使各设备可分别控制打开、首帧、帧替换、中断和停止确认。使用显式同步控制竞态。

**验收 C：** 两路独立更新和清空，帧 ID 全局唯一；中断一路后另一路继续发布，停止期间的迟到帧被丢弃，同 ID 重开不能读到旧帧，已持有的不可变引用仍有效。

## 二、产品方案与检查运行时

### WU05　把产品数据和校验边界改为通道模型

**入口：** `inspection/scheme_config/{model,codec,error,mutation,validation,expression}.rs`、`tests/fixtures/config/`；[方案与算子](../../core/Contract/SchemeAndOperators.md)、[配置格式](../../core/Contract/ConfigFileFormat.md)。

- 将顶层 `stages` 改为有序 `channels`。严格解析和规范写出 v3，保持通道、阶段、参数与表达式的顺序及数值语义。替换有效 v2 fixture，保留旧格式拒绝用例。外围结构错误归 `Decode`，已形成配置的语义错误归 `ConfigInvalid`。
- 完整校验要求至少一路，通道身份唯一，展示名沿用阶段规则，所有阶段含禁用项在整份方案内 ID 唯一。按校验层级和通道、阶段顺序返回首错，使用 `Channels`、`Channel(index, field)` 和 `Stage(channel_index, index, location)` 定位。
- 实现通道增删、改展示名和排序。插入阶段指定通道，已有阶段按全局 `StageId` 定位，移动锚点限定在本路。允许草稿暂时没有通道或存在待修引用，字段级失败保持原草稿。
- 共用校验逻辑：局部测试只检查目标通道、涉及它的身份冲突及本路依赖；全量校验覆盖全部通道和唯一工件规则。算子参数只绑定本路前序启用输出，判定表达式可引用全方案启用阶段的判定字段。保留原 AST 和引用编码。

**验收 I1：** 文档双路示例可往返，旧版本和缺字段按层分类；跨路重复 ID、跨路算子引用和异路移动均被拒绝。删除末路后可继续编辑但不能保存；无关通道或工件规则未完成时仍可测试有效目标通道。

### WU06　构建 ChannelPlan 并执行整件判定

**入口：** `inspection/inspection_plan/mod.rs`、`inspection/inspection/{core,artifact,result}.rs`；[表达式](../../core/Contract/DecisionExpression.md)、[算子描述符](../../core/Contract/OperatorDescriptor.md)。

- `InspectionPlanBuilder` 复用单路编译逻辑生成独立 `ChannelPlan` 或有序通道集合与一份工件规则。两种方案固定来源 `scheme_id`、`revision` 和展示身份。保留没有启用阶段的通道。
- `BoundPriorOutput` 使用本路执行索引；`BoundDecisionField` 从全局 `StageId` 解析到唯一所属通道及本地输出，避免把两路的第 0 阶段混为一项。完整 Plan 构建全有或全无。
- `inspect` 只读固定帧组和本次 Plan。逐路新建累计上下文、Provider 和图元集合，按阶段顺序执行。局部成功为 `ChannelTest`；整件须全部成功后才求值一次规则，返回 `Workpiece(Pass | Fail)` 和按方案排列的各路结果。空执行方案也执行显式规则。
- 在各路开始、阶段间、判定前及成功提交前观察取消。某路执行错误定位通道、阶段和算子；规则错误归工件。失败或取消停止后续工作并丢弃部分数据。保留普通不匹配、执行失败与内部契约破坏的区别。

**验收 I2：** 左路已满足 OR 时右路仍会执行；右路失败则整件失败。两路使用相同派生键但输入不同图像时各自结果正确。单路局部测试无工件结论，单路完整检查执行规则。全禁用方案按显式规则判定。

### WU07　贯通 Inspection Actor、Worker 和终止事件

**入口：** `inspection/inspection/{message,actor,actor/actor_state,worker,presentation}.rs`；[消息](../../core/Contract/Messages.md)、[执行与取消](../../core/Contract/ExecutionAndCancellation.md)。

- 申请、Running/Cancelling 上下文、Worker 和终止事件共享本次范围及固定输入。约束 `Channel(id)` 与单路方案匹配，生产只接受 `Workpiece`。核对 Plan、帧组、元数据通道集合完全一致，`frame_ids` 直接取自本次帧组。
- 保留唯一在途检查、一次 Worker 提交、一套截止与取消信号。忙时返回原任务元数据并释放新申请；重复取消、旧计时器和不同会话的通知不能改变任务。采集中断不触发取消，Worker 只使用固定输入。
- 成功和执行失败的 Presentation 保留固定帧组，展示身份从固定 Plan 按顺序提取 `(ChannelId, StageId, display_name)`。取消只提交取消事件；终止后释放任务引用与计时器。

**验收 I3、I：** 在途更新草稿、覆盖预览或删除通道不改变已固定身份与图像。局部与整件互斥，忙、超时、取消和迟到完成保持唯一终止裁决。完成 CP1。

## 三、App Controller 与装配

### WU08　接入方案通道查询和多路设备会话

**入口：** `application/app_controller/{actor,message,state,snapshot}.rs`、`application/app_controller/actor/{client,driver,driver_responses,shutdown}.rs`、`application/scheme/manager.rs`、`application/application/runtime.rs`、`bin/bootstrap.rs`；[状态机](../../core/Contract/StateMachines.md)、[用例](../../core/Contract/UseCases.md)。

- 在 Home 提供 `ListSchemeChannels(config_path)`，通过 Scheme Manager 校验方案并返回有序的通道 ID 和展示名。查询结果只经可靠响应交给 GUI，不构建 Plan。`EnumerateCameraDevices` 允许 Home 和 EditMode，`InvalidMode` 表达允许的模式集合。
- `start_application_with_config` 注入按通道读帧能力。`run_driver` 将单个 `Option<ActiveCameraSession>` 和单路投影改为按通道管理的集合，绑定随本次打开实例生效。
- `EnterEditMode(config_path)` 只加载有效草稿，版本从 0 开始，初始无绑定。`OpenEditChannels(bindings)` 复用 WU03 校验，只为新增路创建 Actor，全部成功后提交。失败只回收本批新增资源。
- `EnterProductionMode(config_path, bindings)` 重新读取方案、构建完整 Plan，按该 Plan 校验本次选择。全部设备打开成功后一起提交模式、绑定、读端和会话，不等首帧。打开失败或提交前收到断流通知时，释放全部临时资源后回应，保持 Home。
- 关联设备事件与本次打开实例，更新 `camera_status`。中断后使该路绑定和最新帧失效，保留原因，编辑时允许重新选择。阻塞操作离开 driver；维持命令 FIFO、事件处理、`Executing → Idle → 可靠响应` 的提交顺序。
- `ReturnHome` 先停全部设备并清空帧位置，释放绑定并提交 Home，随后通知取消旧会话检查，不等待取消完成。Shutdown 先向全部活动路发停止请求，在同一个相机停止截止前收齐确认，再按既有顺序关闭检查侧。兼容零路、已断流及重复关机。

**验收 A1：** 查询不启动采集。查询后方案增删通道，过期选择零次打开。生产打开第二路失败后无设备占用、无临时帧；编辑增开失败保留原路和草稿。重新进入时无旧绑定，多路停止不会按台数累加超时，旧实例通知不能清除新会话。

### WU09　按检查范围构建方案和固定图像

**入口：** `application/scheme/manager.rs`、`application/app_controller/actor/{driver,driver_responses}.rs`、`application/app_controller/{message,state,snapshot}.rs`。

- `validate_draft` 只完整校验。`save_draft` 完整校验并实际构建一次 Plan，预检版本溢出、原子替换文件，再同步 `revision`、`draft_version` 和快照。绑定与设备在线状态不影响保存。
- `StartTestInspection(scope)` 从命令处理时的草稿构建局部或完整临时 Plan；生产复用进入时固定的完整 Plan。测试使用已打开的会话，打开设备由独立命令完成。
- 依次检查模式、方案和所需会话，按 Plan 顺序每路只读一次最新引用。不可用返回 `CameraUnavailable`，已开无帧返回 `NoFrame(channel_id)`。即使某路无启用阶段也必须取图。缺任一路就释放全部临时引用。不等新帧、不比较帧龄或时间差。完整取图后才向 Actor 申请并由其裁决 `Busy`。
- 按模式会话接收唯一结果，保持旧会话忙投影与迟到事件隔离。沿用取消和超时的展示规则。

**验收 A2：** 方案无效先于取图，缺帧先于忙；首帧到达前已能进入生产。某路固定后即使断流也不回读该路，后续换帧和保存不改变已受理任务，失败保存不改变文件和版本，旧会话结果不能覆盖新会话。

### WU10　打通编辑请求、通道提取和快照投影

**入口：** `application/application/{editing,authoring,presentation}.rs`、`application/app_controller/actor/{editing,driver,driver_responses}.rs`、`application/app_controller/snapshot.rs`、`bin/adapters/{authoring,presentation}.rs`。

- 在 `EditRequest`、草稿操作和适配器贯通通道增删改序及阶段所属关系。删除通道先验证变更，再停止对应会话、释放绑定、移除帧位置并使候选失效，提交一次草稿版本变化。重排、改展示名不重开设备。所有草稿入口共享清理逻辑。
- 现有阶段按 `StageId` 查所属通道，新建颜色和轮廓来源显式指定 `ChannelId`。颜色沿用已有阶段的权威 ROI，轮廓沿用请求的 ROI 和阈值。只固定目标路并在阻塞环境提取；响应、`CandidateStore`、令牌确认均关联来源通道、会话、版本和候选身份。
- 确认只产生一次正确目标的修改；重提取保留已规定的非目标字段。取消、过期或跨通道确认没有写入。`DraftConfigSnapshot` 保留完整有序通道；生产逐路投影允许展示的字段和 ROI，保持 projector 边界。

**验收 A3、A：** 不开其余通道也能提取。两路相同 ROI、不同图像得到各自候选；删后重加同名通道、版本冲突和迟到响应均不能误写。生产投影不泄漏任意参数树或可执行对象。完成 CP2。

## 四、最小 GUI 和交付

### WU11　接入 Home、预览和结果

**入口：** `gui/gui.rs`、`gui/gui/{views,frames,refresh,roi_previews,result_views,update}.rs`、`gui/gui/update/{update_session,update_flows}.rs`。

- Home 选择产品后可直接进入离线编辑。生产入口用 `ListSchemeChannels` 查询通道，逐行显示通道及设备下拉选项。枚举项展示名称和当前定位值，初始均未选择。将路径和整批选择一起提交。查询、枚举和打开错误使用可靠响应展示。
- 切换方案、重新枚举和离开模式时清除待提交选择，忽略过期响应。保留实时预览和手动触发，不添加视野确认步骤。
- 更新 `blank_config_bytes` 创建有效 v3 单通道文件，允许指定首个通道 ID 和展示名，保留现有显式 `always_pass` 初始规则并显示其含义。新建不依赖在线设备。
- 生产并排或网格展示所有必需通道的状态和实时画面。每路最多保留一张当前预览，关闭或中断及时清空。实时画面只叠加本路当前 ROI。
- 结果区可切换通道，按 `ChannelId` 关联固定图像、帧 ID、阶段输出、测量、缺陷及本路图元。区分局部数据、整件合格/不合格、执行失败和申请错误，明确上一次结果的身份。模式退出清理旧画面。

**验收 G、M：** 新建文件可直接进入离线编辑。同名设备可区分，重新进入同一产品仍需手动选择。预览刷新时结果仍指向固定图像，失败不显示为本次不合格。

### WU12　接入通道编辑与两种测试

**入口：** `gui/gui/{edit,edit_views,stage_selection,reference_candidates,expression,shape_authoring,color_extraction}.rs`、`gui/gui/update/{update_editing,update_extraction}.rs`；[编辑目录与引用候选](../../core/Contract/OperatorEditorCatalog.md)。

- 用通道列表加当前通道阶段列表，提供增删、改展示名、排序和设备枚举。为未开或中断的通道逐路选择设备，再打开当前路或批量打开剩余通道。阶段编辑、ROI、颜色及模板表单绑定当前通道。切换目标或版本变化清理失效输入和候选。零通道草稿可重新添加通道。
- 一份整件规则编辑器按通道、阶段、目录字段顺序提供兼容候选。展示来源通道，同名阶段附 ID。保留失效引用供修复，按结构化错误位置定位表单。继续走只读目录和应用编辑请求。
- 分开提供“测试本通道”和“测试完整工件”。操作员打开所需预览、确认就位后显式测试，生产只提供整件检查。沿用可靠响应、版本观察和离开前未保存提示。

**验收 G、M：** 其他路未开、工件规则未完成时仍可测有效单路；单路产品的完整检查仍展示结论。跨路规则可配置、保存和重读，重排通道不改引用。测试结果、候选与当前编辑画面互不覆盖。

### WU13　完成跨层回归与交付说明

**入口：** `crates/true-strike-bin/tests/`、`bin/bootstrap_actor_recovery_tests.rs`、`crates/true-strike-tools/`、`tests/fixtures/config/`、`tests/acceptance/v1_tests.tsv`、根 README、`docs/tutorial/user-guide.typ`。

- 用正式装配、按会话提交的设备选择和多路 fake 串起[集成场景](acceptance.md)。复用已有 workflow 和 helper，保留原有单路颜色、轮廓、保存、取消、关机覆盖。核对内联 JSON、示例、测试索引和可选 feature 的接口变动。
- 更新新建、逐路选设备、局部测试、整件生产和断流恢复说明。提供可重读的单路及双路产品示例，只包含逻辑通道。核实现场记录所需数据可获取。缺失时用现有 tracing 在采集侧按路汇总成功帧数和协商参数，在 Controller 按检查 ID 关联请求开始与结果提交时间，避免逐帧日志。

**验收 R、M：** 通过非 GUI 全量门禁，由用户在 Wayland 环境完成 GUI 测试与离线操作核对。核查默认生产依赖、示例和手册与实际入口一致。完成 CP3。

### WU14　在目标工控机完成现场验证

**入口：** [现场清单 H](acceptance.md)、生产程序、实际相机组合与接线、代表性工件。

**验收 M 的设备操作、H：** 由现场人员按实际组合提交可复核记录，包含本次设备选择与采集模式、持续更新、换件对应关系、异常隔离、检测效果和整件耗时。对未通过或未测组合单独标注；仅对已验证组合给出结论。
