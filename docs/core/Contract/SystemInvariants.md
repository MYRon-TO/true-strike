# 系统级不变量规约

本文按 [系统级不变量整理与维护指南](./SystemInvariantsGuide.md) 的性质轴，汇总跨组件的核心不变量。整体规约索引见 [行为规约](../Contract.md)。

本文只保留跨组件结论。组件内部约束及具体行为以对应状态、消息、资源和执行规约为准。

## 1. A1 权威与状态所有权

1. **SI-A1-01 应用状态单一权威**：App Controller 必须是 `ApplicationLifecycle`、`AppState` 及模式资源的唯一领域所有者，并串行裁决其转换；GUI、Scheme Manager 和各 Actor 不得持有或独立转换 `AppState`。
2. **SI-A1-02 检查状态单一权威**：Inspection Actor 必须是 InspectionTaskState 的唯一所有者，并串行裁决检查申请、取消请求、计时器消息和 WorkerOutcome；App Controller 不得以申请响应或状态投影维护第二份检查运行状态。
3. **SI-A1-03 摄像头状态与能力单一权威**：采集会话中，Camera Actor 必须是摄像头、Camera SDK 及其采集缓冲区的唯一访问者，并唯一裁决摄像头状态；GUI 和 App Controller 不得直接访问摄像头。
4. **SI-A1-04 最新帧单一写入者**：每个 `CaptureId` 的 Camera Actor 是对应最新帧位置的唯一写入者；GUI 和 App Controller 只能读取 Store。
5. **SI-A1-05 展示对象单一领域真值**：App Controller 当前模式的 `optional_presentation` 必须是最近一次 InspectionPresentation 的唯一领域真值；GUI 只能持有不可变最新快照，不得成为第二状态所有者。
6. **SI-A1-06 取消信号单一控制者**：只有 Inspection Actor 可以设置当前任务的 CancellationSignal；Worker、Inspection Core 和算子只能观察，不得复位或替换该信号。
7. **SI-A1-07 草稿提交单一权威**：App Controller 必须是 Draft Config 与编辑会话 `draft_version` 的唯一提交者；GUI 只能持有包含完整 StageConfig（包括 `display_name`）的不可变快照，不得直接修改草稿或成为第二提交者。
8. **SI-A1-08 配对与映射权威**：App Controller 必须唯一管理按设备打开的会话、正式通道映射和至多一个临时配对。Home 模式资源不含绑定或采集会话；临时预览属于独立配对上下文。GUI 暂存分配不得用于提取或检查。

GUI 只读算子目录只能作为查询视图存在，不得反向取得注册表或执行能力。

## 2. A2 状态合法性与守卫

1. **SI-A2-01 生命周期与业务状态一致**：`AppState` 只在 ApplicationLifecycle 为 `Running` 时有效；进入 `ShuttingDown` 后，原 AppState 不得继续作为可观察或可操作的业务状态，ApplicationLifecycle 不得恢复为 `Running`。
2. **SI-A2-02 命令守卫优先**：普通应用命令只有在 ApplicationLifecycle 为 `Running` 时才能进入 AppState 守卫裁决；生命周期或模式不匹配时不得执行命令内容，不得提交状态或资源变化。
3. **SI-A2-03 单一活动检查**：Inspection Actor 同一时间最多持有一个尚未终止的已接受任务；Inspection Worker 同一时间最多接受并执行一个检查任务。`Running` 和 `Cancelling` 均必须拒绝新检查申请。
4. **SI-A2-04 Actor 关闭守卫**：Inspection Actor 只有在任务状态为 `Idle` 时才能关闭；Inspection Worker 只有在不存在活动任务和待交付 WorkerOutcome 时才能关闭。
5. **SI-A2-05 Camera 会话停止不可逆**：单个 Camera Actor 进入 `Stopping` 后不得再发布 Frame，进入 `Stopped` 后不得重启；每次实际打开设备必须创建新 Actor，复用有效会话不得重复打开。
6. **SI-A2-06 Cancelled 状态约束**：当前任务匹配的 `Cancelled` 只能正常终结 `Cancelling` 中的任务；Inspection Actor 在 `Running` 中收到该输出必须视为内部不变量破坏并直接 `panic`。
7. **SI-A2-07 配对守卫**：配对只能始于 Home 或 EditMode；Home 配对未取消不得进入编辑。确认前必须依次通过生命周期、模式、配对身份与来源、草稿版本或重读的生产方案、完整分配校验。每通道恰一项，设备不得重复，只有编辑可显式离线。

## 3. A3 身份、关联与作用域

1. **SI-A3-01 标识生成与唯一性**：App Controller 必须在每次进入 EditMode 或 ProductionMode 时生成 `ModeSessionId`；Inspection Actor 必须在接受检查申请时生成 `inspection_id`；Camera Actor 必须为每个已发布 Frame 生成 `frame_id`。每次开始配对必须使用新 `PairingId`，每次打开设备必须使用新 `CaptureId`。上述各类标识在同一应用运行期间必须唯一且不得复用；标识空间耗尽或无法保证唯一时直接 `panic`。
2. **SI-A3-02 会话与任务身份分离**：`ModeSessionId` 用于标识模式会话、校验编辑配对来源、隔离模式事件和返回 Home 时的会话级取消；`inspection_id` 用于具体任务、WorkerOutcome、任务计时器及该次受理与结果关联，二者不得互相替代。
3. **SI-A3-03 任务身份完整传递**：Inspection Actor 构造的 InspectionMetadata 在单次检查中必须不可变，并随 Worker 任务和检查领域事件传递；WorkerOutcome 和任务计时器必须携带对应 `inspection_id`。
4. **SI-A3-04 返回 Home 取消作用域**：从工作模式返回 Home 时，必须使用被关闭模式的 `ModeSessionId` 请求取消当前属于该会话的唯一任务；迟到或会话不匹配的取消通知不得影响其他会话任务。
5. **SI-A3-05 过期输入隔离**：身份不匹配、状态不适用或任务已经终止的 WorkerOutcome、计时器消息和会话级取消不得改变当前状态、资源或取消原因。
6. **SI-A3-06 领域事件会话隔离**：InspectionEvent 只有在 ApplicationLifecycle 为 `Running`、当前 AppState 为 EditMode 或 ProductionMode，事件携带的 `ModeSessionId` 与当前模式一致，且 `inspection_id` 匹配当前模式仍处于 `Accepted` 展示状态的最近受理时，才允许更新当前模式；其他 InspectionEvent 必须整体丢弃。
7. **SI-A3-07 采集身份匹配**：读帧必须匹配当前有效 `CaptureId`，提取和检查只能按正式映射取帧。复用同一会话可沿用其最新帧；换源必须清除旧源预览缓存。迟到帧和断流通知不得影响其他会话。

## 4. A4 原子性与提交一致性

1. **SI-A4-01 状态与资源同边界提交**：状态转换及其资源取得或释放必须由状态所有者在同一逻辑提交边界保持一致；状态外准备只有在操作成功后才能成为领域状态资源。
2. **SI-A4-02 失败不产生部分提交**：业务失败、申请拒绝、消息丢弃和事件过滤不得改变原状态或已提交资源，并必须释放未提交资源及被丢弃载荷。
3. **SI-A4-03 模式进入全有或全无**：编辑模式提交已校验的草稿和空设备会话集合；生产模式只在本次选择恰好覆盖全部方案通道且设备全部打开后提交。进入失败时只释放本次新增资源，保留 Home 及已有配对。
4. **SI-A4-04 方案发布全有或全无**：Inspection Plan 只有在所有可执行阶段和判定规则完整构建成功后才能跨组件发布；部分构建结果不得进入模式状态或检查申请。
5. **SI-A4-05 检查接受提交边界**：Worker 接受任务之前，Inspection Actor 不得提交 `Running` 或返回 `Accepted`；`Accepted` 返回时，Actor 必须已经处于 `Running`，Worker 必须已经接受任务并开始执行超时计时。
6. **SI-A4-06 检查终止提交边界**：Inspection Actor 必须先构造可独立存活的终止事件所需载荷，再释放任务上下文并提交 `Idle`；关机等待响应只能在任务资源已释放且 `Idle` 已提交后完成。
7. **SI-A4-07 Presentation 原子替换**：只有通过 SI-A3-06 过滤的 InspectionCompleted 或 InspectionFailed 才能原子替换当前模式的 Presentation 及该次来源；匹配的 InspectionTimedOut 只更新最近受理的展示状态。最近受理投影不参与 Actor 运行或取消裁决，申请拒绝不改变该投影及最近结果。
8. **SI-A4-08 启动成功提交边界**：应用启动不得创建 Camera Actor、打开设备或等待首帧；非摄像头核心组件准备完成后提交 Home 与 `Running`。
9. **SI-A4-09 保存提交一致性**：保存草稿只有在完整校验、方案实际构建和配置文件原子替换均成功后，才能原子提交新的内存 `revision` 与 `draft_version`；业务失败时原文件和两个已提交版本均必须保持不变。保存成功只保证同一运行环境中的原子替换和后续读取一致，不承诺掉电或操作系统崩溃后的持久性。
10. **SI-A4-10 Frame 完整发布**：Camera Actor 只有在图像数据和摄像头元数据完整复制、`frame_id` 分配且不可变 Frame 构造完成后，才能将该 Frame 发布到 Latest Frame Store；部分 Frame 不得对消费者可见。
11. **SI-A4-11 最新值替换一致性**：Latest Frame Store 和 GUI 预览替换最新 Frame 时，必须在同一逻辑提交边界建立新引用并释放自身旧引用；替换不得修改旧 Frame 或使其他持有者失效。
12. **SI-A4-12 草稿投影提交一致性**：进入 EditMode 时必须发布 `draft_version = 0` 的完整草稿；成功修改 Draft Config，或成功保存并更新 `revision` 时，App Controller 必须递增 `draft_version`，从同一提交后的完整草稿和版本生成编辑屏幕投影，并在对应成功响应完成前提交新的 `AppViewSnapshot`；失败不得发布包含未提交草稿值或版本的快照。`draft_content_id` 随实际内容变化原子换代，单纯保存不变。

只读算子编辑目录不进入快照，也不改变草稿版本协议。
13. **SI-A4-13 单次草稿修改原子性**：一次草稿修改（`EditDraft` 或 `ModifyDraft`）只能应用一个 DraftMutation 变体；候选 Draft Config 与递增后的 `draft_version` 必须全有或全无地提交。版本冲突或字段级校验失败不得改变草稿、版本或草稿快照。
14. **SI-A4-14 阶段名称修改原子性**：`SetStageDisplayName` 必须先定位目标阶段，再校验新名称；成功只能替换目标 `display_name` 并使 `draft_version` 递增一次，不得改变 StageId、任何 StageId 引用、阶段顺序、OperatorId、参数、启用状态或 DecisionRule。目标不存在、名称校验失败或其他业务失败时，草稿与版本必须保持不变，且不得发布部分草稿快照。
15. **SI-A4-15 GUI-only 百分比**：百分比不得进入 ParameterValue、配置、描述符、Plan 或输出；模式切换和反向识别不得修改权威参数，主动修改仍只产生一次既有 mutation。
16. **SI-A4-16 目录驱动新增**：新增候选完全来自只读 OperatorEditorCatalog；未知专用表单项可见但禁用，成功只在观察目标草稿版本后按新 StageId 选择。
17. **SI-A4-17 完整映射原子提交**：确认时必须复用有效目标会话，只打开缺少的设备。全部就绪后一次切换映射并结束配对，等待多余会话释放后响应；失败只回收本次新增资源，保留配对及仍有效的旧绑定和预览，不得恢复已断流的绑定。

Stage 的 display_name 只影响展示，不改变引用或执行身份。

## 5. A5 顺序、串行化与竞争裁决

1. **SI-A5-01 状态所有者顺序裁决**：应用命令与 InspectionEvent 由 App Controller 的实际处理顺序裁决；检查申请、取消、计时器和 WorkerOutcome 由 Inspection Actor 的实际处理顺序裁决；启动、停止和采集结果由 Camera Actor 的实际处理顺序裁决。
2. **SI-A5-02 不存在跨接收方全局顺序**：系统不得假定不同接收方或不同发送方之间存在统一的消息产生顺序，也不得用发送时间、Core 返回时间或业务 UTC 时间推翻状态所有者已经提交的裁决。
3. **SI-A5-03 截止与输出竞争**：WorkerOutcome、执行截止和取消截止之间的结果必须以 Inspection Actor 的实际处理顺序确定；截止时间是 Actor 可观察的裁决边界，不证明 Worker 的物理返回时刻。
4. **SI-A5-04 首次取消固定**：第一个被 Inspection Actor 处理并实际触发 `Running → Cancelling` 的取消来源必须固定取消原因和取消截止时间；后续取消不得覆盖原因或延长截止时间。
5. **SI-A5-05 返回 Home 与事件竞争**：检查事件和 ReturnHome 必须按 App Controller 的实际处理顺序裁决；Home 提交后处理的旧会话事件不得恢复原模式或更新展示。
6. **SI-A5-06 投影顺序不可作为协议依据**：领域事件、请求响应、WorkerOutcome、关闭确认与状态投影之间不得假定观察顺序；投影不得用于证明请求完成、任务终止或组件关闭。GUI 以发起会话和本地发起顺序关联检查可靠响应，旧响应不得覆盖本次提示。
7. **SI-A5-07 Scheme Manager 操作顺序**：可能阻塞的 Scheme Manager 操作必须在独立执行环境中完成；App Controller 异步等待期间可以处理 InspectionEvent 和维持 GUI 状态发布，但不得开始处理后续应用命令，ReturnHome 和 Shutdown 也不得越过当前命令。
8. **SI-A5-08 编辑串行观察**：GUI 一次只提交一条携带当前 `draft_version` 的 `EditDraft`。成功后，GUI 收到可靠响应和版本不低于响应版本的编辑屏幕快照后才允许再次编辑。两者可按任意顺序到达。失败后，GUI 收到响应即可继续使用当前快照，不清空输入。替换有未提交输入的表单前须让用户先提交、明确放弃或取消操作，不影响其他表单。
9. **SI-A5-09 命令状态投影边界**：App Controller 开始处理前台命令时必须先发布 `Executing(command_seq, operation)`；等待期间发布的快照保持同一执行状态；命令成功或业务失败时必须先提交领域变化，再发布 `Idle`，最后完成可靠响应。排队命令不得改变当前投影，最新值通道可以跳过短暂状态。
10. **SI-A5-10 命令状态非协议依据**：`command_status` 和 `command_seq` 只用于观察当前前台命令及区分投影世代，不得用于证明命令成功、失败或完成，也不提供取消、截止或恢复能力。
11. **SI-A5-11 名称修改乱序观察**：`SetStageDisplayName` 的可靠成功响应与对应 `draft_version` 的完整不可变草稿快照不规定 GUI 观察顺序；观察到更高版本也表示目标提交已被观察。旧快照仍物理存活不得使旧版本重新取得逻辑有效性。
12. **SI-A5-12 ReturnHome 资源顺序**：必须先结束配对、等待临时和正式会话释放、清空 Store，再提交 Home，随后发送旧会话检查取消并响应。已在 Home 也必须回收配对后才响应，不得发送检查取消。

## 6. A6 资源生命周期与隔离

1. **SI-A6-01 SDK 缓冲区隔离**：Frame 发布前必须完整复制图像数据和摄像头元数据，不得保存对 Camera SDK 缓冲区的借用；SDK 缓冲区复用或释放不得影响已发布 Frame。
2. **SI-A6-02 共享资源独立存活**：Frame、Inspection Plan、InspectionPresentation 和状态快照跨组件传递时不得借用发送方内部状态；释放一个持有者的共享引用不得使其他合法持有者的对象失效。
3. **SI-A6-03 最新值不积压**：Camera Actor 不得等待 Frame 消费者或建立待处理帧队列；Latest Frame Store 和 GUI 预览必须采用替换式最新值语义，不得积压 Frame。
4. **SI-A6-04 检查输入固定**：每个被接受的检查在 WorkerOutcome 产生前必须固定 FrameSet、执行方案和完整任务上下文。方案所需通道、帧组和元数据的通道集合完全一致；后续 Frame、配置文件、草稿、生产方案或应用模式变化不得改变任务输入。
5. **SI-A6-05 取消期间保留上下文**：`Cancelling` 必须继续持有完整任务上下文，直至当前任务匹配的 WorkerOutcome 被 Inspection Actor 处理；系统不得通过释放任务资源伪造取消完成。
6. **SI-A6-06 任务资源终止**：每个任务终止时，Inspection Actor 必须撤销或失效任务计时器，Actor 和 Worker 必须释放各自持有的 FrameSet、执行方案、CancellationSignal 和执行临时资源；进程因致命错误终止时除外。
7. **SI-A6-07 过滤与丢弃释放**：申请被拒绝、WorkerOutcome 过期、消息被丢弃或 InspectionEvent 被过滤时，接收边界必须释放该申请或消息持有的全部载荷，不得恢复已经释放的领域资源。
8. **SI-A6-08 Presentation 独立存活**：InspectionPresentation 必须持有关联 Frame，并能独立于 Inspection Actor 的任务上下文继续存活；超时、返回 Home 和关机取消不得构造 Presentation。
9. **SI-A6-09 Plan 展示身份固定**：Inspection Plan 的每个可执行阶段必须保留构建时的 `display_name`；任务接受后，后续草稿名称修改或配置文件变化不得改变该任务的展示身份。`display_name` 不得参与阶段身份、引用、输出关联或执行裁决。
10. **SI-A6-10 颜色候选来源固定**：提取命令固定的 Frame 和 ROI 必须贯穿测量及候选预览；Latest Frame 后续更新不得改变候选来源。颜色与轮廓候选均须核对会话、版本、通道、所属表单、来源和代次，观察或复核选择不改变归属。候选 Frame 只从 App Controller 成功响应转移给 GUI，并在取消、应用完成或失败、适用性变化及关机时释放。
11. **SI-A6-11 摄像头会话隔离**：每台设备至多一个活动会话，可同时供正式绑定和临时预览使用。每次打开必须从空帧位置开始。断流必须使该会话、绑定和最新帧失效，重开须人工重选，不得改变已固定的检查输入。
12. **SI-A6-12 条件化关机**：关机必须结束配对，只在活动 Camera Actor（含临时预览）存在时先停止摄像头，不存在则跳过；检查取消及其后关闭顺序不变。
13. **SI-A6-13 预览与绑定回收**：停止预览或取消配对只能释放临时占用，不得停止正式绑定会话。编辑删除通道必须立即回收该路绑定会话及其预览。需要停止时必须等待设备释放再响应。

## 7. A7 协议基数与交付语义

1. **SI-A7-01 请求响应基数**：每个被接收的命令、申请和控制请求必须恰好完成一次响应；进程因致命错误终止时除外。
2. **SI-A7-02 Worker 终止输出基数**：每个被 Worker 接受的任务必须恰好产生一个 WorkerOutcome；Worker 不得为同一任务发送多个终止输出或隐式重试任务。
3. **SI-A7-03 可靠交付与最新值分离**：命令响应、申请响应、控制响应、WorkerOutcome 和 InspectionEvent 不得通过可丢弃的最新值通道传递；状态投影和 AppViewSnapshot 可以替换、合并或跳过中间版本。
4. **SI-A7-04 返回 Home 取消无需响应**：CancelInspectionForSession 必须是无需响应的会话级通知；App Controller 不得等待该通知完成后才提交或完成 ReturnHome。
5. **SI-A7-05 重复关机附着**：首次 Shutdown 必须启动唯一关机流程；后续 Shutdown 必须附着到该流程并等待同一个完成结果，不得启动第二套关闭副作用。
6. **SI-A7-06 重复组件关闭幂等**：重复停止 Camera Actor、关闭 Inspection Worker 或关闭 Inspection Actor 必须按各自协议附着现有流程或幂等确认，不得重复执行设备和线程关闭副作用。
7. **SI-A7-07 投影不得替代可靠协议**：任何组件不得依据 Actor Projection 或 AppViewSnapshot 决定请求是否成功、任务是否终止、关闭是否完成或关机是否可以推进。
8. **SI-A7-08 可靠消息恰好一次入队**：进程内可靠消息基础设施对每次成功发送必须恰好入队一次，不得自行复制或重试；发送成功不表示已经处理，发送失败或接收能力意外关闭必须直接 `panic`。

## 8. A8 不可变性、确定性与副作用边界

每个阶段在整份方案中只有一个身份和一个所属通道。只有工件规则可以组合不同通道的输出。仅当完整检查的全部必需通道都执行成功时，系统才求值工件规则。

1. **SI-A8-01 跨组件对象不可变**：已发布的 Frame、Inspection Plan、InspectionPresentation、InspectionMetadata、组件状态投影和 AppViewSnapshot 必须保持业务不可变。
2. **SI-A8-02 Core 显式输入**：Inspection Core 只能在 Inspection Worker 中执行，并且只能使用当前任务显式提供的 FrameSet、执行方案、CancellationSignal 及执行上下文。
3. **SI-A8-03 Core 与算子副作用隔离**：Inspection Core 及其算子不得访问 AppState、Latest Frame Store、配置文件、GUI 或未声明的全局业务状态，不得执行设备控制、持久化或应用消息等外部业务副作用。
4. **SI-A8-04 方案执行稳定**：Inspection Actor、Inspection Worker 和 Inspection Core 不得构建或修改 Inspection Plan；完整校验成功后实际构建的方案必须完整成功，否则直接 `panic`。
5. **SI-A8-05 空执行方案显式判定**：完整方案即使没有可执行阶段，也必须执行显式工件规则。单通道测试不产生判定。
6. **SI-A8-06 阶段输出与派生产物隔离**：已提交阶段输出和已发布派生产物不得修改；阶段失败或取消不得提交部分输出；同一 ArtifactKind 只能有一个注册生产语义，算子只能通过 Provider 按构建期绑定的键请求产物，任务级缓存不得跨检查共享。

GUI 只读算子目录不是任务资源，也不携带执行能力。
7. **SI-A8-07 展示元数据无重复真值**：InspectionCompleted 和 InspectionFailed 的 InspectionMetadata 只能由其 InspectionPresentation 携带；InspectionTimedOut 的 InspectionMetadata 只能由事件自身携带；InspectionResult 和 InspectionError 不得保存重复副本。
8. **SI-A8-08 草稿快照不可变边界**：包含 `display_name` 的 DraftConfigSnapshot 发布后必须保持不可变；GUI 持有旧快照可以延长名称值的物理存活期，但不得延长旧草稿、旧模式或旧会话的逻辑有效期。
9. **SI-A8-09 颜色测量单一实现**：正式 `color_mean_match` 检查与颜色目标提取必须共享同一 ROI 栅格化、遍历、RGB 均值和 RGB→HSV 纯测量逻辑；GUI 不得执行像素遍历或颜色转换。
10. **SI-A8-10 候选与草稿隔离**：颜色候选只是 GUI 本地编辑辅助值，不等于草稿或已提交参数，不得进入 AppViewSnapshot、DraftConfigSnapshot 或 InspectionPresentation；新增确认只填表，已有阶段确认只能通过一次既有 `ReplaceStageParameters` 提交 target，并保留 ROI 和 tolerance。

## 9. A9 进展、终止与故障边界

1. **SI-A9-01 已接受任务终止**：每个被接受的检查最终必须通过匹配 WorkerOutcome 使 Inspection Actor 回到 `Idle`，或因已声明的致命错误终止进程；任务终止不表示 Worker 工作线程退出。
2. **SI-A9-02 Cancelling 终止条件**：`Cancelling` 必须持续到当前任务匹配的 WorkerOutcome 被处理；进入 `Cancelling` 后的 Completed 和 Failed 只能证明任务终止，其业务载荷必须丢弃，不得生成正常结果或失败展示。
3. **SI-A9-03 取消宽限期故障边界**：Inspection Actor 在匹配 WorkerOutcome 之前先处理适用且匹配的取消截止消息时，必须直接 `panic`；系统不得强制终止 Worker 工作线程并伪造正常取消完成。
4. **SI-A9-04 超时事件终点**：InspectionTimedOut 只能在固定取消原因为 `Timeout`、匹配 WorkerOutcome 已被处理、任务资源已释放且 `Idle` 已提交后产生；ReturnHome 或 Shutdown 取消不得产生 InspectionEvent。
5. **SI-A9-05 普通命令在关机期间终止**：首次 Shutdown 提交 `ShuttingDown` 后，后续普通应用命令必须立即返回 `ShuttingDown`，不得等待关机完成或执行业务内容。
6. **SI-A9-06 关机依赖顺序**：优雅关机必须先等待 Camera Actor 确认 `Stopped`，再取消并等待当前检查实际回到 `Idle`，随后关闭 Inspection Worker 和各 Actor，最后释放应用状态、Store 和发布边界。
7. **SI-A9-07 Terminated 完成条件**：ApplicationLifecycle 只有在核心运行组件已停止，任务入口、执行线程和通信资源已关闭，AppState、Latest Frame Store、状态发布边界及核心所有者持有的其他运行期资源已按依赖顺序释放后，才能进入 `Terminated`。`Terminated` 不等待 GUI 本地不可变共享引用物理销毁，但这些引用从 `ShuttingDown` 起不得再作为业务操作依据。
8. **SI-A9-08 致命错误不得降级**：内部契约、协议、不变量或基础设施失效不得转换为业务错误、InspectionError、伪造的 InspectionEvent 或 `Terminated`；`panic` 不保证业务级回滚或优雅资源释放。
9. **SI-A9-09 Scheme Manager 操作无截止**：不为配置读取、解析、校验、方案构建和保存设置截止时间，也不保证其有界完成；操作及后续排队命令可以无限等待，但不得阻塞 GUI、Actor 或异步运行时执行线程。
10. **SI-A9-10 组件关闭截止**：Camera 停止、Inspection Worker 关闭和各 Actor 关闭必须分别使用应用级固定截止；对应确认与截止以关机协调方的实际处理顺序裁决，截止先被处理时直接 `panic`，且不得伪造 `Stopped`、`Closed` 或 `Terminated`。


## 10. 轮廓契约不变量

1. **SI-SHAPE-01 单一模板语义**：匹配与候选提取必须复用同一固定预处理、4 px ROI 边界保护带和模板构造/编码语义；轮廓接触或穿过 ROI 不构成失败；模板构建后不可变并由 Plan 持有。
2. **SI-SHAPE-02 有界确定性**：模板点数、尺寸、解码分配、搜索范围、候选顺序、数值量化、临时内存和取消响应均必须满足[轮廓模板匹配算子规约](../Operators/ShapeTemplateMatch.md)的固定上限；不得以随机、哈希或并行归并改变结果。
3. **SI-SHAPE-03 业务结果边界**：普通不匹配、无待测有效边缘、边界保护带过滤、破损、额外边缘及超限必须产生完整 `Completed` 测量，不得降格为执行错误；配置/模板无效必须在构建前成为 `ConfigInvalid`。
4. **SI-SHAPE-04 提取候选隔离**：`ExtractShapeTemplate` 必须固定显式 ROI/阈值与最新 Frame，并共享生产 shape 语义；候选只经可靠响应转移给 GUI，不进入草稿或任何快照/Presentation。失败或取消发送零个草稿 mutation。
5. **SI-SHAPE-05 ExistingStage 保留**：重提取确认只用一次 `ReplaceStageParameters` 替换 ROI、两阈值和 template；六项搜索/容差、display_name、StageId、OperatorId、enabled 保持当前权威值，版本冲突不自动重试。
6. **SI-SHAPE-06 固定结果身份**：有序 `stage_outputs` 与 `PresentationStageIdentity` 均来自任务固定 Plan；名称只用于显示，唯一关联键是 StageId，后续草稿、生产快照或文件变化不得改写。
7. **SI-SHAPE-07 固定 Frame 图元**：可视化坐标只属于 Presentation 中对应通道的固定 Frame；shape 四类 semantic 按 descriptor 和阶段顺序稳定合并，颜色保持 None，GUI 不重算算法图元。
8. **SI-SHAPE-08 原子结果**：Core 仅在全部阶段、判定和最终取消检查成功后一次提交完整 stage_outputs、测量、缺陷和图元；Failed 或 Cancelled 不得泄露部分结果。
