# v3 工作单元

[实施顺序和待确认项](README.md)统一维护依赖、状态和审查点。[验证清单](acceptance.md)列出各验证编号对应的命令。下文 `application/` 等路径表示 `crates/true-strike-application/src/` 等对应源码目录。每个单元的验证包含受影响的既有测试及下列验收条件。

## 一、设备和帧基础

### WU01　定义通道和帧组

**入口：** `domain/id.rs`、`domain/frame.rs`、`domain/lib.rs`；[Frame 规约](../../core/Contract/FrameFormat.md)。

- 复用 `text_identifier!` 定义独立的 `ChannelId`。`FrameSet` 封装 `ChannelId → Arc<Frame>`，构造时拒绝重复键，提供只读查询和帧 ID 提取。由检查申请边界核对所需的精确通道集合。
- 单张 `Frame`、像素格式和算子输入维持原语义。通道顺序由配置或 Plan 提供，映射只负责身份关联。

**验收 D：** 通道标识遵守 `[a-z][a-z0-9_]{0,63}`。反序构造左右两路后，按键取回的图像与帧 ID 对应；替换外部引用不改变已构造的帧组。

### WU02　使真实设备绑定跨枚举稳定，落实采集基线

**入口：** `adapters/v4l_camera.rs` 的 `V4lCameraFactory::{enumerate,open}`、`V4lCamera::capture`；`tools/bin/camera_verification.rs`。以 D1、D4 为准。

- 当前实现把设备节点路径直接作为 `device_id` 传给 `Device::with_path`。让枚举和打开共用身份解析，区分物理设备、视频采集接口和临时节点。核实唯一性及采集能力，排除元数据接口、重复别名和歧义。打开时重新核实目标，禁止按名称、序号或第一项补位。
- 沿用生产 V4L 路径，将当前 30 帧/秒改为设备端 10 帧/秒。配置并核验 MJPG、1280 × 720、帧间隔和启动结果，按有理数比较等价帧间隔。持续逐帧解码和复制为应用自有 RGB 图像。失败释放本次资源，沿用四类打开错误，原始诊断只记日志。
- 更新 `camera-verification` 的设备选择和模式报告，使用生产工厂验证明确指定的设备。保留 `camera-probe` 作为独立实验工具。`data/camera.yaml` 是开发环境记录，不能充当现场绑定或新实测结果。

**验收 V：** 用可控设备描述验证节点换号、相同名称、重复身份和模式协商偏差。错误设备不会被启动，非等价模式不会被静默接受。实际 USB 换口和并发能力留给 WU14。

### WU03　实现独立绑定表的校验、读取和原子保存

**入口：** `application/` 新增现场绑定模块，参考 `inspection/scheme_config/storage.rs::replace_atomically`，复用 workspace JSON 依赖；[绑定格式](../../core/Contract/ConfigFileFormat.md)。

- 整表接收 `bindings: [{channel_id, device_id}]`。先校验原始列表，再建立索引，防止重复项在插入映射时被覆盖。通道有效，设备标识非空，两个字段各自唯一。按所需通道顺序解析子集，不做设备探测。
- 依 D2 注入文件位置和处理加载失败。用同目录临时文件与原子替换保存完整表；替换成功后才提交内存新值。文件读写在阻塞执行环境内完成。产品 codec、`revision` 和方案构建均不感知设备。

**验收 B：** 交换两台设备可一次保存并重读；重复通道、重复设备、缺项和写入失败能定位原因，失败保留原值。额外绑定不要求在线，保存绑定不改产品文件。测试使用临时目录。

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
- 保留唯一在途检查、一次 Worker 提交、一套截止与取消信号。忙时返回原任务元数据并释放新申请；重复取消、旧计时器和不同会话的通知不能改变任务。按 D3 处理采集中断与已受理任务的关系，Worker 不读取设备状态。
- 成功和执行失败的 Presentation 保留固定帧组，展示身份从固定 Plan 按顺序提取 `(ChannelId, StageId, display_name)`。取消只提交取消事件；终止后释放任务引用与计时器。

**验收 I3、I：** 在途更新草稿、覆盖预览或删除通道不改变已固定身份与图像。局部与整件互斥，忙、超时、取消和迟到完成保持唯一终止裁决。完成 CP1。

## 三、App Controller 与装配

### WU08　管理绑定快照和多路设备会话

**入口：** `application/app_controller/{actor,message,state,snapshot}.rs`、`application/app_controller/actor/{client,driver,driver_responses,shutdown}.rs`、`application/application/runtime.rs`、`bin/bootstrap.rs`；[状态机](../../core/Contract/StateMachines.md)、[用例](../../core/Contract/UseCases.md)。

按以下顺序拆开验证：先在 Home 保存并重读绑定；再以 fake 验证会话集合的打开、失败回滚和统一停止；最后将集合接入 Controller、投影和正式装配。

- `start_application_with_config` 注入绑定存储和按通道读帧能力。Home 可查看已保存表、可靠枚举和整表 `SaveBindings`，不持有设备。按 D2 暴露当前表和读取状态；GUI 仅持有待提交副本。两种进入命令移除 `camera_device_id`，进入时固定绑定。
- `run_driver` 将单个 `Option<ActiveCameraSession>` 和单路投影改为按通道管理的集合。`prepare_edit_mode` 只加载有效草稿，版本从 0 开始。`OpenEditChannels` 先校验目标与绑定，复用已开路，只为新增路创建 Actor；失败仅回收本次新增资源。
- `prepare_production_mode` 先构建完整 Plan，再按方案顺序解析全部绑定；缺绑定时打开次数为零。仅打开必需设备，不等首帧。所有设备成功后一起提交模式、读端和会话。中途失败释放全部临时资源再回应，原状态保持 Home。
- 关联设备事件与本次打开实例，更新 `camera_status` 和 D3 所定的可用性。区分 `BindingInvalid`、带通道与封闭原因的 `CameraUnavailable` 和等待首帧。阻塞操作离开 driver；维持命令 FIFO、事件处理、`Executing → Idle → 可靠响应` 的提交顺序。
- `ReturnHome` 先停全部设备并清空帧位置，提交 Home 后通知取消旧会话检查，不等待取消完成。Shutdown 先向全部活动路发停止请求，在同一个相机停止截止前收齐确认，再按既有顺序关闭检查侧。兼容零路、已断流及重复关机。

**验收 A1：** 生产打开第二路失败后无设备占用、无临时帧；编辑已有一路时增开失败保留原路和草稿。未使用设备离线无影响。多路停止不会按台数累加超时，旧实例通知不会清除新会话。

### WU09　按检查范围构建方案和固定图像

**入口：** `application/scheme/manager.rs`、`application/app_controller/actor/{driver,driver_responses}.rs`、`application/app_controller/{message,state,snapshot}.rs`。

- `validate_draft` 只完整校验。`save_draft` 完整校验并实际构建一次 Plan，预检版本溢出、原子替换文件，再同步 `revision`、`draft_version` 和快照。绑定与设备在线状态不影响保存。
- `StartTestInspection(scope)` 从命令处理时的草稿构建局部或完整临时 Plan；生产复用进入时固定的完整 Plan。测试显式使用已打开会话，开路由独立命令完成。
- 依次检查模式、方案和所需会话，按 Plan 顺序每路只读一次最新引用。不可用返回 `CameraUnavailable`，已开无帧返回 `NoFrame(channel_id)`。即使某路无启用阶段也必须取图。缺任一路就释放全部临时引用。不等新帧、不比较帧龄或时间差。完整取图后才向 Actor 申请并由其裁决 `Busy`。
- 按模式会话接收唯一结果，保持旧会话忙投影与迟到事件隔离。沿用取消和超时的展示规则。

**验收 A2：** 方案无效先于取图，缺帧先于忙；首帧到达前已能进入生产。后续换帧和保存不改变已受理任务，失败保存不改变文件和版本，旧会话结果不能覆盖新会话。

### WU10　打通编辑请求、通道提取和快照投影

**入口：** `application/application/{editing,authoring,presentation}.rs`、`application/app_controller/actor/{editing,driver,driver_responses}.rs`、`application/app_controller/snapshot.rs`、`bin/adapters/{authoring,presentation}.rs`。

- 在 `EditRequest`、草稿操作和适配器贯通通道增删改序及阶段所属关系。删除通道先验证变更，再停止对应会话、移除帧位置和失效候选，提交一次草稿版本变化。重排、改展示名不重开设备。所有草稿入口共享清理逻辑。
- 现有阶段按 `StageId` 查所属通道，新建颜色和轮廓来源显式指定 `ChannelId`。颜色沿用已有阶段的权威 ROI，轮廓沿用请求的 ROI 和阈值。只固定目标路并在阻塞环境提取；响应、`CandidateStore`、令牌确认均关联来源通道、会话、版本和候选身份。
- 确认只产生一次正确目标的修改；重提取保留已规定的非目标字段。取消、过期或跨通道确认没有写入。`DraftConfigSnapshot` 保留完整有序通道；生产逐路投影允许展示的字段和 ROI，保持 projector 边界。

**验收 A3、A：** 不开其余通道也能提取。两路相同 ROI、不同图像得到各自候选；删后重加同名通道、版本冲突和迟到响应均不能误写。生产投影不泄漏任意参数树或可执行对象。完成 CP2。

## 四、最小 GUI 和交付

### WU11　接入 Home、预览和结果

**入口：** `gui/gui.rs`、`gui/gui/{views,frames,refresh,roi_previews,result_views,update}.rs`、`gui/gui/update/{update_session,update_flows}.rs`。

- Home 提供绑定行的增删、逻辑 ID 输入、设备枚举选择和整表保存。回显原绑定及离线项，刷新枚举不改已存对应关系。进入编辑或生产只提交文件路径。保存、枚举和打开失败按可靠响应显示通道与原因。
- 更新 `blank_config_bytes` 创建有效 v3 单通道文件，允许指定首个通道 ID 和展示名，保留现有显式 `always_pass` 初始规则并显示其含义。新建不依赖在线设备。
- 生产并排或网格展示所有必需通道的状态和实时画面。每路最多保留一张当前预览，关闭或中断及时清空。实时画面只叠加本路当前 ROI。
- 结果区可切换通道，按 `ChannelId` 关联固定图像、帧 ID、阶段输出、测量、缺陷及本路图元。区分局部数据、整件合格/不合格、执行失败和申请错误，明确上一次结果的身份。模式退出清理旧画面。

**验收 G、M：** 新建文件可直接进入离线编辑。交换绑定保存后重新进入按新表采集；列表重排或同名不串路；预览刷新时结果仍指向固定图像，失败不显示为本次不合格。

### WU12　接入通道编辑与两种测试

**入口：** `gui/gui/{edit,edit_views,stage_selection,reference_candidates,expression,shape_authoring,color_extraction}.rs`、`gui/gui/update/{update_editing,update_extraction}.rs`；[编辑目录与引用候选](../../core/Contract/OperatorEditorCatalog.md)。

- 用通道列表加当前通道阶段列表，提供增删、改展示名、排序、打开当前路和打开全部。阶段编辑、ROI、颜色及模板表单绑定当前通道。切换目标或版本变化清理失效输入和候选。零通道草稿可重新添加通道。
- 一份整件规则编辑器按通道、阶段、目录字段顺序提供兼容候选。展示来源通道，同名阶段附 ID。保留失效引用供修复，按结构化错误位置定位表单。继续走只读目录和应用编辑请求。
- 分开提供“测试本通道”和“测试完整工件”。操作员打开所需预览、确认就位后显式测试，生产只提供整件检查。沿用可靠响应、版本观察和离开前未保存提示。

**验收 G、M：** 其他路未开、工件规则未完成时仍可测有效单路；单路产品的完整检查仍展示结论。跨路规则可配置、保存和重读，重排通道不改引用。测试结果、候选与当前编辑画面互不覆盖。

### WU13　完成跨层回归与交付说明

**入口：** `crates/true-strike-bin/tests/`、`bin/bootstrap_actor_recovery_tests.rs`、`crates/true-strike-tools/`、`tests/fixtures/config/`、`tests/acceptance/v1_tests.tsv`、根 README、`docs/tutorial/user-guide.typ`。

- 用正式装配、临时绑定文件和多路 fake 串起[集成场景](acceptance.md)。复用已有 workflow 和 helper，保留原有单路颜色、轮廓、保存、取消、关机覆盖。核对内联 JSON、示例、测试索引和可选 feature 的接口变动。
- 更新新建、绑定、编辑开路、局部测试、整件生产和故障恢复说明。提供可重读的单路及双路方案示例和独立绑定示例，设备 ID 使用示意值。按 D1–D4 同步消息表、状态矩阵和加载/异常边界。核实现场记录所需数据可获取。缺失时用现有 tracing 在采集侧按路汇总成功帧数和协商参数，在 Controller 按检查 ID 关联请求开始与结果提交时间，避免逐帧日志。

**验收 R、M：** 通过非 GUI 全量门禁，由用户在 Wayland 环境完成 GUI 测试与离线操作核对。核查默认生产依赖、示例和手册与实际入口一致。完成 CP3。

### WU14　在目标工控机完成现场验证

**入口：** [现场清单 H](acceptance.md)、生产程序、实际相机组合与接线、代表性工件。

**验收 M 的设备操作、H：** 由现场人员按实际组合提交可复核记录，包含相机身份与模式、持续更新、换件对应关系、异常隔离、检测效果和整件耗时。对未通过或未测组合单独标注；仅对已验证组合给出结论。
