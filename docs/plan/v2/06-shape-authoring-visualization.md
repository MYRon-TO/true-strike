# 阶段 6：轮廓提取、编辑与结果展示

## 1. 阶段目标

完成轮廓阶段的新增、模板提取、候选预览、确认提交、重新提取和结果可视化，使轮廓检测形成编辑、保存、测试和生产的完整用户闭环。

## 2. 前置条件

- 阶段 3 的提取命令执行边界和候选协调可复用；
- 阶段 5 的轮廓算子、模板编码、注册表和执行输出稳定；
- v1.5 ROI 几何和鼠标框选可用；
- [x] 正式规约已补齐轮廓提取命令、候选所有权和可视化图元语义；实现清单已于 WU12 按提交、自动化和用户回传核对完成。

## 3. 新增轮廓阶段的有效性策略

轮廓阶段没有模板时不能构成有效 StageConfig。v2 不插入空模板、占位模板或虚假有效阶段。

新增流程采用“先提取，后插入”：

1. GUI 进入本地“新增轮廓阶段”流程；
2. 用户填写显示名称、预处理和搜索/容差推荐值；
3. 用户在实时预览中框定 search ROI；
4. 系统从固定 Frame 提取完整候选模板；
5. 用户确认候选；
6. GUI 构造一个包含完整有效参数的 `InsertStage`；
7. App Controller 独立校验并原子提交。

- [x] 提取失败或取消时草稿中不得出现半成品阶段；
- [x] 新 StageId 按既有规则生成且在提交时重新校验；
- [x] 显示名称和完整参数随同一个 InsertStage 提交；
- [x] 新阶段插入成功后按 StageId 选择该阶段；
- [x] 不新增绕过 DraftMutation 的“直接创建阶段”状态写入口。

## 4. 轮廓提取命令

定义类型化提取请求，支持两个来源：

```text
ShapeExtractionSource
├── NewStage
│   ├── search_roi
│   └── preprocessing
└── ExistingStage
    ├── stage_id
    ├── search_roi
    └── preprocessing
```

请求还应携带 `expected_draft_version`。成功候选至少包含：

```text
ShapeTemplateCandidate
├── mode_session_id
├── source_draft_version
├── source_frame_id
├── source_frame: Shared<Frame>
├── optional_source_stage_id
├── search_roi
├── preprocessing
├── template
├── template_bounds: ShapeTemplateBounds (canonical template / rasterized ROI-local closed integer min/max)
├── edge_count
└── edge_density
```

### 4.1 App Controller 边界

- [x] 先校验生命周期、EditMode 和 draft_version；
- [x] ExistingStage 必须存在且为轮廓算子，并显式携带当前选择的 ROI 和预处理值；
- [x] NewStage 的类型化 ROI 和预处理值按提取契约校验；
- [x] 固定命令处理时的最新完整 Frame；
- [x] 图像计算在独立阻塞执行环境完成；
- [x] 成功响应不修改草稿、配置、Presentation 或 Inspection Actor；
- [x] 无帧、版本冲突、阶段不存在、算子不匹配、ROI/阈值无效、无边缘、边缘少于 32、超过 8192、触边、尺寸/容量超限和内部失败使用结构化结果；
- [x] 候选拥有自包含模板，不借用 Frame 或计算临时缓冲。

### 4.2 与正式算子共享

- [x] 提取使用与正式算子相同的 ROI 栅格化和预处理；
- [x] 模板构造与配置解码后的逻辑模板类型一致；
- [x] 提取候选经过与配置参数相同的模板校验；
- [x] 不在 GUI 中重新实现边缘提取或模板编码；
- [x] 相同 Frame、ROI 和预处理必须产生确定的模板。

## 5. GUI 本地状态

轮廓新增和重提取状态至少区分：

```text
Idle
SelectingNewStageRoi
Extracting
CandidatePreview
ApplyingInsert
ApplyingReplacement
```

- [x] 状态与 ModeSessionId、source draft_version 和可选 StageId 关联；
- [x] 拖拽期间只更新 GUI 本地 ROI；
- [x] 松开鼠标不直接修改草稿，而是进入可确认的提取流程；
- [x] 提取在途和应用在途禁止其他草稿修改；
- [x] 阶段、模式、预览尺寸或会话变化时取消本地流程；
- [x] ReturnHome 和关机清除候选及模板内存；
- [x] 失败不自动重试，也不保留可能过期的候选。

## 6. 候选预览与参数处理

- [x] 在固定来源 Frame 或其明确预览上显示 search ROI；
- [x] 叠加候选边缘、模板边界和触边状态；
- [x] 显示边缘数量和按栅格 ROI 像素数计算的密度；不设置主观密度警告；
- [x] 候选明确标记“尚未应用”；
- [x] 无边缘、边缘少于 32、超过 8192、触边或超资源硬上限时提取失败且不能确认；
- [x] GUI 对每种结构化失败显示明确中文原因，不得只显示“提取失败”；
- [x] 用户可以调整预处理后重新提取；
- [x] 不根据候选图像自动推导最终匹配容差。

### 6.1 新阶段

- [x] 使用规约给出的搜索和匹配容差推荐值；
- [x] 用户可在确认前手动修改；
- [x] 候选确认后构造完整 InsertStage；
- [x] InsertStage 失败时保留或清除候选的规则必须明确，版本冲突不得自动重试。

### 6.2 已有阶段重提取

- [x] 默认保留现有 search limits 和 tolerance；
- [x] 以当前权威参数为基础，只替换用户当前选择的 search ROI、两个预处理阈值和 template；六项搜索/容差值保持不变；
- [x] 使用一次 `ReplaceStageParameters` 提交完整参数；
- [x] 不改变 display_name、StageId、enabled 或 operator_id；
- [x] 成功后标记未保存。

## 7. 轮廓阶段参数编辑

- [x] 提供轮廓专用参数表单，不建设通用 Schema 表单；
- [x] 模板二进制文本不作为普通大文本框展示或手工编辑；
- [x] search ROI 可以复用现有归一化 ROI 显示和框选几何；
- [x] 搜索范围、预处理和容差提供受限数值输入及推荐值说明；
- [x] 参数提交继续使用一个 `ReplaceStageParameters`；
- [x] App Controller 继续执行独立字段级和完整配置校验。

## 8. 检查可视化公共模型

当前 `Visualization` 只能为 None，Core 也拒绝图元。本阶段先更新正式规约，再建立封闭、不可变且与 Frame 对齐的图元模型。

至少需要表达：

- 固定 Frame 左上角像素坐标系中的矩形；
- 有界像素点集轮廓；
- 图元来源 StageId；
- 语义种类：`SearchRegion`、`ExpectedTemplate`、`BestMatch`、`MissingTemplate`；
- 稳定绘制顺序和缺省表示。

- [x] 图元不得包含 iced 类型、GPU 资源或 GUI 回调；
- [x] Stage 成功后可视化与 StageOutput 一起提交；
- [x] 失败或取消不得提交部分图元；
- [x] Core 按可执行阶段顺序稳定合并；
- [x] 最终 Visualization 只与 InspectionPresentation 的固定 Frame 配对；
- [x] 颜色算子继续贡献空图元；
- [x] 删除 Core 中“只能为 None”的 v1 断言并改为描述符契约检查。
- [x] Inspection Actor 使用当前任务固定 Plan 中的阶段身份构造 Presentation 的只读阶段名称映射；
- [x] 结果展示不得使用检查完成后可能已变化的 EditMode 草稿或 ProductionMode 当前快照补查名称；

## 9. 结果 GUI

- [x] 结果详情按 display_name 和 StageId 展示轮廓测量；
- [x] 显示 matched、score、位移、旋转、覆盖率和缺失率；
- [x] 在检查固定 Frame 上绘制结果图元；
- [x] 实时预览只显示当前配置 ROI，不显示旧检查 Pass/Fail 轮廓；
- [x] 新检查到达前旧 Presentation 继续自包含；
- [x] 多轮廓阶段图元按阶段顺序绘制；
- [x] 无图元或检查失败时显示明确缺省状态。

## 10. 测试要求

### 10.1 提取命令

- [x] NewStage 和 ExistingStage 成功路径；
- [x] InvalidMode、版本冲突、无帧、阶段不存在和算子不匹配；
- [x] 无边缘、边缘过少、边缘过多、触边、ROI/阈值无效和资源超限；
- [x] 固定 Frame 后的新帧不改变模板；
- [x] 候选不改变草稿；
- [x] 候选仅在预览期间持有固定 Frame 共享引用，候选释放后不保留 Frame 或计算临时缓冲。

### 10.2 GUI 与草稿

- [x] 新阶段确认只发送一个 InsertStage；
- [x] 新阶段取消发送零个 DraftMutation；
- [x] 重提取确认只发送一个 ReplaceStageParameters；
- [x] 重提取保留名称、StageId、启用状态和容差；
- [x] 响应/快照乱序和版本冲突；
- [x] 模式、阶段和预览坐标变化清理本地状态。

### 10.3 可视化

- [x] 图元来源 StageId、坐标和顺序正确；
- [x] 多阶段稳定合并；
- [x] 失败和取消无部分图元；
- [x] Presentation 图元始终映射固定 Frame；
- [x] 实时预览不绑定旧结果图元。

### 10.4 端到端

- [x] 提取新模板→插入阶段→编辑容差→测试→保存；
- [x] 返回主页→重新进入编辑→模板和参数保持；
- [x] 进入生产→执行→展示测量和图元；
- [x] 重新提取后未保存提示及离开确认正确。

## 11. 交付物

- 轮廓提取正式消息和用例规约；
- NewStage/ExistingStage 提取命令及候选；
- 轮廓专用新增、重提取和参数编辑 GUI；
- 封闭 Inspection Visualization 模型和 Core 聚合；
- 固定 Frame 结果绘制及完整端到端测试。

## 12. 完成标准

- 草稿中不会出现缺少模板的半成品轮廓阶段；
- 模板只有确认后进入草稿，保存后进入配置文件；
- 新增和重提取均遵守单修改及 draft_version 协议；
- 结果测量和图元只关联固定检查 Frame；
- 轮廓编辑、保存、重载、测试和生产形成完整闭环；
- 全部质量门禁通过。


阶段收尾状态（WU12）：实现清单、自动化门禁和用户 GUI 门禁 A/B 已通过；独立最终 Reviewer 结论为 PASS，无阻塞发现。阶段 6 已完成。清单、门禁和审查证据见 `docs/plan/v2/exec/06-shape-authoring-visualization-log.md`。

## 13. 非目标

- 不自动推导容差；
- 不允许手工编辑模板编码文本；
- 不保存外部模板文件；
- 不在生产模式提取模板；
- 不绘制实时算法执行结果；
- 不实现通用图形编辑器。

## 14. 主要参考

- `docs/core/Scope/v2.md`
- `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `src/gui/roi.rs`
- `src/gui/interaction.rs`
- `src/gui/result_views.rs`
- `src/inspection/result.rs`
- `src/inspection/core.rs`
