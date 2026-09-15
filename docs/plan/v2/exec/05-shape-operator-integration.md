# 阶段 5 执行计划：轮廓算子与检查核心接入

## 1. 目的

本文件指导子智能体实施[阶段 5：轮廓算子与检查核心接入](../05-shape-operator-integration.md)。完成后，`shape_template_match` 必须成为正式注册算子：包含完整模板的 v2 配置可以确定性加载、校验、保存、构建不可变 Inspection Plan，并在 Inspection Core 中产生完整输出、测量和可供 DecisionRule 使用的判定字段。

本阶段复用阶段 4 已冻结的 `src/shape/` 预处理、模板编码和匹配算法，不重新定型算法，不重新调整资格参数，不实现模板提取命令、模板确认流程或最终结果图元。

## 2. 当前基线

计划编写时：

- 当前分支为 `v2`，HEAD 为 `7137a38a76d459de30709e9f05b9183caf0d768c`，工作区干净；
- 阶段 4 执行日志已将步骤 1～8 标记完成，最终 Reviewer 无阻塞发现；
- `OperatorRegistry::formal()` 仅注册 `color_mean_match`；
- `src/shape/` 已提供不可变 `ShapeTemplate`、严格有界 ParameterValue 编解码、固定预处理、距离变换和确定性匹配；
- 阶段 4 的 qualification 执行额度已经消耗，`--group qualification` 已永久关闭；本阶段不得再次运行或恢复该入口；
- `ExecutableStage`、Inspection Core、DecisionRule 和测量聚合已经按描述符通用执行，不应增加按 OperatorId 分支；
- `OperatorEditorCatalog` 已从正式注册表纯构造，加入正式描述符后应自动出现轮廓算子和四个公开判定字段；
- `ProductionStageVisualization` 当前只有 `ColorRoi` 和 `None`，生产快照仍按 OperatorId 特判颜色 ROI；
- 目标部署采集模式固定为 MJPEG `1280×720 @ 30 FPS`，Frame 类型仍允许不超过该上限的测试图像。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的实现决策

### 3.1 模块边界

正式算子放在 `src/scheme/operators/shape_template_match/`，按职责拆分：

```text
src/scheme/operators/shape_template_match/
├── mod.rs          # 类型化参数、Executable、输出适配和 descriptor 入口
├── contracts.rs    # ParameterContract、OutputContract、错误描述符
└── tests/
    ├── schema.rs
    ├── relations.rs
    ├── execution.rs
    └── descriptor.rs
```

约束：

- 正式算子只能调用 `src/shape/` 的生产 API，不得复制预处理、模板解码、候选搜索、评分或并列裁决；
- `src/shape/` 保持不依赖 Scheme Manager、注册表、AppState、GUI 或 Frame Store；
- `ShapeTemplateMatchExecutable` 只持有类型化 ROI、阈值、搜索参数和不可变 `ShapeTemplate`；
- Executable 不保留 ParameterValue、Base64/CRC 原文本、配置路径、GUI 状态或 Frame；
- 单个代码文件原则上不超过 500 行，测试矩阵按职责拆分，禁止建立一个超大测试文件。

### 3.2 参数校验和错误映射

正式参数字段和顺序严格采用 `ShapeTemplateMatch.md`：

```text
search_roi
template
low_threshold
high_threshold
maximum_translation_x_px
maximum_translation_y_px
maximum_rotation_deg
maximum_match_distance
minimum_edge_coverage
maximum_missing_ratio
```

实现采用“通用结构校验 + 算子专用稳定错误映射 + 有序关系校验”三层：

1. 通用 `ParameterSchema` 继续负责 Object 封闭性、必填、基础类型和单字段范围；
2. `ParameterContract` 增加可选的纯 schema 错误映射能力，缺省保持现有算子行为；不得按 OperatorId 在通用校验器中硬编码轮廓规则；
3. 轮廓算子将已声明顶层字段的缺失、类型和范围错误映射为 `operator.shape_template_match.parameter.invalid_<field_id>`；
4. `template` 内部 Object 的字段布局、类型、版本、编码、长度、CRC、计数、点顺序、重复、坐标和退化错误统一映射为 `operator.shape_template_match.parameter.invalid_template`，同时在结构化内部原因或 diagnostic 中保留 `TemplateCodecError` 分类；不得解析 diagnostic 做分支；
5. 根 Object 类型错误固定使用 `operator.shape_template_match.parameter.invalid_parameters`，未知字段固定使用 `operator.shape_template_match.parameter.unknown_field`；WU 不得再选择其他名称；
6. schema 验证后按以下固定关系顺序首错：`low_threshold > 0`、`low_threshold <= high_threshold`、search ROI 有效、search ROI 栅格尺寸与模板一致、模板完整解码；
7. 字段级 mutation 和完整配置校验必须调用同一个 `validate_parameters` 路径，禁止另建较弱校验器。

如果现有 `ParameterContract` 无法在不破坏颜色算子错误行为的前提下提供错误映射，必须停止并由监督者修订本计划；Worker 不得把错误码降级成笼统 `parameters.invalid`。

### 3.3 ROI、固定部署尺寸和运行期边界

- `search_roi` 复用 `NormalizedRoi` 和既有半开区间栅格规则；不新建第二种归一化 ROI 类型；
- 配置关系校验使用应用固定部署尺寸 `MAX_FRAME_WIDTH × MAX_FRAME_HEIGHT`（当前 `1280×720`）计算 search ROI 栅格宽高，并与模板规范宽高比较；这使正式部署配置在 Plan 构建前完成尺寸关系校验；
- 执行时仍按实际固定 Frame 栅格化。测试构造的较小 Frame 若与已验证模板尺寸不符，属于显式执行输入无法完成预处理，映射为 `operator.shape_template_match.execution.preprocessing_failed`，不得 panic；
- 算术溢出、内部容量失败映射为 `operator.shape_template_match.execution.internal_capacity_exceeded`；
- 已通过完整配置校验的参数再次解析或构造 Executable 失败属于内部契约破坏，直接 panic；
- 不扩大 Frame、模板、边缘点、搜索范围或内存上限。

### 3.4 正式描述符

描述符固定为：

- `operator_id = shape_template_match`；
- `stage_output_type = shape_template_match_output_v1`；
- `FrameAccess::Required`；
- 无前序输出、无派生产物需求；
- StageOutput 必填字段稳定顺序：`matched`、`score`、`translation_x`、`translation_y`、`rotation_deg`、`edge_coverage`、`missing_ratio`；
- DecisionField：`matched: Bool`、`score: Float64`、`edge_coverage: Float64`、`missing_ratio: Float64`；
- 七项 StageOutput 字段顺序固定；实际测量数组只包含六个数值字段：`score`、`translation_x`、`translation_y`、`rotation_deg`、`edge_coverage`、`missing_ratio`；`matched: Bool` 只作为 StageOutput 和 DecisionField，不伪装为数值测量；
- 平移单位 Pixels，旋转单位 Degrees，score/coverage/missing 使用 Unitless；
- 缺陷和 VisualizationDescriptor 为空，执行继续返回 `Visualization::None`；
- 执行错误只有 `preprocessing_failed` 和 `internal_capacity_exceeded`；
- Cooperative 取消、250 ms 上界和 18,624,512 bytes 保守临时内存声明与正式规约逐项一致；
- `editor_display_name` 使用稳定中文名称“轮廓模板匹配”。

### 3.4.1 已确认决策：Bool 不进入测量数组

用户已选择选项 A：StageOutput 保持七字段，实际测量数组只包含六个数值字段。`matched: Bool` 只进入 StageOutput 和 DecisionField；不得扩展公共 `MeasurementValue`，也不得把 Bool 编码为 Int64 或 Float64。

WU1 必须先同步澄清 `ShapeTemplateMatch.md` 和 `OperatorDescriptor.md` 中“七项测量”的歧义，再实施代码。该规约澄清只收窄测量数组定义，不改变七字段 StageOutput、四个 DecisionField 或字段顺序。

### 3.5 执行结果映射

`src/shape::matching::MatchingOutcome` 映射为：

- `Completed`：构造七字段 StageOutput、六项数值测量、空缺陷和 `Visualization::None`；不匹配仍完整提交最佳候选；
- `Cancelled`：返回 `OperatorOutcome::Cancelled`，不构造或提交部分输出；
- `Failed(Preprocess(...))` 和实际 Frame 尺寸不匹配：返回 `preprocessing_failed`；
- 算术、容量或有效参数下的内部边界失败：返回 `internal_capacity_exceeded`；
- `InvalidParameters` 对已构建 Executable 不可达，出现时 panic；
- 所有 Float64 输出在构造 `FiniteF64` 前断言有限且符合正式范围。

### 3.6 注册、Plan、配置和目录

- 只有 WU4 的注册门禁通过后，才将 descriptor 加入 `OperatorRegistry::formal()`；顺序固定为颜色后轮廓；
- Plan 构建继续调用描述符 Builder，不增加 OperatorId 分支；
- 配置 codec 继续把模板当普通 ParameterValue，禁止按 OperatorId 解码；
- `OperatorEditorCatalog` 不增加特判，轮廓条目和四个 DecisionField 必须由同源注册表自动产生；
- DecisionRule 继续使用通用类型绑定和求值；不得新建轮廓专用表达式节点。

### 3.7 快照和 GUI 边界

本阶段只增加配置阶段 ROI 预览，不增加检查结果图元：

- `ProductionStageVisualization` 增加封闭变体 `ShapeSearchRoi(NormalizedRoi)`；
- 生产快照对已验证轮廓参数只解析 `search_roi`，不得解码模板用于 GUI；
- GUI 阶段列表继续显示 `display_name + stage_id`，选中轮廓阶段时可使用 search ROI 叠加现有矩形预览；
- 编辑模式中的轮廓参数保持只读/不支持编辑提示，不实现通用参数表单，不允许插入缺少模板的轮廓阶段；
- 不显示最佳位姿、匹配轮廓、缺失区域或其他阶段 6 图元。

任何 GUI 行为变更都必须由监督者联系用户手工测试。Worker 只能完成自动化的纯状态、快照和视图辅助测试，不能自行宣称 GUI 验收通过。

## 4. 通用执行规则

每个 Worker 必须：

1. 只执行收到的 WU，不实施后续 WU；
2. 读取本计划、指定文件和完成 WU 所必需的直接依赖；
3. 补充当前 WU 的自动化测试并运行指定验证；
4. 报告修改文件、验证结果、偏差和阻塞；
5. 遇到规约冲突、公共类型扩张、算法变化、错误码无法稳定映射或 GUI 产品决策时停止并联系监督者；
6. 不创建子智能体，不提交代码；
7. 不修改执行开始前已有的无关工作区改动；
8. 不运行、恢复或绕过 `shape_qualification --group qualification`；
9. 测试不得依赖 `data/git-no-track/shape/` 中的未跟踪真实图像；使用已提交合成 fixture 或测试内确定性生成图像；
10. 新建或修改的代码文件原则上不超过 500 行。

监督者按“接受、一次聚焦返工、重新规划、联系用户”四种结果裁决。只有通过当前 WU 的验收标准后才能更新执行日志和提交。紧密耦合的 WU1～WU3可以在前一 WU 已接受后复用同一 Worker；注册/Core、快照/GUI 和最终审查优先使用新的独立会话。

实施时新建 `docs/plan/v2/exec/05-shape-operator-integration-log.md`，只记录基线、WU 状态、提交号、验证结果、批准偏差、GUI 手工测试和遗留问题，不把执行流水写入本计划。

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

- 确认阶段 4 日志完成且 `OperatorRegistry::formal()` 仍只有颜色算子；
- 确认 qualification 执行入口保持关闭；
- 记录已有未提交文件，后续提交不得误纳入；
- 任一基线门禁失败时停止，不得把既有失败混入阶段 5；
- 新建执行日志并记录真实结果；
- 基线确认本身不要求创建提交。

## 6. 分步实施

### WU1：澄清测量规约并增加参数 schema 错误映射能力

**目标**：先将已确认的六项数值测量决定写入正式规约，再为算子提供纯函数式、可选的 schema 错误映射，不改变现有颜色算子错误结果。

**范围文件**：

- `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/core/Contract/OperatorDescriptor.md`

- `src/scheme/registry.rs`
- `src/scheme/registry/validation.rs`
- `src/scheme/registry_tests.rs`
- 必要的现有测试辅助构造器

**实施内容**：

1. 澄清轮廓算子的 StageOutput 为七字段、测量数组为六个数值字段，`matched` 不进入测量数组；同步两份正式规约并保持其他契约不变。
2. 在 `ParameterContract` 增加可选 schema 错误映射函数；缺省为无映射。
3. `validate_parameters` 只对 `validate_schema` 返回的错误应用映射，之后仍按声明顺序执行 relation rules。
4. 描述符初始化验证映射配置完整，不引入 OperatorId 特判或外部状态。
5. 更新所有现有 ParameterContract 构造点，颜色算子继续保留原错误码、路径和首错。

**测试要求**：

- 无映射时错误逐字段保持现状；
- 映射可改稳定 code，但保留结构化 path；
- relation rule 错误不被 schema mapper 二次改写；
- mapper 顺序确定且无副作用。

**验证**：

```bash
cargo test scheme::registry
cargo test scheme::validation
cargo test color_mean_match
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：正式规约已明确七字段输出与六项数值测量；通用机制足以支持轮廓字段错误映射，颜色算子和其他配置错误行为无变化。

---

### WU2：建立轮廓参数模式和基础字段校验

**目标**：建立正式模块、完整 ParameterSchema、类型化参数壳和顶层字段稳定错误，不解码模板、不注册算子。

**范围文件**：

- 新建 `src/scheme/operators/shape_template_match/mod.rs`
- 新建 `src/scheme/operators/shape_template_match/contracts.rs`
- 新建 `src/scheme/operators/shape_template_match/tests/schema.rs`
- `src/scheme/operators/mod.rs`

**实施内容**：

1. 声明稳定 OperatorId、StageOutputType、参数字段、推荐值和硬上限常量；生产算法常量是权威值时直接复用并加一致性断言，不复制可漂移数值。
2. 构造严格有序的顶层 schema、`search_roi` schema 和七字段模板 schema。
3. 增加轮廓 schema 错误映射，固定根错误、未知字段、各顶层字段和模板内部错误码。
4. 定义 `ShapeTemplateMatchParameters`，暂不暴露可执行 Builder。

**测试要求**：

- 根非 Object、每个顶层字段缺失、未知字段、错误类型；
- ROI 四字段、模板七字段的缺失、未知和错误类型；
- Int64/Float64 不隐式转换，Float64 非有限值继续由类型保证拒绝；
- 每个单字段最小、最大、低于最小和高于最大；
- 字段校验顺序与正式字段顺序一致；
- 所有错误都在 `operator.shape_template_match.parameter.*` 命名空间且 path 精确。

**验证**：

```bash
cargo test shape_template_match::tests::schema
cargo test scheme::registry
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：参数结构和字段错误稳定、测试文件有界，尚未解码模板、构建 Executable 或进入正式注册表。

---

### WU3：完成关系校验、模板解码和不可变构建

**目标**：使完整有效参数只能解析为执行就绪、持有不可变模板的类型化值。

**范围文件**：

- `src/scheme/operators/shape_template_match/mod.rs`
- `src/scheme/operators/shape_template_match/contracts.rs`
- 新建 `src/scheme/operators/shape_template_match/tests/relations.rs`
- `src/shape/codec.rs` 仅在发现生产 API 缺口时做最小通用调整

**实施内容**：

1. 按批准顺序实现阈值、ROI、部署尺寸、模板尺寸和模板完整性关系校验。
2. 参数关系校验和 Builder 复用同一严格解析函数；由于现有校验与构建接口彼此独立，Builder 可以在构建边界重新解码一次，但执行循环不得再做 Base64 解码或 CRC 校验。
3. 定义仅含类型化执行数据的 `ShapeTemplateMatchExecutable`。
4. 完整校验成功后 Builder 使用不可失败路径；若内部契约破坏则 panic。
5. 暴露仅供快照读取的 `parse_validated_search_roi`，不得让 GUI取得模板或 Executable。

**测试要求**：

- `low = 0`、`low > high` 的固定首错；
- ROI 原点、尺寸、越界、不可表示、空栅格和部署上限；
- ROI 栅格尺寸与模板不一致；
- 模板版本、字段布局、Base64、长度、CRC、计数、顺序、重复、坐标和退化原因映射；
- 最大合法模板和超限模板；
- 大内存分配前拒绝超长文本和超限计数；
- `ParameterValue → typed parameters → Executable` 后不保留原文本，模板逻辑值一致；
- 字段级 mutation 与完整配置校验使用相同参数自身规则。

**验证**：

```bash
cargo test shape_template_match::tests::relations
cargo test shape::codec
cargo test scheme::mutation
cargo test scheme::validation
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：有效参数在配置校验/Plan 构建边界形成执行就绪不可变对象，执行循环不重复解码；所有非法模板有界拒绝且首错稳定。

---

### WU4：实现 Executable 和完整 OperatorDescriptor

**目标**：将已冻结匹配算法适配为正式 OperatorOutcome，但仍不加入 `OperatorRegistry::formal()`。

**范围文件**：

- `src/scheme/operators/shape_template_match/mod.rs`
- `src/scheme/operators/shape_template_match/contracts.rs`
- 新建 `src/scheme/operators/shape_template_match/tests/execution.rs`
- 新建 `src/scheme/operators/shape_template_match/tests/descriptor.rs`
- 必要的已提交合成 fixture

**实施内容**：

1. `ExecutableOperator::execute` 只借用固定 Frame、同一 CancellationObserver 和自身不可变参数，调用 `match_shape_template`。
2. 按第 3.5 节映射 Completed、Failed、Cancelled。
3. 构造七字段 StageOutput、六项数值测量、空缺陷和 `Visualization::None`。
4. 构造完整 descriptor，声明参数、FrameAccess、输出、DecisionField、测量、错误、确定性、资源、取消和编辑名称。
5. 用 `OperatorRegistry::new` 单独初始化含轮廓 descriptor 的测试注册表，覆盖全部描述符自检。

**测试要求**：

- 标准匹配、允许平移和旋转；
- 超限位姿、破损、干扰、错误图案和无有效待测边缘正常 Completed 不匹配；
- 字段值、类型、范围、单位和稳定顺序；
- 不匹配仍提交完整测量；
- 每类生产取消检查点返回 Cancelled 且无部分输出；
- 实际 Frame 尺寸不匹配映射 `preprocessing_failed`；
- 不可达 InvalidParameters 作为契约破坏处理；
- 相同显式输入重复执行逐字段完全一致；
- descriptor 的四个 DecisionField、空缺陷/可视化、250 ms 和资源声明逐项固定。

**验证**：

```bash
cargo test shape_template_match::tests::execution
cargo test shape_template_match::tests::descriptor
cargo test shape::matching
cargo test inspection::operator
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：正式适配器完整履行规约，生产算法没有复制或改动，注册表正式集合仍未变化。

---

### WU5：正式注册、配置往返、Plan 构建和编辑目录

**目标**：通过正式注册门禁，使 v2 配置和 Scheme Manager 识别并构建轮廓阶段。

**范围文件**：

- `src/scheme/registry.rs`
- `src/scheme/registry_tests.rs`
- `src/scheme/plan_tests.rs`
- `src/scheme/codec_tests.rs`
- `src/scheme/editor_catalog.rs` 的测试
- `tests/config_codec.rs`
- `tests/config_domain.rs`

**实施内容**：

1. 先用完整 descriptor 自检和参数测试证明门禁，再将 descriptor 按颜色后轮廓的顺序加入 `OperatorRegistry::formal()`。
2. 验证启用轮廓阶段构建 Executable Stage，禁用轮廓阶段完整校验但不构建。
3. 验证保存器按 schema 顺序确定性写出轮廓参数和模板，重新读取保持逻辑值与文本稳定。
4. 验证 SaveDraft 仍以完整 Plan 实际构建成功为提交前提。
5. 验证 OperatorEditorCatalog 自动出现轮廓条目和四个判定字段，不增加目录特判。
6. 验证 DecisionRule 对 `matched` 和三个 Float64 字段的合法引用可绑定，平移和旋转不可作为 DecisionField。

**测试要求**：

- 纯轮廓配置加载、校验、保存、重载和 Plan 构建；
- 最大合法模板 JSON 往返，字段顺序和末尾格式稳定；
- 非法模板是 `ConfigInvalid`，不是外围 `ConfigLoadFailed`；
- 禁用轮廓阶段仍拒绝无效参数且不进入 executable stages；
- 目录顺序、显示名、字段顺序和类型与正式注册表一致；
- DecisionRule 引用 Bool/Float64 成功，字段不存在或类型不匹配按既有结构化错误失败；
- 纯颜色方案行为不变。

**验证**：

```bash
cargo test scheme::registry
cargo test scheme::plan
cargo test scheme::codec
cargo test scheme::editor_catalog
cargo test --test config_codec
cargo test --test config_domain
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：正式注册表可构建颜色和轮廓阶段，配置外围 codec 无算子特判，编辑目录由注册表自动扩展。

---

### WU6：Inspection Core 单算子执行与判定测试

**目标**：证明轮廓输出进入累计上下文、测量和 DecisionRule 的通用路径，无需增加 Core 算子分支。

**范围文件**：

- `src/inspection/core_tests.rs`
- `tests/inspection_core.rs`
- 必要的测试 support/fixture
- `src/inspection/core.rs` 仅在发现通用契约缺陷时修改

**实施内容**：

1. 以正式注册表和构建后的 Plan 执行纯轮廓方案。
2. 验证 Bool 和 Float64 DecisionField 的实际求值。
3. 验证测量按阶段及 descriptor 声明顺序进入 InspectionCoreOutput。
4. 验证轮廓 Failed/Cancelled 短路判定并不发布本阶段输出。
5. 保持最终 `Visualization::None`。

**测试要求**：

- 纯轮廓 Pass/Fail；
- `matched == true/false`；
- `score`、`edge_coverage`、`missing_ratio` 的 Float64 比较；
- 完整 StageOutput 契约检查和六项数值测量顺序；
- Failed/Cancelled 不执行 DecisionRule；
- 相同 Frame 和 Plan 重复执行结果一致。

**验证**：

```bash
cargo test inspection::core
cargo test --test inspection_core
cargo test shape_template_match::tests::execution
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：Core 不按算子类型分支即可执行轮廓阶段并完成判定、测量和短路语义。

---

### WU7：多算子组合和工作流回归

**目标**：覆盖颜色、轮廓混合顺序、禁用阶段、错误短路和保存后生产构建；避免把组合矩阵塞入 WU6 的单个超大测试文件。

**范围文件**：

- 新建或扩展 `tests/inspection_core.rs` 的独立 shape 组合模块
- `tests/production_workflow.rs`
- `tests/edit_workflow.rs`
- `tests/config_domain.rs`
- 必要的 `tests/support/`

**测试要求**：

- 颜色后轮廓、轮廓后颜色均按配置顺序执行；
- 多阶段测量按阶段顺序和各自 descriptor 顺序稳定合并；
- DecisionRule 同时引用颜色和轮廓字段；
- 禁用轮廓阶段不执行且不得被引用；
- 轮廓失败和取消短路后续颜色阶段；
- 前序颜色失败和取消时轮廓不执行；
- 保存、重新加载、测试 Plan 和生产 Plan 保持模板及结果一致；
- 空方案和纯颜色方案回归通过；
- Inspection Actor、Worker、取消、ReturnHome 和 Shutdown 的既有协议不因长耗时轮廓算子改变。

**验证**：

```bash
cargo test --test inspection_core
cargo test --test production_workflow
cargo test --test edit_workflow
cargo test --test config_domain
cargo test inspection::worker
cargo test inspection::actor
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：纯颜色、纯轮廓和混合方案均保持线性执行、稳定聚合、失败/取消短路和资源释放语义。

---

### WU8：生产阶段投影、GUI 识别和用户手工测试

**目标**：使生产快照和现有 GUI 阶段列表识别轮廓算子及其 search ROI，同时保持参数只读和结果 Visualization::None。

**范围文件**：

- `src/app_controller/snapshot.rs`
- `src/app_controller/snapshot_tests.rs`
- `src/gui/roi.rs`
- `src/gui/stage_selection.rs`
- `src/gui/edit_views.rs` 仅增加明确只读/不支持提示时修改
- `src/gui_tests.rs`

**实施内容**：

1. 增加 `ShapeSearchRoi` 封闭投影并从已验证参数提取 search ROI。
2. GUI 生产阶段选择继续按 StageId，标签包含 display_name 和 stage_id。
3. 生产实时预览对选中轮廓阶段显示 search ROI；不解析模板，不绘制匹配结果。
4. 编辑模式轮廓参数不可编辑，不生成缺模板默认阶段，不误用颜色表单。
5. 增加纯函数和快照自动化测试。

**自动化验证**：

```bash
cargo test app_controller::snapshot
cargo test gui::roi
cargo test gui::stage_selection
cargo test gui_tests
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**用户手工测试门禁**：自动化验证通过后，监督者必须联系用户并提供一份包含有效模板的测试配置，请用户确认：

1. 编辑模式阶段列表显示轮廓算子的中文名称、阶段 display_name 和 stage_id；
2. 选择轮廓阶段不会显示可编辑颜色参数，也不能构造缺模板阶段；
3. 进入生产模式后轮廓阶段可被选择，实时预览矩形对应 search ROI；
4. 执行测试/生产检查时 GUI 保持响应，没有在 GUI 线程执行轮廓计算；
5. 当前阶段只显示文字测量，不出现伪造的匹配轮廓图元；
6. 颜色阶段的选择、ROI 和显示无回归。

用户必须回传“通过”或逐项问题。未收到用户结果时，WU8 记录为“自动化通过，等待 GUI 手工测试”，不得标记完成，不得由 Worker代替用户确认。

**验收标准**：自动化测试通过且用户手工确认 GUI 行为；任何问题按局部缺陷返工并重新请求受影响项目测试。

---

### WU9：阶段收尾、全量门禁和最终审查

**目标**：核对全部交付物、更新阶段清单和执行日志，完成项目级验证和独立审查。

**范围文件**：

- `docs/plan/v2/05-shape-operator-integration.md`
- `docs/plan/v2/exec/05-shape-operator-integration-log.md`
- 必要的阶段索引状态记录

**实施内容**：

1. 对照阶段 5 文件逐项核对模块、参数、描述符、注册、Plan、Core、配置、目录、快照和测试证据；只有已有提交和验证证据时才勾选。
2. 记录每个 WU 的提交号、验证结果、批准偏差和 GUI 用户回传。
3. 检索确认正式算子只复用 `src/shape/`，没有第二份预处理、模板解码或匹配实现。
4. 检索确认 GUI、App Controller 和 Scheme Manager 不执行轮廓图像计算。
5. 确认没有模板提取命令、确认流程、最终结果图元、尺度/透视/GPU、外部模板资产或参数自动调整。
6. 确认未运行或恢复 qualification 执行入口。

**最终验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
git diff --check
git status --short
```

之后使用一个新的只读 Reviewer，输入仅包含本计划、阶段起点、相关提交/diff、验证结果和 GUI 手工测试结果。Reviewer 重点检查：

- 正式 descriptor 与 ShapeTemplateMatch 规约一致；
- 参数首错、模板分配边界和内部原因没有被 generic schema 掩盖；
- 模板解码只发生在配置校验/Plan 构建边界，执行循环只读取 Plan 持有的不可变模板；
- 执行错误、正常不匹配、取消和输出/测量单位边界正确；
- 注册、Plan、DecisionRule、Core 和目录没有 OperatorId 特判扩散；
- 多算子顺序、短路和纯颜色回归完整；
- 快照只投影 search ROI，检查结果仍为 Visualization::None；
- 未混入阶段 6 提取和可视化能力；
- qualification 执行入口未被恢复或调用。

Reviewer 发现阻塞问题时，监督者验证后安排一次聚焦返工并重跑受影响门禁。无阻塞问题且 GUI 手工测试通过后，提交收尾文档。

**验收标准**：阶段清单、代码、测试、日志、GUI 用户确认和 Reviewer 结论一致，工作区无未解释改动。

## 7. WU 依赖和提交边界

```text
基线
  → WU1 schema 错误映射
  → WU2 参数结构与字段校验
  → WU3 关系、模板解码与不可变构建
  → WU4 Executable 与完整 descriptor
  → WU5 正式注册、配置、Plan、目录
  → WU6 Core 单算子执行与判定
  → WU7 多算子组合与工作流回归
  → WU8 快照、GUI 与用户手工测试
  → WU9 收尾、全量门禁与 Reviewer
```

全部 WU 顺序执行。WU6 与 WU8 虽然主要修改不同文件，但都依赖 WU5 的正式注册状态；为避免共享测试辅助和接口在并行工作中漂移，本阶段不并行安排写入任务。

建议每个已接受 WU形成独立提交。WU2～WU4高度耦合时可以在每个 WU独立验收后复用同一 Worker 会话，但仍按 WU分别报告和提交。WU8 的用户手工测试证据未返回前不得提交阶段完成状态。

## 8. 阶段完成标准

只有同时满足以下条件，阶段 5 才能标记完成：

1. `shape_template_match` 参数模式、关系、模板解码和稳定错误码符合正式规约；
2. 模板只在配置校验和 Plan 构建边界有界解码，Executable 和 Plan 只持有不可变执行就绪值，执行循环不重复解码；
3. 正式 descriptor 的身份、FrameAccess、七字段输出、四个 DecisionField、六项数值测量、执行错误、取消和资源声明完整且自检通过；
4. `OperatorRegistry::formal()` 按稳定顺序包含颜色和轮廓算子；
5. 含完整模板的 v2 配置可以加载、校验、保存、重载并构建 Plan；
6. 纯轮廓和混合方案可以执行，轮廓 Bool/Float64 字段可以参与 DecisionRule；
7. 不匹配产生 Completed 和完整测量，执行失败或取消短路后续阶段且无部分输出；
8. 多阶段测量按阶段和算子声明顺序稳定合并；
9. OperatorEditorCatalog 自动包含轮廓算子及四个公开字段；
10. ProductionStagePreview 和 GUI 可识别轮廓 search ROI，参数仍只读，用户手工测试通过；
11. 颜色算子、空方案、配置、Actor、Worker、取消、模式切换和关机无回归；
12. 未实现阶段 6 模板提取、确认、结果图元或自动容差；
13. 未重复运行 qualification，阶段 4 报告检查继续通过；
14. 格式、Clippy、全量测试和 diff 检查全部通过；
15. 最终 Reviewer 无阻塞发现，执行日志和阶段清单具有提交及验证证据。
