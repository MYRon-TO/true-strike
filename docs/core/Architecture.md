# 视觉检测系统架构

[v3 产品范围](./Scope/v3.md)定义使用场景，[行为规约](./Contract.md)定义系统的可观察行为。本文描述多通道工件检查的目标结构。

## 1. 以工件为检查单位

**一份产品方案描述一个工件，一条视觉通道描述一个局部视野，一次完整检查产生一个工件结论。** 单摄像头方案只有一条通道，采用相同的执行路径。

```text
产品方案 ──→ Scheme Manager ──→ Inspection Plan
   │                            ├─ 各通道的 ChannelPlan
   │ 所需 ChannelId             └─ 一份工件判定规则
   ▼                                      │
App Controller ←── GUI 确认整批配对       │
   │ 已生效映射                           │
   ├─ left  → 采集会话 B → 最新帧 ──┐     │
   └─ right → 采集会话 A → 最新帧 ──┤     │
                                    ▼     ▼
                          固定 FrameSet 和 Plan
                                    │
                             Inspection Actor
                                    │
                            Worker / Inspection Core
                            ├─ left  阶段输出
                            ├─ right 阶段输出
                            └─ 汇总后执行工件判定
                                    │
                           一次检查的终止事件
```

`ChannelId` 表示方案中的逻辑通道，也是检查固定图像和结果的归属。`device_id` 定位本次选择的摄像头，例如 V4L 视频节点；重新接线后同一路径可能指向另一台设备。`CaptureId` 标识一次打开的采集会话。通道顺序、设备枚举顺序和任务完成顺序均不决定图像归属。

## 2. 组件与所有权

| 组件 | 持有或负责的资源 | 边界 |
| --- | --- | --- |
| App Controller | 模式、草稿、生产 Plan、临时配对上下文、采集会话集合和正式绑定 | 校验并提交映射，按映射固定检查输入，协调会话复用和释放。 |
| Camera Actor | 一次打开的设备、采集循环、缓冲区和该采集会话的写入权 | 独立采集和停止。采集不依赖逻辑通道。 |
| Latest Frame Store | 每个 `CaptureId` 对应的最新 `Shared<Frame>` | 每个位置只有一个写入者。配对预览和正式取图分别通过各自的有效映射读取。 |
| GUI | 方案候选路径、设备清单、暂存分配及预览引用 | 区分已生效与待确认的分配，通过应用接口读取画面和提交命令。 |
| Scheme Manager | 方案校验、编译和保存过程中的临时资源 | 只处理产品数据，构建方案不打开摄像头。 |
| Inspection Actor | 唯一在途检查的元数据、固定帧组、Plan、取消与截止状态 | 统一受理、取消和提交终止事件。每路不另设检查会话。 |
| Worker / Inspection Core | 本次任务的执行上下文、各通道输出和工件判定 | 只使用固定输入，不回读实时画面、草稿或设备。 |

通道标识和帧归属属于共享领域数据。方案、引用解析和判定属于 inspection；临时绑定、会话协调和命令属于 application；设备协议和采集参数设置属于 adapter。算子只处理本通道的单张规范 Frame。

## 3. 应用状态与控制

### 3.1 ApplicationLifecycle

```text
Starting → Running → ShuttingDown → Terminated
```

ApplicationLifecycle 描述应用进程生命周期，独立于 GUI 业务模式。`AppState` 仅在 `Running` 期间有效。进入 `ShuttingDown` 后拒绝后续普通命令，并启动异步、严格分阶段的关机协调：存在活动 Camera Actor 时先停止并等待它释放设备（不存在则跳过），再取消并等待当前检查，随后关闭 Worker 和 Actor、释放核心应用资源。Camera 停止和各组件关闭使用应用级固定截止；异步等待不得阻塞 GUI、Actor 或运行时执行线程。`Terminated` 不等待 GUI 本地不可变共享引用物理销毁，但这些引用在 `ShuttingDown` 中不再具有业务逻辑有效性。

### 3.2 AppState

```text
AppState
├── Home
├── EditMode
└── ProductionMode
```

三个状态互斥，由 App Controller 唯一持有。应用状态的定义和转换不属于 GUI 展示逻辑。

```text
EditMode
├── mode_session_id: ModeSessionId
├── config_path
├── draft_config
├── draft_version: u64
├── draft_content_id: DraftContentId
├── latest_accepted
├── presentation_source
└── optional_presentation

ProductionMode
├── mode_session_id: ModeSessionId
├── config_path
├── loaded_config
├── production_plan
├── latest_accepted
├── presentation_source
└── optional_presentation
```

Home 不持有文件选择结果、检查配置、检查方案、设备绑定或 `ModeSessionId`。ProductionMode 的方案始终有效且不可变。

设备配对是 Home（生产准备）或 EditMode（编辑）中的工作空间。App Controller 在 `AppState` 之外管理至多一个临时配对上下文，以 `PairingId` 关联本次设备清单、预览及来源。生产准备关联所选方案路径；编辑配对沿用当前编辑会话和草稿。结束配对后，旧请求和画面失去对该工作空间的效力。

### 3.3 App Controller

App Controller 的职责：

- 持有唯一的 `AppState`；
- 持有并转换 `ApplicationLifecycle`；
- 串行执行模式转换并维护模式资源；
- 创建和管理 `ModeSessionId`；
- 调用 Scheme Manager 完成配置操作；
- 校验并原子提交单个 DraftMutation，维护编辑会话 `draft_version`；
- 维护并发布当前前台命令的 `command_status` 纯值投影；
- 通过 Scheme Manager 查询方案通道，管理按设备启动的预览和采集会话，校验完整目标映射并一次提交；
- 按已生效的 `ChannelId → CaptureId` 映射固定检查帧组或提取所需的单路帧；
- 处理 `ExtractColorTarget`：严格守卫后固定现有阶段的权威 ROI 或新增阶段请求的显式 ROI，以及最新 Frame；在独立阻塞执行环境调用共享颜色测量，并以可靠响应把候选转移给 GUI；
- 处理 `ExtractShapeTemplate`：严格守卫后固定请求显式 ROI/阈值和最新 Frame，在独立阻塞执行环境调用共享 shape 生产提取，并以可靠响应把候选转移给 GUI；不建立 Authoring Actor；
- 向 Inspection Actor 提交已经完成模式级准备的检查请求；
- 接收检查事件，将领域状态纯投影为不可变的 GUI 最新值快照；
- 返回主页时按被关闭的 `ModeSessionId` 请求取消属于该会话的当前任务，关机时在摄像头停止后取消并等待当前任务。

GUI、Scheme Manager 和 Inspection Actor 均不持有 `AppState` 副本。Inspection Actor 不读取共享的应用模式。

## 4. 帧与采集

### 4.1 Frame

```text
Frame
├── frame_id: FrameId
├── captured_at: UtcTimestamp
└── image: Rgb8Image
```

Frame 持有应用自有的 `Rgb8Image`，发布后通过不可变共享引用传递。相机复用采集缓冲区不影响已发布的图像。通道、布局、尺寸和采集转换规则见[规范 Frame 规约](./Contract/FrameFormat.md)。

### 4.2 Camera Actor 与延迟会话

应用启动和查询方案通道时不打开设备。进入配对工作空间时枚举设备，用户可在分配通道前预览一台或多台设备。应用核心持有摄像头工厂；枚举、打开和采集在独立阻塞执行环境中进行。

每次打开设备创建新的 `CaptureId` 和 Camera Actor。该 Actor 独占设备、Camera SDK、采集循环和缓冲区，构造不可变 Frame，写入本次采集的最新帧位置。已有采集会话可供配对预览复用，同一设备同时最多打开一次。

单个会话 Actor 的状态为：

```text
NotStarted → Capturing → Stopping → Stopped
```

`Stopping` 后不再发布 Frame，`Stopped` 后该 Actor 不可重启；再次进入工作模式必须创建新 Actor，而不是复用旧 Actor。打开失败时 Actor 清理临时 SDK 资源并退出，不进入活动应用状态；这是可恢复业务失败而非 `panic`。内部通信破坏等未声明内部错误仍按通用致命错误规则处理。

配对、编辑与生产均使用 MJPG、1280 × 720、设备端 15 帧/秒持续采集，逐帧解码。分批辨认只改变预览的设备集合，已绑定通道继续采集。

### 4.3 Latest Frame Store

Latest Frame Store 启动时为空。每个 `CaptureId` 对应一个初始为空的帧位置：

- Camera Actor 是唯一写入者；
- GUI 和 App Controller 可以读取；
- Store 只保存一个最新帧共享引用；
- 替换不修改旧帧，也不等待消费者。

GUI 根据配对或通道投影中的采集身份读取预览。App Controller 只通过正式绑定取图，按 `ChannelId` 形成检查的 `FrameSet`。各路图像不要求同时曝光。断流或停止使对应帧位置失效；同一设备重开使用新位置。映射改变、预览刷新和设备关闭均不改变已经固定的输入。

### 4.4 配对与绑定提交

```text
设备 A → Camera Actor A → 最新帧 A ─┬─ 配对预览：设备 A
                                    └─ 正式绑定：右端 → A
设备 B → Camera Actor B → 最新帧 B ─── 配对预览：设备 B（尚未绑定）
```

设备 B 在确认前只能用于辨认视角。若用户将右端改配到 B，Controller 按整个目标映射检查唯一性，复用仍有效的 B，准备缺少的采集会话。全部就绪后一次切换映射，右端此后读取 B 的最新帧。若另一路同时改配到 A，A 继续采集；否则回收不再使用的 A。交换两路时改变的是映射，Actor 仍写入各自原来的帧位置。

编辑从空映射开始，允许部分通道离线。生产准备在确认时重新读取方案，只有全部必需设备同时启动成功才提交生产模式。确认失败只释放本次新增资源；取消配对释放临时预览。两者均保留仍有效的正式绑定。具体守卫、删除与断流行为见[配对用例](./Contract/UseCases.md#11-选择通道和设备)。

## 5. 配置与检查方案

### 5.1 配置模型

```text
InspectionSchemeConfig
├── scheme_id
├── revision
├── name
├── channels[]
│   ├── channel_id
│   ├── display_name
│   └── stages[]
└── decision_rule

StageConfig
├── stage_id
├── display_name
├── operator_id
├── enabled
└── parameters
```

程序维护固定的检查算子注册表。配置只引用已注册算子，不包含可执行代码或任意函数地址。

### 5.2 Inspection Plan

Inspection Plan 是从有效配置构建的不可变执行方案。它包含按通道排列的 ChannelPlan 和一份工件判定规则。每个 ChannelPlan 只描述本通道的有序阶段。每个可执行阶段保留构建时的 `stage_id` 和 `display_name`：前者是引用、输出关联、内部选择和执行裁决的唯一阶段身份，后者只用于展示且允许重复；后续草稿或文件变化不改变既有 Plan 的展示身份。

生产方案由 ProductionMode 持有；测试方案只由对应的单次检查任务持有。两者均不使用空值表示缺少方案，但阶段列表可以为空。

生产模式按 `ChannelId` 组织阶段预览，每项采用封闭结构，不泄漏任意参数值或可执行对象：

```text
ProductionStagePreview
├── stage_id
├── display_name
├── enabled
└── visualization: ProductionStageVisualization

ProductionStageVisualization
├── ColorRoi(NormalizedRoi)
├── ShapeSearchRoi(NormalizedRoi)
└── None
```

当前 `color_mean_match` 映射为 `ColorRoi`，`shape_template_match` 映射为 `ShapeSearchRoi`，没有已登记 projector 的算子映射为 `None`。生产 projector 在 composition root 登记并只解析已验证参数。该快照不得暴露任意 `ParameterValue`、可执行算子、`OperatorDescriptor` 或 Inspection Plan。GUI 展示阶段时优先显示 `display_name` 并同时显示 `stage_id` 以区分重复名称；GUI 的内部选择仍只使用 `stage_id`。

### 5.3 Scheme Manager

Scheme Manager 不持有 AppState、当前模式、编辑草稿或当前方案。其职责：

- 读取和解析指定配置文件；
- 校验配置；
- 构建不可变 Inspection Plan；
- 保存 App Controller 提供的有效草稿；
- 返回配置读取、校验和保存业务错误；完整校验成功后的方案构建失败直接 `panic`。

文件访问和持久化副作用集中在该边界内。

## 5.4 GUI 编辑辅助边界

容错度百分比仅是 GUI 编辑方式，不进入 `ParameterValue`、配置文件、算子描述符、Inspection Plan 或执行输出。颜色映射为 `h_deg=30.0×p, s=0.20×p, v=0.20×p`；轮廓映射为 `maximum_match_distance=6.0×p, minimum_edge_coverage=1.0-0.46×p, maximum_missing_ratio=0.46×p`。反向识别必须枚举 0..=100 并复用正向函数逐字段精确比较。

阶段新增候选只来自注入 GUI 的只读 `OperatorEditorCatalog`，保持目录顺序并以 `OperatorId` 作为内部身份。GUI 可为已知算子提供专用表单；目录中无专用表单的算子仍显示，但添加禁用且不得伪造参数。

## 6. 检查执行

### 6.1 Inspection Actor

Inspection Actor 串行管理测试检查和生产检查。其组件生命周期与任务状态分离：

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
├── cancellation_reason
└── cancellation_deadline
```

InspectionMetadata 中的 `started_at` 是业务 UTC 时间；执行起点和两个截止时间使用进程内单调时钟，仅属于 Actor 运行上下文。Inspection Actor 接收已经固定帧和方案的请求，不读取 AppState、Latest Frame Store 或配置文件。

`Running` 和 `Cancelling` 均持有任务资源并拒绝新检查。第一个触发 `Cancelling` 的原因固定，重复取消不覆盖原因或延长截止时间。`Cancelling` 持续到收到当前任务匹配的 `Completed`、`Failed` 或 `Cancelled`；三者均证明当前检查任务执行已经终止，但取消后的完成输出和失败错误不进入业务结果。任务回到 `Idle` 后，Actor 才能关闭。

### 6.2 InspectionMetadata

```text
InspectionMetadata
├── inspection_id
├── mode_session_id
├── inspection_kind
├── scope: Channel(ChannelId) | Workpiece
├── frame_ids: ChannelId → FrameId
├── scheme_id
├── scheme_revision
└── started_at
```

`inspection_kind` 为 `Test` 或 `Production`；`started_at` 是 Actor 接受申请时读取的业务 UTC 时间。元数据随申请响应和异步检查事件传递。

### 6.3 Inspection Worker

Inspection Worker 在独立工作线程中同步执行 Inspection Core，同一时间只执行一个任务。

它接收 Actor 固定的帧组、方案和取消信号，每个任务只返回一个终止输出：核心输出、检查错误或取消结果。任务成功提交到 Worker 任务入口即定义为 Worker 已接受。Worker 不管理应用状态，不访问帧存储、GUI 或配置文件，也不强制终止工作线程。

### 6.4 Inspection Core

概念接口：

```text
inspect(frame_set, plan, cancellation) -> inspection_core_outcome
```

Inspection Core：

- 各通道独立执行，通道内按阶段顺序执行，完整检查汇总后求值一次工件规则；
- 只使用显式输入；
- 不访问摄像头、帧存储、配置文件或 GUI；
- 不执行持久化或修改全局业务状态；
- 通过显式取消信号协作取消。

当前完整成功输出携带按固定 Plan 顺序排列的 `stage_outputs`。Inspection Actor 仅从当前任务固定 Plan 构造 `PresentationStageIdentity(ChannelId, StageId, display_name)`，并与固定 FrameSet、outcome 一起形成自包含 Presentation；不得从当前草稿、生产快照或文件补查名称。

可视化是封闭 CPU 纯值：`Visualization::None | Primitives`。轮廓算子按 SearchRegion、ExpectedTemplate、BestMatch、MissingTemplate 顺序贡献 Frame 左上像素坐标图元，Core 验证 descriptor 与 StageId 归属并按阶段顺序合并；颜色算子仍贡献 `None`。Failed/Cancelled 无部分 stage_outputs 或图元，GUI 只在 Presentation 固定 Frame 上绘制。

概念输出：

```text
InspectionCoreOutcome
├── Completed(InspectionCoreOutput)
├── Cancelled
└── Failed(InspectionError)

InspectionCoreOutput
├── scope_result: ChannelTest | Workpiece(decision)
└── channels[]: channel_id, stage_outputs, measurements, defects, optional_visualization
```

Inspection Actor 将核心输出、元数据和固定 FrameSet 组装为应用层 InspectionPresentation；InspectionResult 和 InspectionError 不重复携带元数据。

### 6.5 候选提取执行边界

颜色与轮廓提取是 App Controller 的前台命令。Controller 固定编辑会话、草稿版本、来源参数和最新 Frame，在独立阻塞环境中调用生产测量或提取函数。已有颜色阶段使用草稿 ROI，新增颜色阶段使用请求 ROI。轮廓提取使用请求中的 ROI 和阈值。候选只通过可靠响应转移给 GUI，不占用 Inspection Worker。

## 7. GUI

GUI 使用 iced 实现，负责：

- 通过只读目录展示算子信息，不修改注册表；

- 展示应用模式对应的界面；
- 显示设备预览、采集状态与正式绑定，暂存用户选择并提交完整目标映射；
- 选择配置文件；
- 预览最新帧；
- 展示和编辑配置草稿（包括受版本约束的阶段名称编辑）；
- 发起测试或生产检查；
- 显示检查状态、结果和错误；
- 本地预览颜色和轮廓候选。GUI 提交确认令牌，由应用层生成草稿修改。新增颜色的确认只填写表单，插入时才提交修改。

GUI 不直接转换 AppState，不直接访问 Camera Actor 或 Inspection Actor，也不执行 Inspection Core、ROI 像素遍历或 RGB→HSV 计算；只读算子编辑目录由 App Controller 同源注入，但 GUI 仍不得取得注册表或执行能力。

GUI 按自身刷新节奏读取最新帧，允许跳帧且不维护待显示帧队列；只读算子目录不进入快照，单独作为编辑辅助数据读取。

GUI 不持有或长期借用 AppState。各 Actor 以替换式最新值语义发布不可变的组件状态投影，App Controller 将其与自身领域状态纯组合为不可变 `AppViewSnapshot`；GUI 订阅快照并替换本地持有值，允许跳过中间版本。`screen` 是当前业务模式的完整只读屏幕投影；编辑屏幕携带包含 `draft_version` 的 Draft Config 完整不可变快照，GUI 不直接读取或持有可变草稿。`command_status` 粗粒度展示当前前台命令，但不替代可靠命令响应。一次性命令结果使用可靠响应传递，预览帧不进入完整快照。旧模式任务尚未终止时，当前模式的检查状态投影为 `BusyWithPreviousSession`。草稿快照可以使用不可变共享引用或结构共享实现，但不得借用 AppState，也不得与 App Controller 中的可变草稿形成可变别名。

Controller 为[检查反馈](./Contract/Messages.md#8-领域事件过滤)分别投影最近受理请求和最近可用结果，按会话和检查身份关联事件。二者各自保留当次通道顺序、名称和测试时的草稿内容标识；单纯保存不改变内容标识。GUI 以发起顺序和会话关联可靠响应，拒绝不产生检查编号。展示状态不参与 Actor 的运行与取消裁决。

## 8. 依赖与所有权约束

1. 每个 Camera Actor 独占本次打开的设备及对应最新帧位置的写入权。
2. 已发布的 Frame 和已构建的 Inspection Plan 始终不可变。
3. App Controller 是 AppState 的唯一所有者。
4. Scheme Manager 不持有模式状态或当前方案。
5. Inspection Actor 不读取 AppState、Latest Frame Store 或配置文件。
6. Inspection Core 只在 Inspection Worker 中运行。
7. 同一时间最多运行一个检查任务。
8. 检查任务持有自身固定的帧组和方案。
9. Inspection Core 及其算子不执行外部业务副作用。
10. GUI 不积压预览帧，也不承载检查计算。
11. GUI 不持有或长期借用 AppState，只持有不可变的最新状态快照。
12. 返回 Home 使用被关闭的 `ModeSessionId` 请求取消当前属于该会话的任务；`inspection_id` 仍用于具体任务、Worker 输出和计时器关联。
13. Camera Actor 进入 `Stopping` 后不再发布 Frame。

## 9. Crate、bootstrap 与 adapter 边界

`true-strike-bin` 是唯一生产入口。它创建算子注册表、编辑目录、展示投影器、相机适配器、应用启动器和 GUI。各 crate 的依赖与公开接口见 [workspace 职责](../workspace.md)。

内层 crate 不依赖 GUI、bin 或 tools。GUI 不取得 composition 模块、设备 factory、registry、Plan 或可执行算子。生产摄像头由 `V4lCameraFactory` 装配；可选 nokhwa 探针只属于 tools，不是生产 adapter。
