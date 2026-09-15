# 视觉检测系统架构

## 1. 文档目的

本文定义视觉检测系统的组件划分、状态所有权、依赖方向和执行边界。

具体的跨组件行为、状态转换、并发裁决和资源生命周期见 [Contract.md](./Contract.md)。能力来源见 [Scope v1](./Scope/v1.md)、[Scope v1.5](./Scope/v1_5.md) 与 [Scope v2](./Scope/v2.md)；本文描述当前 v2.5 workspace 实现。

## 2. 总体结构

```text
Camera Actor
    │ 发布不可变帧
    ▼
Latest Frame Store
    ├────────────────────────────→ GUI 预览
    └────────────────────────────→ App Controller 固定检查帧或颜色提取帧

GUI
    │ 应用命令
    ▼
App Controller
    ├────────────────────────────→ Scheme Manager ──→ 配置文件
    └────────────────────────────→ Inspection Actor
                                       │ 固定的帧与检查方案
                                       ▼
                                Inspection Worker
                                       │
                                       ▼
                                Inspection Core
                                       │
                                       ▼
                                Inspection Actor
                                       │ 检查事件
                                       ▼
                                App Controller
                                       │ 当前模式的展示状态
                                       ▼
                                      GUI
```

组件分工：

- App Controller 唯一持有应用模式状态，串行处理模式相关命令；
- Actor 管理设备或检查执行状态及其副作用；
- Latest Frame Store 发布最新的不可变帧；
- Scheme Manager 提供配置文件和方案构建操作；
- Inspection Worker 隔离同步检查计算；
- Inspection Core 执行无外部业务副作用的图像处理；
- GUI 发送应用命令并展示状态和结果。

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
└── optional_presentation

ProductionMode
├── mode_session_id: ModeSessionId
├── config_path
├── loaded_config
├── production_plan
└── optional_presentation
```

Home 不持有文件选择结果、检查配置、检查方案或 `ModeSessionId`。文件选择对话框和候选路径属于 GUI 本地交互状态。ProductionMode 的方案始终有效且不可变。

### 3.3 App Controller

App Controller 的职责：

- 持有唯一的 `AppState`；
- 持有并转换 `ApplicationLifecycle`；
- 串行执行模式转换并维护模式资源；
- 创建和管理 `ModeSessionId`；
- 调用 Scheme Manager 完成配置操作；
- 校验并原子提交单个 DraftMutation，维护编辑会话 `draft_version`；
- 维护并发布当前前台命令的 `command_status` 纯值投影；
- 从 Latest Frame Store 固定检查使用的帧；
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

v1 Frame 只包含由类型系统保证有效的规范 Rgb8Image，不保存运行期 `FrameFormatId` 与裸字节的可错配组合。具体通道、布局、尺寸、构造和 Camera SDK 转换规则见[规范 Frame 规约](./Contract/FrameFormat.md)。Frame 在发布后不可变，通过共享引用在组件之间传递；图像内存归应用所有，不依赖 Camera SDK 缓冲区的后续生命周期。

### 4.2 Camera Actor 与延迟会话

应用核心启动不创建 Camera Actor、不打开摄像头，也不等待首帧。摄像头工厂由应用核心持有且不向 GUI 暴露；GUI 仅通过 App Controller 的可靠命令枚举设备和建立模式会话。

每次成功进入 EditMode 或 ProductionMode 都创建一个新的单次会话 Camera Actor。该 Actor 是本会话设备、Camera SDK、采集循环和缓冲区的唯一所有者，负责按稳定 `camera_device_id` 打开设备、在独立阻塞执行环境采集、构造不可变 Frame、更新 Latest Frame Store，并在停止时关闭设备。枚举同样在独立阻塞执行环境完成，但不打开采集流或长期占用设备。

单个会话 Actor 的状态为：

```text
NotStarted → Capturing → Stopping → Stopped
```

`Stopping` 后不再发布 Frame，`Stopped` 后该 Actor 不可重启；再次进入工作模式必须创建新 Actor，而不是复用旧 Actor。打开失败时 Actor 清理临时 SDK 资源并退出，不进入活动应用状态；这是可恢复业务失败而非 `panic`。内部通信破坏等未声明内部错误仍按通用致命错误规则处理。

App Controller 按“配置读取、解析和校验 → 生产模式额外构建 Inspection Plan → 创建并打开会话 Actor → 一次性提交目标 AppState 和活动会话”执行模式事务。任一步失败释放全部临时资源并保持 Home。活动模式最多持有一个摄像头会话。

### 4.3 Latest Frame Store

Latest Frame Store 是当前最新帧的唯一可信入口：

- Camera Actor 是唯一写入者；
- GUI 和 App Controller 可以读取；
- Store 只保存一个最新帧共享引用；
- 替换不修改旧帧，也不等待消费者。

GUI 用其预览，App Controller 用其固定检查输入。

Latest Frame Store 在应用核心启动时创建且初始为空。每次新会话建立前及旧会话结束后都必须清空，旧会话最后一帧不得成为新会话的当前帧。

## 5. 配置与检查方案

### 5.1 配置模型

```text
InspectionSchemeConfig
├── scheme_id
├── revision
├── name
├── stages[]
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

Inspection Plan 是从有效配置构建的不可变执行方案。它按线性顺序描述要执行的算子及最终判定规则。每个可执行阶段保留构建时的 `stage_id` 和 `display_name`：前者是引用、输出关联、内部选择和执行裁决的唯一阶段身份，后者只用于展示且允许重复；后续草稿或文件变化不改变既有 Plan 的展示身份。

生产方案由 ProductionMode 持有；测试方案只由对应的单次检查任务持有。两者均不使用空值表示缺少方案，但阶段列表可以为空。

生产模式向 GUI 发布的阶段预览采用封闭结构，不泄漏任意参数值或可执行对象：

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
├── pinned_frame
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
├── frame_id
├── scheme_id
├── scheme_revision
└── started_at
```

`inspection_kind` 为 `Test` 或 `Production`；`started_at` 是 Actor 接受申请时读取的业务 UTC 时间。元数据随申请响应和异步检查事件传递。

### 6.3 Inspection Worker

Inspection Worker 在独立工作线程中同步执行 Inspection Core，同一时间只执行一个任务。

它接收 Actor 固定的帧、方案和取消信号，每个任务只返回一个终止输出：核心输出、检查错误或取消结果。任务成功提交到 Worker 任务入口即定义为 Worker 已接受。Worker 不管理应用状态，不访问帧存储、GUI 或配置文件，也不强制终止工作线程。

### 6.4 Inspection Core

概念接口：

```text
inspect(frame, inspection_plan, cancellation) -> inspection_core_outcome
```

Inspection Core：

- 按 Inspection Plan 的线性顺序执行算子；
- 只使用显式输入；
- 不访问摄像头、帧存储、配置文件或 GUI；
- 不执行持久化或修改全局业务状态；
- 通过显式取消信号协作取消。

当前完整成功输出携带按固定 Plan 顺序排列的 `stage_outputs`。Inspection Actor 仅从当前任务固定 Plan 构造 `PresentationStageIdentity(StageId, display_name)`，并与固定 Frame、outcome 一起形成自包含 Presentation；不得从当前草稿、生产快照或文件补查名称。

可视化是封闭 CPU 纯值：`Visualization::None | Primitives`。轮廓算子按 SearchRegion、ExpectedTemplate、BestMatch、MissingTemplate 顺序贡献 Frame 左上像素坐标图元，Core 验证 descriptor 与 StageId 归属并按阶段顺序合并；颜色算子仍贡献 `None`。Failed/Cancelled 无部分 stage_outputs 或图元，GUI 只在 Presentation 固定 Frame 上绘制。

概念输出：

```text
InspectionCoreOutcome
├── Completed(InspectionCoreOutput)
├── Cancelled
└── Failed(InspectionError)

InspectionCoreOutput
├── decision
├── measurements
├── defects
└── optional_visualization
```

Inspection Actor 将核心输出、元数据和固定 Frame 组装为应用层 InspectionPresentation；InspectionResult 和 InspectionError 不重复携带元数据。

### 6.5 颜色提取执行边界

颜色提取是 App Controller 前台命令，不是检查任务。App Controller 固定 EditMode 会话、草稿版本、StageId、已提交 ROI 和最新 Frame 后，在独立阻塞执行环境调用与 `color_mean_match` 共用的纯 ROI 颜色测量。它不联系或改变 Inspection Actor/Worker 协议，不创建长期 Authoring Actor，也不生成 InspectionMetadata 或 InspectionPresentation。成功候选只通过可靠响应转移给 GUI，不进入应用快照。

## 7. GUI

GUI 使用 iced 实现，负责：

- 通过只读目录展示算子信息，不修改注册表；

- 展示应用模式对应的界面；
- 显示摄像头状态；
- 选择配置文件；
- 预览最新帧；
- 展示和编辑配置草稿（包括受版本约束的阶段名称编辑）；
- 发起测试或生产检查；
- 显示检查状态、结果和错误；
- 本地预览颜色候选，并在适用性确认后通过一次既有 `ReplaceStageParameters` 只提交 target。

GUI 不直接转换 AppState，不直接访问 Camera Actor 或 Inspection Actor，也不执行 Inspection Core、ROI 像素遍历或 RGB→HSV 计算；只读算子编辑目录由 App Controller 同源注入，但 GUI 仍不得取得注册表或执行能力。

GUI 按自身刷新节奏读取最新帧，允许跳帧且不维护待显示帧队列；只读算子目录不进入快照，单独作为编辑辅助数据读取。

GUI 不持有或长期借用 AppState。各 Actor 以替换式最新值语义发布不可变的组件状态投影，App Controller 将其与自身领域状态纯组合为不可变 `AppViewSnapshot`；GUI 订阅快照并替换本地持有值，允许跳过中间版本。`screen` 是当前业务模式的完整只读屏幕投影；编辑屏幕携带包含 `draft_version` 的 Draft Config 完整不可变快照，GUI 不直接读取或持有可变草稿。`command_status` 粗粒度展示当前前台命令，但不替代可靠命令响应。一次性命令结果使用可靠响应传递，预览帧不进入完整快照。旧模式任务尚未终止时，当前模式的检查状态投影为 `BusyWithPreviousSession`。草稿快照可以使用不可变共享引用或结构共享实现，但不得借用 AppState，也不得与 App Controller 中的可变草稿形成可变别名。

## 8. 依赖与所有权约束

1. Camera Actor 是摄像头的唯一访问者，也是 Latest Frame Store 的唯一写入者。
2. 已发布的 Frame 和已构建的 Inspection Plan 始终不可变。
3. App Controller 是 AppState 的唯一所有者。
4. Scheme Manager 不持有模式状态或当前方案。
5. Inspection Actor 不读取 AppState、Latest Frame Store 或配置文件。
6. Inspection Core 只在 Inspection Worker 中运行。
7. 同一时间最多运行一个检查任务。
8. 检查任务持有自身固定的帧和方案。
9. Inspection Core 及其算子不执行外部业务副作用。
10. GUI 不积压预览帧，也不承载检查计算。
11. GUI 不持有或长期借用 AppState，只持有不可变的最新状态快照。
12. 返回 Home 使用被关闭的 `ModeSessionId` 请求取消当前属于该会话的任务；`inspection_id` 仍用于具体任务、Worker 输出和计时器关联。
13. Camera Actor 进入 `Stopping` 后不再发布 Frame。

## 9. Crate、bootstrap 与 adapter 边界

workspace 职责依次为 `true-strike-domain`（基础值与执行契约）、`true-strike-vision`（Shape 算法）、`true-strike-inspection`（配置、描述符、Plan 与检查运行时）、`true-strike-application`（用例与稳定 ports）、`true-strike-gui`（iced 展示）。`true-strike-adapters` 提供具体生产 V4L adapter；`true-strike-bin` 是唯一生产 bootstrap/composition root，创建 registry、编辑目录、presentation projector、adapter、应用 launcher 和 GUI。`true-strike-tools` 只承载 feature 隔离的 qualification、报告检查和探针，不进入生产依赖图。完整清单见 [workspace 职责](../workspace.md)。

内层 crate 不依赖 GUI、bin 或 tools。GUI 不取得 composition 模块、设备 factory、registry、Plan 或可执行算子。生产摄像头由 `V4lCameraFactory` 装配；可选 nokhwa 探针只属于 tools，不是生产 adapter。
