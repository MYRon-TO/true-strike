# 阶段 6 执行计划：轮廓提取、编辑与结果展示

## 1. 目的

本文件指导子智能体实施[阶段 6：轮廓提取、编辑与结果展示](../06-shape-authoring-visualization.md)。完成后，用户必须能够在编辑模式中通过固定 Frame 提取完整轮廓模板，确认后以一次既有 DraftMutation 新增或更新轮廓阶段，保存并重新加载配置，并在测试检查和生产检查的固定 Frame 上查看阶段身份、轮廓测量和确定性结果图元。

本阶段必须保持 App Controller 对草稿和 `draft_version` 的唯一提交权威，复用 `src/shape/` 的固定预处理和模板构造，复用阶段 5 的正式 `shape_template_match` 参数、算子和注册表，不建立 Authoring Actor，不在 GUI 或 App Controller Actor 处理线程执行图像计算。

## 2. 当前基线

计划编写时：

- 当前分支为 `v2`，HEAD 为 `24baa0fca65fb9e29be07b0fe70c914471a91787`，工作区干净；
- 阶段 5 执行日志已将 WU1～WU9 标记完成，最终 Reviewer 无阻塞发现，GUI 手工测试通过；
- `OperatorRegistry::formal()` 已按稳定顺序注册 `color_mean_match` 和 `shape_template_match`；
- `src/shape/` 已提供不可变 `ShapeTemplate`、严格编码、固定预处理、模板提取和确定性匹配；
- App Controller 和 GUI 已具备颜色提取的可靠命令、固定 Frame、独立阻塞计算、候选本地状态和单次 `ReplaceStageParameters` 确认协议；
- `AppCommand`、`ForegroundOperation`、客户端和 driver 尚无轮廓提取变体；
- GUI 插入表单、参数表单和 ROI 拖拽当前只支持 `color_mean_match`；轮廓阶段仍只读；
- `Visualization` 当前只有 `None`，Inspection Core 明确断言算子不得提交图元并总是返回 `Visualization::None`；
- `InspectionCoreOutput` 不保留最终有序 StageOutput，GUI 因而无法直接展示轮廓 `matched` Bool；
- `InspectionPresentation` 持有固定 Frame 和结果，但不持有由固定 Plan 生成的只读阶段名称映射；
- 结果 GUI 当前按 StageId 展示数值测量，不绘制 Inspection Visualization；
- 阶段 4 qualification 执行入口已经永久关闭，本阶段不得再次运行或恢复 `shape_qualification --group qualification`。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的产品与实现决策

### 3.1 已有阶段重新提取

用户已选择选项 1A：

- 已有轮廓阶段允许用户重新框选 search ROI、调整 `low_threshold` 和 `high_threshold`，再提取候选；
- 提取请求必须显式携带用户当前选择的 ROI 和预处理值，不能只读取已提交参数；
- 确认时使用当前权威阶段参数为基础，只替换 search ROI、两个预处理阈值和 template；
- `maximum_translation_x_px`、`maximum_translation_y_px`、`maximum_rotation_deg`、`maximum_match_distance`、`minimum_edge_coverage`、`maximum_missing_ratio` 必须保持当前权威值；
- `display_name`、StageId、OperatorId 和 enabled 必须保持不变；
- 确认只发送一次 `ReplaceStageParameters`，版本冲突不得自动重试。

因此，阶段文件中的类型草图在正式规约中收窄为：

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

Worker 不得把 `ExistingStage` 降级为只能使用已提交 ROI 和阈值。

### 3.2 边缘密度与失败说明

用户已选择选项 2A：

- 不新增主观的“密度过高”警告阈值；
- 有效候选展示 `edge_count` 和 `edge_density = edge_count / rasterized_roi_pixel_count`；
- 超过正式模板点数、尺寸或资源硬上限时提取失败；
- 无边缘、边缘少于 32、边缘超过 8192、边缘触及 ROI 边界、ROI/阈值无效和资源边界错误均使用结构化失败分类；
- 成功候选不携带无定义阈值的 `quality_warnings`，也不伪造 `touches_roi_boundary = false` 字段；触边已经是失败，不是成功候选属性；
- GUI 必须把每一种结构化失败显示为明确中文原因，至少区分无帧、版本冲突、阶段不存在、算子不匹配、ROI 无效、阈值无效、无边缘、边缘过少、边缘过多、轮廓触边、尺寸/容量超限和内部提取失败；不得只显示“提取失败”。

该决定必须先写入正式规约和阶段 6 文件，再进入实现。

### 3.3 提取命令和执行边界

正式消息采用：

```text
ExtractShapeTemplate
├── expected_draft_version
└── source: ShapeExtractionSource

ShapePreprocessing
├── low_threshold
└── high_threshold

ShapeTemplateCandidate
├── mode_session_id
├── source_draft_version
├── source_frame_id
├── source_frame: Shared<Frame>
├── optional_source_stage_id
├── search_roi
├── preprocessing
├── template: ShapeTemplate
├── template_bounds
├── edge_count
└── edge_density
```

规则固定为：

1. 守卫顺序为生命周期 → EditMode → `draft_version` → 来源校验 → 最新 Frame；
2. `ExistingStage` 在 ROI/阈值校验前先按 StageId 定位并确认 `operator_id == shape_template_match`；
3. `NewStage` 不创建 StageId，不构造半成品 StageConfig；
4. ROI 和阈值是请求的类型化显式输入，由 App Controller 独立校验，GUI 本地校验不构成信任边界；
5. App Controller 固定命令处理边界的最新完整 Frame，在独立 `spawn_blocking` 边界调用 `src/shape/` 的生产提取 API；
6. App Controller 等待期间保持同一 `Executing(ExtractingShapeTemplate)`，可以处理 InspectionEvent 和投影，但后续应用命令保持 FIFO；
7. 不新增 Authoring Actor，不复用 Inspection Actor/Worker，不生成 InspectionMetadata 或 Presentation；
8. GUI 在计算期间取消只把本地请求标记为放弃；已经开始的有界阻塞计算继续结束，迟到候选立即释放，不提交草稿；本阶段不新增并行取消命令或第二套取消信号；
9. 阻塞任务 panic 或 Join 失败属于内部错误，直接 panic；显式提取错误映射为可靠业务响应；
10. 成功候选通过响应转移给 GUI，App Controller 不保留副本，不进入 AppViewSnapshot、DraftConfigSnapshot 或 InspectionPresentation。

### 3.4 新增阶段确认

新增流程固定为：

1. GUI 本地收集 display_name、search ROI、预处理、搜索范围和匹配容差；
2. StageId 只在候选确认时按当前权威草稿生成，不在提取开始时预留；
3. 候选确认前复核 ModeSessionId、`draft_version` 和 NewStage 来源；
4. 通过 `shape_template_match` 的生产参数构造/编码辅助函数，把候选模板和表单值构造成完整 ParameterValue；GUI 不手写 Base64、CRC、模板字段顺序或参数字段顺序；
5. 构造包含完整有效 `display_name`、OperatorId、enabled 和参数的一个 `InsertStage`；默认 enabled 为 true，默认追加到阶段列表末尾；
6. App Controller 按既有字段级校验独立复核 StageId 唯一性、名称、OperatorId 和完整参数并原子提交；
7. 成功快照被观察后按新 StageId 选择该阶段并标记未保存；
8. 失败或取消发送零个额外 mutation，草稿不得出现缺少模板的阶段。

### 3.5 轮廓专用参数表单

只实现轮廓专用表单，不建设通用 Schema 表单。表单允许编辑：

- display_name；
- search ROI；
- `low_threshold`、`high_threshold`；
- X/Y 最大平移；
- 最大旋转；
- 最大匹配距离；
- 最小边缘覆盖率；
- 最大缺失率。

模板编码只显示摘要，包括规范尺寸、边缘数量和“模板不可手工编辑”；不得显示或编辑 Base64/CRC 文本。普通参数提交使用一次 `ReplaceStageParameters` 并保留当前模板。重新提取确认也使用一次 `ReplaceStageParameters`，但按第 3.1 节只替换 ROI、阈值和模板。

推荐值直接复用 `shape_template_match` 生产常量。GUI 不计算或自动修改最终匹配容差。

### 3.6 检查结果模型

为满足轮廓 `matched` 展示和固定 Plan 身份，公共结果模型固定扩展为：

```text
InspectionCoreOutput
├── decision
├── stage_outputs: OrderedStageOutput[]
├── measurements
├── defects
└── visualization

OrderedStageOutput
├── stage_id
└── output: StageOutput

InspectionPresentation
├── metadata
├── frame: Shared<Frame>
├── stage_identities: PresentationStageIdentity[]
│   ├── stage_id
│   └── display_name
└── outcome
```

约束：

- `stage_outputs` 只包含正常完成的已启用阶段，顺序与固定 Plan 的可执行阶段顺序一致；
- Core 在全部阶段和判定成功且输出前取消检查通过后才一次性提交完整数组；
- Failed 或 Cancelled 不提交部分 `stage_outputs`、测量、缺陷或图元；
- Inspection Actor 只从当前任务固定 Plan 的 Executable Stage 克隆 StageId/display_name，不能从当前 EditMode 草稿、ProductionMode 快照或配置文件补查；
- 名称映射顺序与固定 Plan 一致，允许 display_name 重复，StageId 仍是唯一关联键；
- GUI 使用 `stage_outputs` 展示 `matched` 和其他七字段，使用数值测量展示单位；不得把 Bool 伪装成数值测量。

### 3.7 检查可视化模型

公共模型采用封闭、不可变、CPU 纯值图元：

```text
Visualization
├── None
└── Primitives(VisualizationPrimitive[])

VisualizationPrimitive
├── source_stage_id
├── semantic
│   ├── SearchRegion
│   ├── ExpectedTemplate
│   ├── BestMatch
│   └── MissingTemplate
└── geometry
    ├── PixelRect
    └── PixelPointSet
```

规则固定为：

- 坐标系是关联固定 Frame 的左上角像素坐标，X 向右、Y 向下；所有坐标必须有限并处于 Frame 有界范围；
- `SearchRegion` 使用 PixelRect；其他三类使用有界 PixelPointSet；
- shape 算子正常完成时按 `SearchRegion → ExpectedTemplate → BestMatch → MissingTemplate` 顺序贡献四项图元；缺失点集合可以为空，但图元仍使用稳定缺省空集合；
- `ExpectedTemplate` 是 search ROI 原点加模板原始点；`BestMatch` 是应用最终平移/旋转并按正式匹配量化规则得到的模板点；`MissingTemplate` 是最终候选中未满足覆盖距离阈值的变换模板点；
- 为避免 GUI 重算算法，`src/shape/` 的匹配结果必须以最小、确定、有界的生产数据暴露最佳变换点和缺失点，GUI 不执行旋转、量化、距离判断或缺失判定；
- shape 最大每类点集 8192 点，总图元数据继续受正式模板和单次结果上限约束；不得缓存跨任务图元；
- color 算子继续贡献 `Visualization::None`；
- Core 对每个算子贡献执行 descriptor 契约和 StageId 归属检查，再按可执行阶段顺序稳定合并；全部为空时结果为 `None`，否则为 `Primitives`；
- Failed 或 Cancelled 不合并当前或后续阶段的部分图元；Core 最终取消检查必须发生在提交完整结果前；
- GUI 只在 InspectionPresentation 固定 Frame 上绘制结果图元；实时预览继续只绘制当前配置 ROI，不绑定旧检查图元。

### 3.8 GUI 手工测试边界

所有 GUI 行为变更都必须由监督者联系用户手工测试。Worker 只能完成纯状态、几何、消息、快照、视图辅助和工作流自动化测试，不能自行宣称 GUI 验收通过。

GUI 手工测试结果未返回时，对应 WU 只能标记为“自动化通过，等待 GUI 手工测试”。

### 3.9 GUI 手工测试反馈批准调整

用户在 WU9/WU10 首轮手工测试中选择 1A、2A：

- 新增轮廓阶段入口继续位于左侧阶段面板；
- 选中已有轮廓阶段后，参数编辑、重新框选、重新提取、候选确认和取消必须位于右侧当前阶段编辑面板；
- 已有轮廓阶段的 ROI 重新框选必须与颜色检测选择框逻辑一致，优先复用同一 `RoiSelection`、拖拽几何和预览叠加路径；
- 拖拽期间实时显示临时 ROI，松开后持续显示 GUI 本地待提取 ROI；
- 本地 ROI 在取消、切换阶段/模式、会话或预览尺寸失效时清除；确认应用前不得修改草稿；
- 候选边缘和模板边界仍只显示在固定候选 Frame，不叠加到实时相机预览；
- WU9/WU10 手工门禁在该调整实现并复测前保持未通过。

## 4. 通用执行规则

每个 Worker 必须：

1. 只执行收到的 WU，不实施后续 WU；
2. 读取本计划、指定文件和完成 WU 所需的直接依赖；
3. 补充当前 WU 的自动化测试并运行指定验证；
4. 报告修改文件、验证结果、偏差、残余风险和阻塞；
5. 遇到正式规约冲突、公共模型需要超出本计划扩张、算法评分变化、未批准 GUI 产品决策或资源上限变化时停止并联系监督者；
6. 不创建子智能体，不提交代码；
7. 不修改执行开始前已有的无关工作区改动；
8. 不运行、恢复或绕过 `shape_qualification --group qualification`；
9. 测试不得依赖 `data/git-no-track/shape/` 中的未跟踪图像；使用已提交合成 fixture 或测试内确定性生成 Frame；
10. 新建或修改的代码文件原则上不超过 500 行；测试按职责拆分；
11. GUI 不得执行像素遍历、预处理、模板构造、旋转量化、缺失点判定或模板编码细节；
12. GUI 测试不能替代用户手工测试。

监督者按“接受、一次聚焦返工、重新规划、联系用户”四种结果裁决。只有通过当前 WU 的验收标准后才能更新执行日志和提交。

实施时新建 `docs/plan/v2/exec/06-shape-authoring-visualization-log.md`，只记录基线、WU 状态、提交号、验证结果、批准偏差、GUI 手工测试和遗留问题，不把执行流水写入本计划。

## 5. 基线确认

正式执行 WU1 前，由监督者运行：

```bash
git status --short --branch
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
```

要求：

- 确认阶段 5 日志完成且正式注册表包含颜色和轮廓算子；
- 确认 qualification 执行入口保持关闭，`--check-reports` 只检查既有报告；
- 记录已有未提交文件，后续提交不得误纳入；
- 任一基线门禁失败时停止；只有用户批准明确的前置 WU0、修复并重新通过完整基线后，才能进入 WU1；不得把既有失败混入阶段 6；
- 新建执行日志并记录真实结果；
- 基线确认本身不要求创建提交。

## 6. 分步实施


### WU0：修复基线 Camera Stop 竞态

**目标**：消除阶段 6 前已存在的 Camera Actor 停止竞态，使 `Stopping` 投影不可能先于停止信号对 capture thread 可见，并重新建立全绿基线。

**批准原因**：基线全量测试发现 `close_failure_never_publishes_stopped_or_completes_stop` 非确定性失败。Actor 当前先发布 `Stopping`，随后才写入 stop AtomicBool；测试或真实观察者在看到 `Stopping` 后释放阻塞 capture 时，capture thread 可能先读取旧值并进入下一次 capture，导致 `ScriptExhausted`。用户已批准先修复该前置缺陷。

**范围文件**：

- `src/camera/actor.rs`
- `src/camera/actor_tests.rs`（仅在需要加强回归证明时修改）
- `docs/plan/v2/exec/06-shape-authoring-visualization-log.md`

**实施内容**：

1. 在 Capturing → Stopping 路径先以 Release 写入 stop signal，再发布 `Stopping` 投影；不得修改公共消息、状态机、停止响应或设备关闭语义。
2. 保持 capture thread 在 capture 前、处理握手后观察同一 AtomicBool，保持已有 Acquire/Release 配对。
3. 目标回归必须证明观察到 `Stopping` 后释放阻塞 capture 不会进入额外 capture；不使用 sleep 掩盖竞态。
4. 不修改 Camera Fake 的脚本耗尽语义，不扩展阶段 6 范围。

**验证**：

```bash
for i in $(seq 1 50); do
  cargo test camera::actor::tests::failures::close_failure_never_publishes_stopped_or_completes_stop -- --exact || exit 1
done
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
git diff --check
```

**验收标准**：目标测试连续 50 次及完整基线通过；变更只修复 stop signal 与投影的先后关系；qualification 仍未读取或执行图像。

---

### WU1：更新轮廓提取、结果和可视化正式规约

**目标**：在代码实现前把第 3 节批准决策写入正式规约，消除阶段文件与现有 v1-only 断言的冲突。

**范围文件**：

- `docs/core/Architecture.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/plan/v2/06-shape-authoring-visualization.md`

**实施内容**：

1. 增加 `ExtractShapeTemplate`、`ShapeExtractionSource`、`ShapePreprocessing`、候选和封闭响应错误；固定守卫、复核、可靠响应、ForegroundOperation 和独立阻塞边界。
2. 明确 ExistingStage 请求显式携带新 ROI/阈值，并固定 1A 的单 mutation 替换规则。
3. 明确 2A：不设主观密度阈值；成功展示 count/density；硬边界使用结构化失败，GUI 必须显示具体原因。
4. 定义候选 Frame、模板和 GUI 本地资源的持有、转移、释放及逻辑有效期。
5. 定义有序 stage_outputs、固定 Plan 阶段名称映射、公共图元模型、坐标、顺序、缺省和失败/取消无部分提交。
6. 更新 shape descriptor 的 VisualizationDescriptor，从空数组改为四类正式图元；保持 StageOutput、DecisionField、六项测量和匹配语义不变。
7. 删除“v1 算子只能 Visualization::None”等已失效规约表述，不删除颜色算子的空图元规则。
8. 增加系统级不变量：提取共享生产语义、候选与草稿隔离、固定 Frame 图元、Plan 名称身份和稳定合并。
9. 更新阶段 6 清单，只勾选已完成的规约项；实现项保持未完成。

**验证**：

```bash
git diff --check
```

并人工检索确认 `ExtractShapeTemplate`、`ShapeTemplateCandidate`、`stage_outputs`、`PresentationStageIdentity`、四类 semantic 和 GUI 失败原因在相关正式规约中一致。

**验收标准**：后续 Worker 无需选择消息、失败分类、重提取、结果身份、坐标系、图元顺序或资源所有权；正式规约与第 3 节一致。

---

### WU2：建立公共有序阶段输出和可视化纯值模型

**目标**：建立可独立测试的封闭结果类型与验证辅助，不接入正式 shape 算子或 GUI。

**范围文件**：

- `src/inspection/result.rs`
- `src/inspection/operator.rs`
- `src/scheme/registry.rs`
- `src/scheme/registry/validation.rs`
- 对应单元测试

**实施内容**：

1. 增加 `OrderedStageOutput`、PixelRect、PixelPoint、VisualizationSemantic、VisualizationPrimitive 和 `Visualization::Primitives`。
2. 所有坐标构造必须拒绝非有限、负值、越过固定 Frame 的值；点集长度必须有硬上限。
3. 扩展 VisualizationDescriptor，使 descriptor 可以声明 semantic、geometry kind、坐标系和每项最大元素数；不得靠自由文本执行运行期分支。
4. 注册表初始化校验 descriptor 中的 semantic/geometry 唯一性、顺序和有界性。
5. 增加通用运行期贡献验证函数：StageId 归属、类型、顺序、坐标和上限违反时 panic。
6. 保持 `Visualization::None` 和空 descriptor 对颜色算子完全兼容。

**测试要求**：

- None 与 Primitives 区分；
- 有效矩形、空点集和最大点集；
- NaN/Inf、负值、Frame 越界和超长点集拒绝；
- descriptor 重复、顺序错误、geometry 不匹配和未声明 semantic 初始化失败；
- 颜色 descriptor 和既有 OperatorOutcome 回归不变。

**验证**：

```bash
cargo test inspection::result
cargo test inspection::operator
cargo test scheme::registry
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：公共模型封闭、有界、无 iced/GPU/回调类型；颜色路径不变；尚未让 Core 或 shape 产生图元。

---

### WU3：扩展 shape 生产 API，提供提取摘要和最终图元数据

**目标**：在 `src/shape/` 内提供提取候选摘要和最佳匹配图元所需的最小确定性数据，保持算法判定与评分不变。

**范围文件**：

- `src/shape/preprocess.rs`
- `src/shape/matching.rs`
- `src/shape/template.rs`
- `src/shape/mod.rs`
- 对应拆分测试

**实施内容**：

1. 增加生产 `ShapeExtraction` 结果，包含不可变模板、规范宽高、模板边界、edge_count 和按栅格 ROI 像素数计算的 edge_density。
2. 继续复用同一预处理和 `ShapeTemplate::new`；不得复制边缘提取、模板校验或编码。
3. 保持 `NoEdges`、`TooFewEdges`、`TooManyEdges`、`EdgesTouchRoiBoundary` 等稳定错误及首错顺序。
4. 在最终匹配候选计算内生成变换后的模板点和缺失模板点；复用正式旋转、平移、round-half-away-from-zero 和覆盖距离判断。
5. 把有界图元数据附加到完成结果，不改变 `matched`、score、coverage、missing、并列裁决或取消检查点。
6. 图元生成前观察既有取消信号；取消时不返回部分点集。
7. 保持最大模板 8192 点和既有临时内存边界；若新增结果持久载荷改变正式资源数字，停止并重新规划，Worker 不得私自扩大上限声明。

**测试要求**：

- 成功提取摘要与模板点数、尺寸和密度精确一致；
- 各结构化失败保持分类和首错；
- 零变换、平移、正负旋转的 expected/best 点确定；
- 缺失点集合与 coverage/missing 定义一致；
- 相同输入重复结果逐点一致；
- 图元生成前取消返回 Cancelled 且无部分载荷；
- 既有 matching qualification 报告检查不受影响，不运行 qualification。

**验证**：

```bash
cargo test shape::preprocess
cargo test shape::matching
cargo test shape::template
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：提取与匹配图元数据只来自生产 shape API，算法业务结果、硬上限和确定性不变。

---

### WU4：实现轮廓参数构造和编辑纯逻辑

**目标**：提供 GUI 可调用但不泄漏执行能力的轮廓专用参数表单转换、完整新增构造和保留模板的参数替换辅助。

**范围文件**：

- `src/scheme/operators/shape_template_match/` 中新增独立 authoring 模块及测试
- `src/scheme/operators/shape_template_match/mod.rs` 的最小导出
- 必要的 `src/gui/form.rs` 纯表单类型；不接入 view/update

**实施内容**：

1. 定义 `ShapeTemplateMatchForm` 和 `ShapePreprocessingForm`，复用生产推荐值与硬上限常量。
2. 提供 NewStage 完整参数构造：ROI、模板、阈值、搜索范围和容差一次形成正式 ParameterValue。
3. 提供普通参数编辑：保留当前模板，只替换表单允许字段。
4. 提供 ExistingStage 重提取确认：以当前权威 ParameterValue 为基础，只替换 ROI、阈值和候选模板，保持六项搜索/容差值。
5. 模板编码必须调用 `src/shape::codec` 的生产 API；GUI 表单不得出现 Base64/CRC 字段。
6. 所有构造结果必须通过正式 `parameter_contract` 的同一路径验证；不建立较弱校验器。

**测试要求**：

- 推荐默认值与生产常量一致；
- 完整 NewStage 参数字段顺序稳定且可构建 Executable；
- 普通参数编辑保留模板；
- 重提取只替换 ROI、阈值、模板并保持六项值；
- 非法数值、范围、阈值顺序和 ROI 返回可定位表单错误；
- 模板文本不暴露给表单。

**验证**：

```bash
cargo test shape_template_match::tests
cargo test gui::form
cargo test scheme::mutation
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：新增、普通编辑和重提取参数构造均为纯逻辑且调用正式 codec/validator，GUI 无需知道模板编码细节。

---

### WU5：实现轮廓提取消息、客户端和 App Controller 边界

**目标**：完成可靠提取命令、严格守卫、固定 Frame、独立阻塞执行和结构化响应，不修改草稿。

**范围文件**：

- `src/app_controller/message.rs`
- `src/app_controller/snapshot.rs`
- `src/app_controller/actor.rs`
- `src/app_controller/actor/driver.rs`
- `src/app_controller/actor/shutdown.rs`
- `src/app_controller/actor_tests/` 下独立 shape extraction 测试
- 必要测试 support

**实施内容**：

1. 增加第 3.3 节消息、候选、响应、AppCommandKind、ForegroundOperation 和 Client API。
2. 守卫严格按批准顺序执行；ExistingStage 必须先定位和检查算子，再校验显式 ROI/阈值。
3. 固定 ModeSessionId、版本、来源、Frame，并在 `spawn_blocking` 中调用 WU3 API。
4. 把 shape ExtractionError 映射为封闭响应原因；保留原错误类别，不解析 diagnostic 分支。
5. 完成后复核生命周期、同一编辑会话、版本和 ExistingStage 身份/算子；失效时释放候选并返回当前守卫错误。
6. 等待期间保持同一 Executing 状态并维持事件/投影处理；后续命令 FIFO。
7. 成功、业务失败均先发布 Idle，再完成一次可靠响应；不得修改草稿、文件、Presentation 或 Inspection Actor。
8. 关机拒绝路径覆盖新命令；不新增 Authoring Actor 或后台常驻缓存。

**测试要求**：

- NewStage 和 ExistingStage 成功；
- 生命周期、模式、版本、阶段、算子、ROI/阈值、无帧的严格首错；
- 所有 shape 提取错误映射；
- 新帧发布不改变固定来源；
- 候选不改变草稿、版本、文件或 Presentation；
- 等待期间事件可处理、后续命令不越过；
- 完成复核失效释放 Frame/模板；
- shutdown FIFO 和 ShuttingDown 响应。

**验证**：

```bash
cargo test app_controller::actor_tests::shape_extraction
cargo test app_controller::message
cargo test app_controller::snapshot
cargo test --test shutdown_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：可靠响应只把一个自包含候选转移给 GUI；App Controller 不做图像计算、不保留候选、不提交草稿。

---

### WU6：接入 shape 图元、Core 稳定合并和有序 StageOutput

**目标**：使正式 shape 算子贡献四类图元，并由 Inspection Core 通用验证、稳定合并，同时返回完整有序阶段输出。

**范围文件**：

- `src/scheme/operators/shape_template_match/mod.rs`
- `src/scheme/operators/shape_template_match/contracts.rs`
- `src/scheme/operators/shape_template_match/tests/`
- `src/inspection/core.rs`
- `src/inspection/core_tests.rs`
- `tests/inspection_core.rs`

**实施内容**：

1. shape descriptor 按正式规约声明四类 visualization，颜色 descriptor 保持空。
2. shape Executable 用 WU3 生产数据构造 search rect、expected、best 和 missing 点集；不在适配器复制旋转或缺失判定。
3. Core 删除“只能 None”的断言，改为按当前 stage descriptor 和固定 Frame 验证贡献。
4. 按阶段顺序及算子贡献顺序合并；空贡献最终为 None。
5. Core 把每个成功阶段的 StageId 和 StageOutput 进入 ordered stage_outputs；DecisionRule 继续读取同一累计输出。
6. 只有全部阶段、判定和最终取消检查通过后才构造 Completed；Failed/Cancelled 不返回部分数组或图元。
7. 保持测量、缺陷、错误短路和取消语义不变，不增加 OperatorId 分支。

**测试要求**：

- 纯颜色结果仍为 None；
- 单 shape 四类图元来源、坐标、顺序和点集合正确；
- 多 shape 与混合阶段按 Plan 顺序稳定合并；
- ordered stage_outputs 与执行阶段顺序和输出完全一致；
- 不匹配仍贡献最佳和缺失图元及完整 StageOutput；
- descriptor/StageId/坐标契约破坏 panic；
- Failed/Cancelled 和最终取消无部分图元或 stage_outputs；
- 相同 Frame/Plan 逐字段逐点确定。

**验证**：

```bash
cargo test shape_template_match::tests
cargo test inspection::core
cargo test --test inspection_core
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：Core 仍为算子无关的线性执行器，结果包含稳定 StageOutput 和固定 Frame 像素图元，失败/取消不泄漏部分结果。

---

### WU7：固定 Plan 阶段身份进入 Presentation

**目标**：让 Inspection Actor 从任务固定 Plan 构造只读阶段名称映射，保证 GUI 不补查可变配置。

**范围文件**：

- `src/inspection/presentation.rs`
- `src/inspection/actor.rs`
- `src/inspection/actor/` 必要实现文件
- `src/inspection/actor_tests/`
- `src/inspection/worker_tests.rs`
- 相关工作流测试

**实施内容**：

1. 增加 PresentationStageIdentity 有序纯值。
2. Running 中匹配 Completed/Failed 构造 Presentation 时，从 pinned Plan 的 Executable Stage 克隆 StageId/display_name。
3. Completed 和 Failed 均保持固定身份映射；Cancelled/TimedOut 不构造 Presentation。
4. 事件转移、App Controller 替换、旧快照独立存活和取消丢弃资源语义保持不变。
5. 不读取当前 EditMode 草稿、ProductionMode loaded_config、AppViewSnapshot 或配置文件。

**测试要求**：

- 重复 display_name 可存在且 StageId 唯一；
- 检查接受后修改草稿名称不改变 Presentation 名称；
- 生产配置外部变化不改变结果身份；
- Completed/Failed 映射一致；
- Cancelling 中到达 Completed 仍整体丢弃；
- 过期事件不恢复身份或 Frame。

**验证**：

```bash
cargo test inspection::presentation
cargo test inspection::actor
cargo test inspection::worker
cargo test --test edit_workflow
cargo test --test production_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：Presentation 完全自包含固定 Frame、固定结果和固定 Plan 展示身份，GUI 无需访问当前配置补查名称。

---

### WU8：建立 GUI 轮廓 authoring 本地状态和纯状态测试

**目标**：先建立新增、提取、候选、应用和清理状态机，不接入复杂视图绘制。

**范围文件**：

- 新建 `src/gui/shape_authoring.rs`
- `src/gui.rs` 的模块、Shell 状态和 Message 最小接入
- `src/gui/refresh.rs`
- `src/gui/shutdown.rs`
- `src/gui/leave.rs`
- 独立状态测试

**实施内容**：

1. 建立 Idle、SelectingNewStageRoi、Extracting、CandidatePreview、ApplyingInsert、ApplyingReplacement。
2. 状态携带 ModeSessionId、source draft_version、来源、新阶段表单或 Existing StageId 和候选。
3. 提取开始固定请求世代；GUI 本地取消使当前世代响应过期，迟到候选立即释放。
4. 提取/应用在途禁止其他草稿修改、ROI 修改、模式切换动作和重复确认。
5. 快照刷新时核对会话、版本、选中阶段、算子和预览尺寸；不适用即清理状态。
6. ReturnHome、关机、退出和会话变化清理候选 Frame/模板；Latest Frame 更新不得替换候选 Frame。
7. 响应/快照乱序继续复用 ModifyObservation；Insert 成功后只在目标版本快照观察后选择新 StageId。
8. 与 ColorExtractionState 互斥，不允许两类候选或提取同时活动。

**测试要求**：

- 每个合法状态转换和所有非法转换；
- 本地取消、迟到响应、重复响应；
- 响应先/快照先/跳到更高版本；
- 模式、会话、版本、阶段、算子、预览尺寸变化清理；
- ReturnHome/Shutdown 释放候选；
- color 与 shape authoring 互斥。

**验证**：

```bash
cargo test gui::shape_authoring
cargo test gui::update_tests
cargo test gui::refresh
cargo test gui::shutdown
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：本地状态机可以独立证明候选不会越过会话/版本边界，也不会产生重复 mutation。

---

### WU9：接入新增、重新提取、轮廓参数表单和候选预览 GUI

**目标**：完成编辑模式轮廓 authoring 交互，并通过自动化证明消息基数和参数保留。

**范围文件**：

- `src/gui/update.rs`
- `src/gui/interaction.rs`
- `src/gui/edit_views.rs`
- `src/gui/roi.rs`
- 新建轮廓 authoring view 文件
- `src/gui/form.rs`
- `src/gui/texts.rs`
- `src/gui_tests.rs` 及独立 GUI 测试

**实施内容**：

1. 算子新增入口区分颜色和轮廓；轮廓必须先进入本地流程，不直接 InsertStage。
2. 新阶段表单提供名称、阈值、搜索范围、容差和推荐值说明；ROI 松开后只形成本地输入，用户明确点击提取才发送命令。
3. ExistingStage 表单读取当前权威参数，允许重新框选 ROI、调整阈值并提取。
4. 候选预览必须使用 source_frame，叠加 search ROI、候选边缘和模板 bounds，展示 edge_count、edge_density 和“尚未应用”。
5. 所有结构化失败使用 WU1 规定的具体中文原因；特别是无边缘、过少、过多、触边、ROI/阈值和容量错误不得合并为通用失败文本。
6. NewStage 确认构造一个完整 InsertStage；取消发送零个 mutation。
7. ExistingStage 确认构造一个 ReplaceStageParameters；保持名称、StageId、enabled 和六项搜索/容差值。
8. 普通轮廓参数编辑保留模板并只发送一个 ReplaceStageParameters。
9. 模板区域只显示尺寸/点数摘要和不可手工编辑说明。
10. GUI 不调用 shape preprocess/matching，不手写模板 codec。

**自动化测试要求**：

- NewStage 确认一个 InsertStage、取消零 mutation；
- ExistingStage 确认一个 ReplaceStageParameters；
- 六项值、名称、StageId、enabled 保持；
- 普通参数编辑保留模板；
- 每种失败响应映射为不同且明确的中文原因；
- 候选预览固定 source_frame，不随 Refresh 替换；
- 提取和应用在途禁用其他编辑；
- color authoring 和既有 ROI 编辑无回归。

**验证**：

```bash
cargo test gui::shape_authoring
cargo test gui::form
cargo test gui::roi
cargo test gui::update_tests
cargo test gui_tests
cargo test --test edit_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**用户手工测试门禁 A**：自动化验证通过后，监督者必须联系用户并提供含摄像头/合成清晰轮廓的测试步骤，请用户逐项确认：

1. 新增轮廓阶段时，框选 ROI 不立即修改草稿；
2. 提取候选使用松开鼠标时确定的 ROI 和固定 Frame，实时预览更新不替换候选；
3. 候选边缘、模板边界、边缘数量、密度和“尚未应用”说明清楚；
4. 无边缘、边缘过少、边缘过多或触边时，界面显示具体失败原因；
5. 取消新增后阶段列表没有半成品；确认后只出现一个完整轮廓阶段；
6. 已有阶段可以重新框选 ROI 和调整阈值，确认后名称、StageId、启用状态和匹配容差保持；
7. 模板编码不可手工编辑；轮廓参数可以正常编辑并显示推荐值；
8. 提取期间 GUI 保持响应，颜色编辑和提取无回归。

用户必须回传“通过”或逐项问题。未收到结果时 WU9 不得标记完成。

**验收标准**：自动化测试和用户门禁 A 均通过，编辑模式形成新增、取消、确认、重提取和参数编辑闭环。

---

### WU10：实现结果详情和固定 Frame 图元绘制

**目标**：按固定 Plan 名称展示轮廓 StageOutput/测量，并在 Presentation 固定 Frame 上绘制稳定图元。

**范围文件**：

- `src/gui/result_views.rs`
- `src/gui/roi.rs` 或新建独立 inspection visualization renderer
- `src/gui/views.rs`
- `src/gui/refresh.rs`
- `src/gui/preview_geometry.rs`
- `src/gui_tests.rs` 及独立几何/视图测试

**实施内容**：

1. 结果详情按 PresentationStageIdentity 显示 `display_name (stage_id)`；找不到身份属于内部契约破坏，不退回读取当前草稿。
2. 从 ordered stage_outputs 显示 matched、score、translation_x/y、rotation_deg、edge_coverage、missing_ratio；数值单位继续来自 measurements。
3. 固定 Frame 结果预览绘制 SearchRegion、ExpectedTemplate、BestMatch、MissingTemplate，采用稳定颜色、点大小和层级。
4. 坐标只执行固定 Frame 像素到当前展示矩形的几何映射；GUI 不重算任何算法语义。
5. 多阶段按 Core 已给顺序绘制，同阶段按 semantic 顺序绘制。
6. Visualization::None 显示“无结果图元”；Failed 显示明确错误且不绘制旧图元。
7. 实时预览继续只显示当前配置 ROI；旧 Presentation 只在结果区域绑定自己的固定 Frame，不叠加到持续更新预览。
8. 新结果到达前旧 Presentation 继续自包含；返回 Home/关机清理本地 handle。

**自动化测试要求**：

- 名称映射含重复 display_name 时仍按 StageId 正确；
- 七个 shape 字段和六项数值单位展示；
- Frame 像素坐标到 letterbox 显示坐标正确；
- 多阶段和 semantic 绘制顺序稳定；
- 空点集、None、Failed 的缺省状态；
- Presentation Frame 与实时 preview Frame 不同仍使用前者；
- 颜色结果和 Pass/Fail flash 无回归。

**验证**：

```bash
cargo test gui::result_views
cargo test gui::preview_geometry
cargo test gui::roi
cargo test gui_tests
cargo test --test production_workflow
cargo test --test edit_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**用户手工测试门禁 B**：监督者必须联系用户确认：

1. 测试和生产结果按 display_name 与 StageId 展示轮廓 matched 和六项数值；
2. search ROI、预期模板、最佳匹配和缺失点绘制在该次检查固定 Frame 的正确位置；
3. 平移、旋转和缺失样本的图元变化与文字测量一致；
4. 多轮廓阶段按阶段顺序绘制且可区分；
5. 实时预览不出现旧检查的 Pass/Fail 轮廓；
6. 新检查前旧结果保持完整，无图元和检查失败时缺省说明明确；
7. GUI 缩放、窗口变化和预览 letterbox 下图元仍对齐；
8. 颜色检查结果和生产 ROI 显示无回归。

用户未回传前 WU10 不得标记完成。

**验收标准**：自动化测试和用户门禁 B 均通过，结果文本和图元只关联固定 Presentation。

---

### WU11：端到端闭环、资源释放和异常回归

**目标**：覆盖阶段 6 完整用户流程、乱序、取消、模式切换、保存重载和资源释放。

**范围文件**：

- `tests/edit_workflow.rs`
- `tests/production_workflow.rs`
- `tests/inspection_core.rs`
- `tests/shutdown_workflow.rs`
- 必要的 `tests/support/`
- App Controller/GUI/Actor 相关回归测试

**测试要求**：

1. 提取新模板 → InsertStage → 编辑容差 → 测试检查 → SaveDraft → 文件重载；
2. 返回 Home → 重新进入编辑，模板和参数保持；
3. 进入生产 → 执行 → 固定名称、StageOutput、测量和图元完整；
4. ExistingStage 重新提取后未保存提示和离开确认正确；
5. 版本冲突、响应/快照乱序、迟到提取响应不自动重试且不提交；
6. 无帧、失败、GUI 本地取消均不改变草稿；
7. 候选只在预览期间持有 Frame，取消、确认成功/失败、模式变化和关机后释放；
8. Presentation 固定 Frame、Plan 名称和图元不受 Latest Frame、草稿或文件变化影响；
9. ReturnHome、Shutdown、检查取消和旧事件过滤无回归；
10. 纯颜色、纯轮廓、混合、空方案和禁用阶段回归通过。

**验证**：

```bash
cargo test --test edit_workflow
cargo test --test production_workflow
cargo test --test inspection_core
cargo test --test shutdown_workflow
cargo test app_controller::actor
cargo test inspection::actor
cargo test inspection::worker
cargo test gui_tests
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：自动化端到端证明编辑、保存、重载、测试、生产、取消、模式和资源边界闭环，无半成品阶段、候选泄漏或旧 Frame 图元错配。

---

### WU12：阶段收尾、全量门禁和最终审查

**目标**：核对全部交付物、更新阶段清单和执行日志，完成项目级验证和独立审查。

**范围文件**：

- `docs/plan/v2/06-shape-authoring-visualization.md`
- `docs/plan/v2/exec/06-shape-authoring-visualization-log.md`
- 必要的阶段索引状态记录

**实施内容**：

1. 对照阶段 6 文件逐项核对消息、提取、候选、GUI 状态、参数编辑、Visualization、Presentation、结果 GUI、测试和资源证据；只有已有提交、验证和用户回传时才勾选。
2. 记录每个 WU 的提交号、验证结果、批准偏差、用户门禁 A/B 和遗留问题。
3. 检索确认预处理、模板构造、模板编码、旋转量化和缺失判定没有 GUI/App Controller 副本。
4. 检索确认 App Controller 图像计算只在独立阻塞边界执行，Inspection Core 仍只在 Worker 中运行。
5. 确认候选不进入草稿、快照、Presentation 或配置文件，只有确认后的一个 mutation 能提交模板。
6. 确认 Presentation 阶段名称只来自固定 Plan，图元只与固定 Frame 配对。
7. 确认没有自动容差、外部模板文件、通用 Schema 表单、实时算法结果、尺度/透视/GPU 或通用图形编辑器。
8. 确认未运行或恢复 qualification 执行入口。

**最终验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
git diff --check
git status --short
```

之后使用一个新的只读 Reviewer，输入仅包含本计划、阶段起点、相关提交/diff、验证结果和用户 GUI 门禁结果。Reviewer 重点检查：

- 正式规约与实现中的消息、守卫、错误和资源语义一致；
- ExistingStage 严格履行 1A，密度严格履行 2A；
- GUI 对每种提取失败给出明确原因；
- 新增失败/取消不会插入半成品，新增和重提取均只有一个 mutation；
- shape 生产算法和 codec 没有复制，GUI 不做图像计算；
- StageOutput、名称映射和图元只来自固定 Plan/Frame；
- descriptor、Core 验证、稳定合并、失败/取消无部分结果正确；
- 多阶段顺序、资源上限和取消边界没有回归；
- GUI 用户门禁 A/B 均有用户回传证据；
- 未混入阶段 7 长时间运行、参考设备最终验收或范围外能力。

Reviewer 发现阻塞问题时，监督者验证后安排一次聚焦返工并重跑受影响门禁。无阻塞问题且两个 GUI 手工测试门禁通过后，提交收尾文档。

**验收标准**：阶段清单、代码、测试、日志、用户确认和 Reviewer 结论一致，工作区无未解释改动。

## 7. WU 依赖、并行性和提交边界

```text
基线失败
  → WU0 Camera Stop 竞态修复
  → 重新通过完整基线
  → WU1 正式规约
  → WU2 公共结果/图元模型
      ├──→ WU3 shape 生产数据
      └──→ WU4 参数 authoring 纯逻辑
  WU3 + WU4 → WU5 提取命令/App Controller
  WU2 + WU3 → WU6 shape 图元/Core/StageOutput
  WU6 → WU7 Presentation 固定身份
  WU5 + WU4 → WU8 GUI 本地状态
  WU8 + WU5 → WU9 authoring GUI + 用户门禁 A
  WU6 + WU7 → WU10 结果 GUI + 用户门禁 B
  WU9 + WU10 → WU11 端到端回归
  WU11 + 两个用户门禁 → WU12 收尾/全量门禁/Reviewer
```

- WU3 与 WU4 在 WU2 接受后可以并行，因为一个修改 `src/shape/`，另一个修改算子 authoring/表单纯逻辑；若双方需要修改同一 `shape_template_match/mod.rs`，监督者必须先划定导出行并避免并行写同一文件，否则顺序执行。
- WU5 与 WU6 修改不同主子系统，但都依赖 WU3；为减少公共结果类型和测试 support 漂移，默认顺序执行。
- WU9 与 WU10 都会修改 GUI 根文件和共享视图，禁止并行写入。
- 建议每个已接受 WU形成独立提交。紧密耦合的 WU8～WU9可以在 WU8 已独立验收后复用同一 Worker；其他 WU默认使用新 Worker 会话。
- 用户门禁 A 未通过时不得进入依赖 authoring 完成的 WU11；门禁 B 未通过时同理。
- 文档收尾不得先于用户 GUI 结果和最终 Reviewer。

## 8. 阶段完成标准

只有同时满足以下条件，阶段 6 才能标记完成：

1. 正式规约完整定义轮廓提取消息、守卫、错误、候选、资源、stage_outputs、固定名称和可视化；
2. ExistingStage 允许重新框选 ROI 和调整阈值，确认只替换 ROI、阈值和模板并保持其他字段；
3. 不存在主观密度警告阈值；成功展示 count/density，硬边界结构化失败；
4. GUI 对每种结构化提取失败显示明确原因；
5. 提取只复用 `src/shape/` 生产预处理和模板构造，并在独立阻塞执行环境运行；
6. 新增失败/取消不会产生半成品阶段，确认只发送一个完整 InsertStage；
7. 重提取确认只发送一个 ReplaceStageParameters，版本冲突不自动重试；
8. 轮廓专用参数表单不暴露模板编码，不建设通用 Schema 表单；
9. shape descriptor 声明四类图元，Core 通用验证并按阶段顺序稳定合并；
10. Failed/Cancelled 不提交部分 StageOutput、测量、缺陷或图元；
11. Presentation 阶段名称只来自任务固定 Plan，结果图元只关联固定 Frame；
12. GUI 按 display_name 和 StageId 展示 matched 及六项数值，并正确绘制四类图元；
13. 实时预览不绑定旧检查图元，新结果前旧 Presentation 保持自包含；
14. 候选 Frame/模板在取消、应用、失效、ReturnHome、关机和退出路径正确释放；
15. 保存、重新加载、测试和生产形成完整轮廓闭环；
16. 颜色算子、配置、空方案、Actor、Worker、取消、模式切换和关机无回归；
17. 未实现自动容差、外部模板、通用图形编辑器、实时算法结果、尺度/透视/GPU；
18. 未运行或恢复 qualification 执行入口，报告检查继续通过；
19. 用户 GUI 手工测试门禁 A 和 B 均通过；
20. 格式、Clippy、全量测试和 diff 检查全部通过；
21. 最终 Reviewer 无阻塞发现，执行日志和阶段清单具有提交、验证及用户回传证据。
