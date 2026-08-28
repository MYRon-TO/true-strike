# 阶段 3 执行计划：颜色鲁棒性与 HSV 提取

## 1. 目的

本文件指导子智能体实施 [阶段 3：颜色鲁棒性与 HSV 提取](../03-color-robustness-extraction.md)。完成后，`color_mean_match` 对黑色、白色和灰色目标按固定规则忽略 Hue，但继续比较 S/V；用户可以从当前颜色阶段已经提交的 ROI 和命令处理时固定的最新 Frame 提取 HSV 候选，预览后确认，并通过一次既有 `ReplaceStageParameters` 提交 target。

本计划只覆盖阶段 3，不实现自动容差推导、多帧统计、颜色标定、通用图像编辑 Worker、长期 Authoring Actor、轮廓提取或阶段 4 以后能力。

## 2. 当前基线

计划编写时：

- 当前分支为 `v2`，HEAD 为 `b79b577`，工作区干净；
- 阶段 2 已完成，执行日志为 `02-stage-editor-expression-log.md`；
- `color_mean_match` 的 ROI 栅格化、RGB 累加、RGB→HSV、容差比较和输出构造集中在 `src/scheme/operators/color_mean_match.rs`；
- 当前匹配始终比较 Hue，尚无固定黑色阈值或无彩色阈值；
- App Controller 尚无颜色提取命令、候选响应和阻塞计算协调；
- GUI 已有颜色参数表单、ROI 拖选、单次 `ModifyDraft` 协调和最新 Frame 预览，但尚无提取候选状态；
- `ColorMeanMatchForm::default()` 当前产生空字段，尚未提供颜色容差推荐初始值；
- GUI 已通过启动期依赖取得 `LatestFrameReader`，但不得在 GUI 中遍历像素。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的稳定决策

### 3.1 固定阈值和推荐容差

固定：

```text
BLACK_V_THRESHOLD = 0.08
ACHROMATIC_S_THRESHOLD = 0.10

RECOMMENDED_TOLERANCE_H_DEG = 15.0
RECOMMENDED_TOLERANCE_S = 0.10
RECOMMENDED_TOLERANCE_V = 0.10
```

规则：

```text
ignore_h = target.v <= 0.08 OR target.s <= 0.10
matched =
    (ignore_h OR delta_h_deg <= tolerance.h_deg)
    AND delta_s <= tolerance.s
    AND delta_v <= tolerance.v
```

阈值包含边界，只按构建后的目标 HSV 判断。即使忽略 Hue，也必须照常计算和输出 `mean_h_deg`、`delta_h_deg`。阈值不是参数，不进入配置文件、参数模式或 GUI 输入控件。

阈值依据必须写入正式算子规约并固化为测试表：

- 黑色及近黑 RGB8：`(0,0,0)`、`(8,8,8)`、`(20,20,20)`；`20/255 < 0.08`；
- 白色、灰色和近灰 RGB8：`(255,255,255)`、`(128,128,128)`、`(128,124,124)`，其 S 不高于 `0.10`；
- 明确彩色样本：红、绿、蓝及 `RGB8(128,102,102)`，最后一项 S 约为 `0.203`，不得被无彩色阈值吞入；
- 阈值边界通过直接构造 target 的 `0.08 ± epsilon`、`0.10 ± epsilon` 测试，不依赖 RGB8 是否恰好可表示边界。

推荐容差只用于新建颜色阶段表单的初始值，或后续明确的恢复推荐值操作；本阶段只实现新建表单初始值。提取、候选预览、候选确认和已有阶段表单重建均不得覆盖现有 tolerance。

### 3.2 共享 ROI 颜色测量

新增与 AppState、Store、GUI 和配置文件无关的纯颜色测量模块，建议文件为 `src/scheme/operators/color_measurement.rs`：

```text
RoiColorMeasurement
├── mean_r: f64
├── mean_g: f64
├── mean_b: f64
├── mean_h_deg: f64
├── mean_s: f64
├── mean_v: f64
└── pixel_count: i64

measure_roi_color(frame, roi, optional_cancellation)
    -> Completed(RoiColorMeasurement)
     | Cancelled
     | Failed(ColorMeasurementError)
```

约束：

- ROI 栅格化、遍历顺序、整数累加、均值归一化和 RGB→HSV 分支只能保留一份实现；
- 正式算子和颜色提取必须调用同一函数；
- 正式算子继续在首像素前、每行后、RGB 均值后观察既有取消信号；提取传入无取消信号，但仍在独立阻塞执行环境运行；
- 规范 Frame 与已验证 ROI 应当总能完成。栅格化空区、边界或算术问题使用封闭 `ColorMeasurementError` 返回给提取命令；正式算子遇到这些情况仍按内部契约破坏 `panic`；
- 阻塞任务自身 panic 或 Join 失败是内部实现错误，直接 `panic`，不得伪装为不匹配或业务提取失败；
- 共享逻辑不得构造 StageOutput、Measurement、Presentation 或 GUI 图像句柄。

### 3.3 提取命令和候选

新增前台命令：

```text
ExtractColorTarget
├── expected_draft_version: u64
└── stage_id: StageId
```

成功响应携带：

```text
ColorTargetCandidate
├── mode_session_id: ModeSessionId
├── source_draft_version: u64
├── source_frame_id: FrameId
├── source_frame: Arc<Frame>
├── stage_id: StageId
├── source_roi: NormalizedRoi
├── mean_r: f64
├── mean_g: f64
├── mean_b: f64
├── target_h_deg: f64
├── target_s: f64
├── target_v: f64
└── pixel_count: i64
```

响应使用封闭分类：

```text
ExtractColorTargetResponse
├── Candidate(ColorTargetCandidate)
├── ShuttingDown
├── InvalidMode(InvalidMode)
├── DraftVersionConflict { expected, actual }
├── StageNotFound(StageId)
├── OperatorMismatch { stage_id, actual_operator_id }
├── NoFrame
└── ExtractionFailed(ColorMeasurementError)
```

校验顺序固定为：生命周期 → EditMode → `draft_version` → 阶段存在 → `operator_id == color_mean_match` → 固定 Latest Frame → 阻塞测量。失败不读取后续输入，不修改草稿、版本、文件或 Presentation。

提取只使用权威草稿中已经提交的 ROI，不使用 GUI 正在输入但尚未提交的 ROI 或参数。候选中的 target 来自共享测量结果；不携带或计算 tolerance。

### 3.4 App Controller 执行边界

- `ExtractColorTarget` 是 `ForegroundOperation::ExtractingColorTarget`，遵守现有 `Executing → Idle → 可靠响应` 边界；
- App Controller 固定 `ModeSessionId`、草稿版本、StageId、ROI 和 `Arc<Frame>` 后，通过 `tokio::task::spawn_blocking` 执行共享测量；
- 不复用 Inspection Actor、Inspection Worker、InspectionMetadata 或 InspectionPresentation；
- 不新增长期持有状态的 Authoring Actor；
- 提取等待期间 App Controller 可以继续处理 InspectionEvent、Camera/Inspection 投影并发布快照，但不得开始处理后续应用命令；ReturnHome 和 Shutdown 保持 FIFO 排队；
- 计算完成后重新确认生命周期仍为 Running、仍为同一个 EditMode 会话、草稿版本和目标阶段仍匹配。若内部状态已不匹配，释放候选资源并按当前守卫返回对应失败；不得提交候选为领域状态；
- 本阶段不强制终止已经开始且有界的提取。关机请求按命令顺序排队；
- 成功响应将候选及固定 Frame 共享引用转移给 GUI。App Controller 不保留候选副本。

### 3.5 GUI 本地候选状态

GUI 使用封闭本地状态，建议独立文件 `src/gui/color_extraction.rs`：

```text
ColorExtractionState
├── Idle
├── Extracting { stage_id, source_draft_version }
├── Candidate(ColorTargetCandidate)
└── Applying(ColorTargetCandidate)
```

规则：

- 仅在 EditMode、当前选择阶段为 `color_mean_match`、存在当前预览 Frame、无其他前台命令、无 `ModifyDraft` 在途、无 ROI 拖选或提交时启用“提取目标颜色”；
- `Extracting` 期间禁止重复提取、ROI 修改和其他草稿修改；
- 候选预览使用候选固定的 `source_frame` 和 `source_roi`，显示 FrameId、RGB 均值、HSV、像素数，并标记“尚未应用”；Latest Frame Store 后续更新不得替换候选来源；
- 用户取消只把状态置为 Idle，不发送 AppCommand 或 `ModifyDraft`；
- 用户确认前必须检查当前模式会话、选择 StageId 和权威 `draft_version` 与候选来源一致；不一致时清除候选并提示重新提取，不自动重试；
- 确认时以当前权威阶段参数为基础，只替换 target，原样保留 ROI 和 tolerance，构造一次 `ReplaceStageParameters`，并复用既有 `SubmitMutation`、`ModifyObservation` 和响应/快照乱序协议；
- 应用成功或失败后释放候选 Frame。失败时按既有错误展示，版本冲突明确要求重新提取；
- 返回 Home、模式会话变化、选择阶段变化、目标阶段删除或改为其他算子、关机时清除候选；仅 Latest Frame 更新不清除已经固定的候选；
- 候选不进入 AppViewSnapshot、DraftConfigSnapshot、InspectionPresentation 或最近检查结果。

### 3.6 GUI 文本

- 当当前有效 target 满足固定阈值时显示：“色相不参与匹配，仍比较饱和度和明度”；
- `ignore_h` 不作为参数或复选框展示；
- NoFrame、版本过期、阶段不存在、算子类型变化和提取失败使用不同中文提示；
- 应用后未保存继续使用既有未保存提示；
- GUI 不执行 ROI 像素遍历或 RGB→HSV 计算。

## 4. 通用执行规则

每个步骤由一个新的 Worker 执行。Worker 只能读取本计划、当前步骤指定文件和完成该步骤所必需的直接依赖，不得执行后续步骤或创建子智能体。

每个 Worker 必须：

1. 只实施当前步骤；
2. 补充或更新当前步骤要求的测试；
3. 独立运行当前步骤规定的验证命令；
4. 报告修改文件、验证结果、偏差和阻塞；
5. 遇到未批准接口选择、范围扩张或规约冲突时停止并联系监督者；
6. 不提交代码，由监督者轻量复核后提交；
7. 不修改或提交执行开始前已经存在的无关工作区改动；
8. 新建或修改的代码文件原则上不超过 500 行；接近上限时按职责拆分。

监督者在每步完成后轻量复核。无偏差时单独提交该步骤；出现偏差时只允许同一 Worker 修正一次，第二次仍失败则停止并联系用户。

执行日志不得写入本文件。实施时新建 `docs/plan/v2/exec/03-color-robustness-extraction-log.md`，只记录基线、步骤状态、提交号、验证结果、GUI 手工测试结果和遗留问题。

## 5. 基线确认

正式执行步骤 1 前，由监督者执行：

```bash
git status --short --branch
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

要求：

- 确认阶段 2 日志状态为完成；
- 记录现有未提交文件，后续提交不得误纳入；
- 任一基线门禁失败时停止，不得把既有失败混入阶段 3；
- 新建执行日志并记录真实结果；
- 基线确认本身不要求创建提交。

## 6. 分步实施

### 步骤 1：固定阶段 3 正式规约

**目标**：先固定阈值、共享测量、命令顺序、执行边界、候选资源和 GUI 确认协议。

**主要文件**：

- `docs/core/Operators/ColorMeanMatch.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Architecture.md`
- `docs/core/Scope/v2.md`
- `docs/README.md`

**实施内容**：

1. 将第 3.1 节阈值、依据、包含边界、目标决定规则和推荐容差写入正式算子规约。
2. 将算子规约从 v1 颜色语义更新为 v2；保留输出字段和参数结构不变。
3. 固定共享测量输入、输出、确定性、错误和取消边界。
4. 在消息规约加入提取命令、可靠响应、前台操作和候选结构。
5. 在用例规约写明严格校验顺序、固定 Frame、阻塞计算、完成后复核和不修改草稿。
6. 在资源规约写明候选 Frame 的创建、转移、GUI 持有和取消/应用/模式变化/关机释放边界。
7. 在执行规约固定提取等待期间的命令 FIFO、事件处理和非 Actor 线程计算。
8. 增加系统不变量：检查和提取共享颜色测量；候选不等于草稿；GUI 不执行图像计算；候选来源 Frame 固定。
9. 更新架构和索引，但不建立 Authoring Actor。

**禁止事项**：

- 不先写实现再反推规约；
- 不把阈值或 `ignore_h` 加入配置参数；
- 不让候选进入快照或 Presentation；
- 不改变 Inspection Actor 或 Inspection Worker 协议。

**验证**：

```bash
git diff --check
```

人工交叉检查 `ColorMeanMatch.md`、`Messages.md`、`UseCases.md`、`Resources.md` 和 `ExecutionAndCancellation.md` 对命令顺序、候选所有权和线程边界的描述一致。

**完成标准**：正式规约可以独立回答阈值、共享算法、错误顺序、候选来源、线程边界、确认提交和释放时机。

---

### 步骤 2：提取共享 ROI 颜色测量纯逻辑

**目标**：将 ROI 栅格化、RGB 均值和 RGB→HSV 提取为单一实现，暂不改变 Hue 匹配规则。

**主要文件**：

- 新建 `src/scheme/operators/color_measurement.rs`
- `src/scheme/operators.rs`
- `src/scheme/operators/color_mean_match.rs`
- `src/scheme/operators/color_mean_match_tests/`
- 新建或对应的颜色测量测试模块

**实施内容**：

1. 实现第 3.2 节的类型和纯函数。
2. 移动而不是复制现有栅格化、遍历、累加和 HSV 逻辑。
3. 让正式算子调用共享函数，再从结果计算差值、匹配和 StageOutput。
4. 保留现有取消检查点、资格验证 hook、遍历顺序、数值结果和资源上界。
5. 提供提取路径可用的显式错误，不用 panic 表达可分类的测量失败；正式算子将有效输入下错误视为内部契约破坏。
6. 不加入阈值匹配和 App Controller/GUI 代码。

**测试要求**：

- 共享函数和原算子对相同 Frame/ROI 得到逐字段完全相等的 RGB、HSV 和像素数；
- 单像素、全帧、边界 ROI 和非整数像素边界栅格化保持原结果；
- RGB8 黑、白、灰、红、绿、蓝和混合色转换结果稳定；
- 首像素前、每行后和 RGB 均值后的取消行为保持；
- 无取消提取路径不会读取全局状态；
- 原有执行、输出范围和资格验证测试继续通过。

**验证**：

```bash
cargo test scheme::operators::color_measurement
cargo test scheme::operators::color_mean_match
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：仓库只剩一份 ROI 颜色测量实现，正式算子行为除内部复用外不变。

---

### 步骤 3：实现无彩色 Hue 规则和推荐初始容差

**目标**：在共享测量基础上完成 v2 匹配语义和新建阶段推荐值。

**主要文件**：

- `src/scheme/operators/color_mean_match.rs`
- `src/scheme/operators/color_mean_match_tests/`
- `src/gui/form.rs`
- 对应 GUI 表单测试

**实施内容**：

1. 增加并公开只读固定阈值常量，按第 3.1 节修改匹配条件。
2. 忽略 Hue 时仍保留 H 均值和差值输出。
3. 不修改参数模式、配置编码或 OutputContract。
4. 为 `ColorMeanMatchForm` 实现明确默认值：只预填推荐 tolerance，ROI 和 target 继续保持待用户输入；从已有参数构造时完整保留已有 tolerance。
5. 不在提取路径自动修改 tolerance。

**测试要求**：

- target V 等于、低于、高于 `0.08`；
- target S 等于、低于、高于 `0.10`；
- 黑、白、灰和明确彩色样本分类符合阈值依据；
- 忽略 H 时 H 超限但 S/V 合格仍匹配；
- 忽略 H 时 S 或 V 超限仍不匹配；
- 彩色 target 继续使用圆周 Hue 最短距离；
- 输出 H 和 H 差值在忽略时仍存在且范围正确；
- 新建表单只预填 `15.0/0.10/0.10`，已有参数 round-trip 不变；
- 参数 schema、编码和决策字段不增加 `ignore_h`。

**验证**：

```bash
cargo test scheme::operators::color_mean_match
cargo test gui::form
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：无彩色目标按固定阈值跳过 H 条件，S/V 和全部输出保持有效；推荐值只影响新建表单。

---

### 步骤 4：实现提取消息、候选类型和客户端 API

**目标**：建立类型化边界，不接入 Actor 执行和 GUI。

**主要文件**：

- `src/app_controller/message.rs`
- `src/app_controller/actor.rs`
- 必要时新建 `src/app_controller/color_extraction.rs`
- `src/app_controller/snapshot.rs`
- `src/app_controller/actor_tests/` 中仅限消息/客户端边界测试
- `src/lib.rs` 或必要 re-export

**实施内容**：

1. 增加第 3.3 节的候选、响应和错误类型。
2. 为公开 `AppCommand`、内部 `Command`、`AppCommandKind` 和 `AppControllerClient` 增加提取入口。
3. 增加 `ForegroundOperation::ExtractingColorTarget` 映射。
4. 候选持有 `Arc<Frame>`，全部数值使用共享测量结果类型的稳定值；不携带 tolerance、可执行算子或可变草稿。
5. 响应使用一次性可靠通道；不得放入 AppViewSnapshot。
6. 此步骤只打通类型和发送接口，Actor 暂可由测试专用占位或下一步一次性接入，但不得实现 GUI。

**测试要求**：

- AppCommand kind、前台操作和内部命令映射完整；
- 客户端发送一次命令并接收一次类型化响应；
- 候选的 Arc Frame 可独立于发送方存活；
- AppViewSnapshot 未增加候选字段；
- ShuttingDown 拒绝路径类型完整。

**验证**：

```bash
cargo test app_controller::message
cargo test app_controller::actor
cargo test app_controller::snapshot
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：颜色提取具有完整可靠命令接口，且未污染快照和检查消息。

---

### 步骤 5：实现 App Controller 提取协调和阻塞执行

**目标**：按批准顺序固定权威输入，在独立阻塞线程完成测量并返回候选。

**主要文件**：

- `src/app_controller/actor.rs`
- `src/app_controller/actor/driver.rs`
- `src/app_controller/actor_tests/`
- `src/frame_store.rs` 的测试辅助代码（仅必要时）
- `tests/edit_workflow.rs` 或独立颜色提取集成测试

**实施内容**：

1. 按第 3.3 节严格顺序处理命令守卫。
2. 从权威草稿解析目标颜色阶段的已提交 ROI。
3. 固定命令处理边界的最新 `Arc<Frame>`、会话、版本、StageId 和 ROI。
4. 使用 `spawn_blocking` 调用共享测量，结果通过带 command_seq 的内部完成消息回到 driver。
5. 将提取加入现有 pending foreground command 协调；等待时继续处理投影和 InspectionEvent，但禁止启动后续命令。
6. 完成后复核生命周期、会话、版本和阶段，再构造候选并按 `Idle` 后可靠响应。
7. Join panic/取消直接 panic；共享测量显式错误映射为 `ExtractionFailed`。
8. 不联系 Inspection Actor，不生成 InspectionMetadata，不改变 Presentation。

**测试要求**：

- InvalidMode 先于版本、阶段和帧检查；
- DraftVersionConflict、StageNotFound、OperatorMismatch、NoFrame、ExtractionFailed 分类明确；
- 固定 Frame 后发布的新帧不影响候选 FrameId 或 HSV；
- 相同 Frame/ROI 的正式算子和候选 HSV、RGB、像素数完全一致；
- 成功和全部业务失败均不改变草稿、`draft_version`、配置文件和 Presentation；
- `Executing(ExtractingColorTarget)` 在等待期间保持，最终先 Idle 后响应；
- 阻塞测量线程与 App Controller driver 线程不同；
- 提取等待时 InspectionEvent 仍可更新合法 Presentation；
- 后续 ModifyDraft、ReturnHome、Shutdown 不越过提取命令；
- 候选 Frame 引用在响应被丢弃后释放，Store 和后续帧不受影响。

**验证**：

```bash
cargo test app_controller::actor
cargo test --test edit_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：提取在独立阻塞环境执行，命令顺序、固定输入、响应和资源边界均可自动验证。

---

### 步骤 6：实现 GUI 候选纯状态和单 mutation 构造

**目标**：先完成可独立测试的 GUI 本地状态，不修改视图布局。

**主要文件**：

- 新建 `src/gui/color_extraction.rs`
- `src/gui.rs`
- `src/gui/form.rs`
- `src/gui/update.rs`
- `src/gui/refresh.rs`
- `src/gui/shutdown.rs`
- 对应模块单元测试

**实施内容**：

1. 实现第 3.5 节状态机、候选适用性检查和清理规则。
2. 增加提取、收到响应、取消候选、确认候选和应用结果消息。
3. 发起提取时使用当前权威 `draft_version` 和选择 StageId。
4. 确认候选时从当前权威参数重建值，只替换 target，并构造一个 `ReplaceStageParameters`。
5. 复用 `SubmitMutation` 和 `ModifyObservation`，不得新建候选提交协议。
6. Extracting/Applying 期间锁定草稿修改和 ROI 交互。
7. 模式、会话、阶段选择、阶段存在性、算子类型或关机变化时清理候选；新预览帧不清理已固定候选。
8. 完成或失败后释放候选 Frame；版本过期不重试。

**测试要求**：

- Idle→Extracting→Candidate→Applying→Idle 合法路径；
- 所有非法或重复消息不产生第二个命令；
- 取消候选发送零个 AppCommand/ModifyDraft；
- 确认只产生一个 ReplaceStageParameters；
- target 替换为候选值，ROI 和 tolerance 逐值不变；
- 当前版本、会话或 StageId 不一致时拒绝并清理；
- 阶段删除、改算子、返回 Home 和关机清理；
- Latest Frame 更新不改变候选 source_frame_id；
- 提取和应用在途禁止 ROI 和其他草稿提交；
- 候选不进入 edit_form 权威值，应用成功快照到达前不得显示为已提交。

**验证**：

```bash
cargo test gui::color_extraction
cargo test gui::form
cargo test gui::update
cargo test gui::refresh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：候选生命周期和确认 mutation 可由纯状态测试完整证明，不依赖 GUI 人工点击。

---

### 步骤 7：接入 GUI 候选视图和用户文本

**目标**：完成按钮、候选预览、提示和无彩色说明，不在 GUI 计算像素。

**主要文件**：

- `src/gui/edit_views.rs`
- `src/gui/views.rs` 或实际编辑主视图文件
- `src/gui/roi.rs`
- `src/gui/preview.rs` 或现有 Frame→预览句柄模块
- `src/gui/texts.rs`
- `src/gui.rs`
- 对应 GUI 结构测试

**实施内容**：

1. 在适用状态显示并启用“提取目标颜色”。
2. Extracting 时显示在途状态并禁用重复操作。
3. Candidate 时使用固定 Frame 和来源 ROI 展示候选；显示 RGB、HSV、像素数、FrameId 和“尚未应用”。
4. 增加“应用候选”和“取消”操作。
5. 按第 3.6 节显示无彩色说明和结构化失败文本。
6. 保持已有未保存提示、ROI 覆盖层和预览最新值语义。
7. 只允许既有展示转换生成 iced image handle；不得在 view/update 中遍历 ROI 像素或执行 RGB→HSV。
8. 候选不得出现在最近检查结果区。

**自动化测试要求**：

- 按钮可见性和启用条件覆盖颜色/非颜色阶段、有帧/无帧、在途/空闲；
- 候选文本包含来源和“尚未应用”；
- 黑、白、灰 target 显示无彩色说明，彩色 target 不显示；
- 各响应错误映射到不同文本；
- Candidate 使用 source_frame 而非当前 preview；
- 视图消息只能触发步骤 6 已批准的状态转换。

**验证**：

```bash
cargo test gui
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：GUI 功能已接入且自动化结构测试通过；尚未宣称 GUI 手工验收完成。

---

### 步骤 8：应用级回归和 GUI 手工测试门禁

**目标**：补齐端到端自动化证据，并由用户执行 GUI 相关手工测试。

**主要文件**：

- `tests/edit_workflow.rs` 或新建 `tests/color_extraction_workflow.rs`
- `src/gui_tests.rs`
- 必要的测试 fixtures
- `docs/plan/v2/exec/03-color-robustness-extraction-log.md`

**自动化实施内容**：

1. 覆盖进入 EditMode、提取候选、确认、草稿版本递增一次、保存和重新加载。
2. 证明确认只修改 target，ROI 和 tolerance 保存重载后不变。
3. 覆盖取消、NoFrame、版本冲突、阶段删除/改算子和模式切换清理。
4. 覆盖提取后测试检查，证明候选与正式算子使用相同 HSV，且候选本身不进入检查结果。
5. 覆盖无彩色匹配端到端：H 超限但 S/V 合格通过，S/V 超限失败。
6. 回归 ROI 拖选、阶段名称、表达式引用、保存、测试检查、生产检查和关机。

**自动化验证**：

```bash
cargo test --test color_extraction_workflow
cargo test --test edit_workflow
cargo test --test production_workflow
cargo test --test shutdown_workflow
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

若未新建独立 `color_extraction_workflow` target，应使用实际承载这些用例的测试目标替换第一条命令，并在日志说明。

**GUI 手工测试门禁**：

自动化验证通过后，监督者必须停止后续步骤并联系用户，不得由 Worker 或 Reviewer 声称代测。向用户提供以下清单：

1. 进入 EditMode，选择颜色阶段且有预览帧时，“提取目标颜色”可用；无帧或非颜色阶段不可用。
2. 点击提取后，重复提取、ROI 拖选和其他草稿修改被禁用，GUI 保持响应。
3. 候选显示来源 ROI、FrameId、RGB、HSV、像素数和“尚未应用”。
4. 摄像头继续更新时，候选仍显示固定来源帧，不跳到新帧。
5. 取消候选后草稿、未保存状态、ROI、target 和 tolerance 均不变化。
6. 再次提取并应用后，只有 target 变化，ROI 和 tolerance 不变，并出现未保存提示。
7. 保存、返回主页、重新进入编辑模式后 target 保持新值。
8. 黑色、白色或灰色 target 显示“色相不参与匹配，仍比较饱和度和明度”；彩色 target 不显示该说明。
9. 候选存在时切换阶段或返回主页，候选被清除；重新进入后不会恢复旧候选。
10. 提取完成前请求退出或关机时，操作按顺序完成，无卡死、panic 或残留候选。
11. 测试检查结果区不显示颜色提取候选，仍只显示正式检查结果。
12. 故意制造版本过期或在提取后改变阶段时，系统要求重新提取且不自动重试。

请用户选择：

- `A`：12 项全部通过；
- `B`：存在失败，并提供失败项编号、实际现象和可复现步骤；
- `C`：当前无法测试，并说明缺少摄像头、环境或其他阻塞。

收到 `A` 才能完成本步骤。收到 `B` 时只允许对应 Worker 修正一次并重新执行受影响自动化测试及手工项；再次失败触发 circuit breaker。收到 `C` 时记录阻塞并停止阶段 3，不得标记完成。

**完成标准**：应用级自动化全部通过，用户明确回复 `A`，结果写入执行日志。

---

### 步骤 9：阶段收尾和最终项目级验证

**目标**：完成资料、全量门禁和最终验收，不扩展范围。

**主要文件**：

- `docs/plan/v2/03-color-robustness-extraction.md`
- `docs/plan/v2/exec/03-color-robustness-extraction-log.md`
- 本阶段实际涉及的测试和文档索引

**实施内容**：

1. 对照阶段文件逐项确认交付物和完成标准；只在有提交和验证证据时勾选。
2. 记录每步提交号、验证命令、GUI 用户回复和遗留问题。
3. 检索确认 ROI 栅格化与 RGB→HSV 只有一份生产实现。
4. 检索确认 GUI 不调用颜色测量函数，App Controller 不在 driver 线程遍历像素。
5. 检索确认候选不进入 AppViewSnapshot、Presentation、配置文件或检查结果。
6. 确认参数 schema 未增加 `ignore_h`，提取未修改 tolerance。
7. 不执行阶段 4 及以后工作。

**最终验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
git diff --check
git status --short
```

之后由一个新的只读 Reviewer 复核本阶段起点到当前 HEAD 的完整差异，重点检查：

- 正式规约与实现一致；
- 阈值边界和 S/V 强制比较无遗漏；
- 检查和提取确实共享同一测量实现；
- App Controller 命令顺序、阻塞边界和候选资源释放正确；
- GUI 确认只产生一次 ReplaceStageParameters；
- GUI 手工测试已由用户完成；
- 未混入轮廓或其他范围外变更。

Reviewer 发现阻塞问题时必须修正并重跑受影响门禁；无阻塞问题后提交收尾文档。

**完成标准**：阶段文件、实现、自动化测试、用户 GUI 手工测试、执行日志和最终 Reviewer 结论一致，工作区无未解释改动。

## 7. 步骤依赖和提交边界

```text
基线
  → 1 正式规约
  → 2 共享测量
  → 3 Hue 规则与推荐值
  → 4 消息和客户端边界
  → 5 App Controller 协调
  → 6 GUI 纯状态
  → 7 GUI 视图
  → 8 应用回归与用户手工门禁
  → 9 收尾与最终验收
```

每一步必须由不同的新 Worker 执行并形成独立提交。步骤 8 的 GUI 手工测试必须由监督者联系用户完成，不委托 Worker。除修复当前步骤外，不得复用 Worker 会话。

## 8. 阶段完成标准

只有同时满足以下条件，阶段 3 才能标记完成：

1. 黑、白、灰目标按固定阈值忽略 Hue，S/V 始终参与匹配；
2. 忽略 Hue 时 H 均值和差值仍完整输出；
3. 正式算子和提取对相同 Frame/ROI 产生完全相同的颜色测量；
4. 提取在独立阻塞执行环境运行，不阻塞 GUI、App Controller driver 或异步运行时工作线程；
5. 候选固定 Frame、会话、草稿版本、StageId 和 ROI，且不修改草稿或 Presentation；
6. 用户确认只通过一次 ReplaceStageParameters 修改 target，ROI 和 tolerance 不变；
7. 取消、失败、过期、模式变化和关机均按规定释放候选资源且不自动重试；
8. 推荐 tolerance 只用于新建颜色阶段初始值，提取不自动计算或覆盖 tolerance；
9. 全量格式、Clippy 和测试门禁通过；
10. 用户完成 GUI 手工测试并明确回复全部通过；
11. 最终 Reviewer 无阻塞发现；
12. 未实现阶段 4 以后或其他非目标能力。
