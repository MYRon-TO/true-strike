# 阶段 3 执行计划：算子、方案与 Inspection Core

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/03-inspection-core.md`。阶段目标是实现完整算子描述符、固定正式注册表、`color_mean_match`、不可变 Inspection Plan、任务级派生产物 Provider、可执行 DecisionRule 和同步 Inspection Core，使固定 Frame 与有效配置可以在无 Actor、无 GUI、无真实摄像头条件下确定性地产生 Pass、Fail、Failed 或 Cancelled。

本阶段不得启动独立 Worker 线程，不得实现 Inspection Actor、任务超时、取消原因或竞争裁决，不得生成 InspectionMetadata、InspectionEvent 或 InspectionPresentation，不得访问配置文件、Latest Frame Store、摄像头、GUI、AppState、系统时间或随机数，不得增加其他正式算子。

本阶段不需要 `/dev/video0`，也不包含 GUI 手工测试。若实施中出现 GUI 相关验证需求，Worker 必须停止并联系用户手工测试，不得自行用截图、自动点击或替代界面证明完成。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/FrameFormat.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/03-inspection-core.md`
- `docs/plan/v1/exec/02-config-domain-verification.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约。

## 3. 已批准决策

### 3.1 模块边界

- `src/scheme/registry.rs` 在阶段 2 只读配置契约上扩展完整 `OperatorDescriptor`、正式不可变注册表、描述符初始化校验和构建入口。现有阶段 2 配置校验接口继续可用，不复制第二套参数模式或注册表。
- `src/scheme/plan.rs` 承载不可变 `InspectionPlan`、`ExecutableStage`、构建期静态绑定和 `ExecutableDecisionRule`。
- `src/scheme/operators/` 承载正式算子实现；v1 只包含 `color_mean_match`。测试合成算子放在 `#[cfg(test)]` 支持模块或 `tests/support/`，不得进入正式注册表。
- `src/inspection/cancellation.rs` 承载单任务取消信号的触发端与只读观察端。只有后续 Inspection Actor 可以持有正式触发端；本阶段 Core、Provider 和算子只接收观察端。
- `src/inspection/operator.rs` 承载算子同步执行接口、执行上下文、`OperatorOutcome`、StageOutput 和输出契约运行期检查。
- `src/inspection/artifact.rs` 承载类型化 ArtifactKey、生产者描述符、单次 Core 调用 Provider 和成功缓存。
- `src/inspection/result.rs` 承载 `InspectionCoreOutcome`、`InspectionCoreOutput`、判定、测量、缺陷、可视化和 `InspectionError` 纯值类型。
- `src/inspection/core.rs` 只负责编排阶段、取消边界、累计输出、判定和最终输出，不构建 Plan，不读取外部状态。
- 允许为避免单文件过大将上述入口拆到同名子目录，但职责和依赖边界不得改变。

### 3.2 v1 输出值模型

- StageOutput 使用名义 `StageOutputType` 加按描述符声明顺序保存的封闭字段值；字段值复用 Bool、Int64、有限 Float64 和 String 四类精确值，不使用无类型 JSON。
- 每个 StageOutput 在提交前按 OutputContract 检查名义类型、字段唯一性、必填字段和精确值类型；违反契约直接 `panic`，不得转换为 InspectionError。
- Measurement 使用 `stage_id`、稳定字段标识、封闭数值值和单位组成。v1 单位至少封闭为 `Unitless`、`Degrees` 和 `Pixels`，满足 `color_mean_match` 的全部输出；顺序由算子输出契约和阶段顺序共同确定。
- v1 正式算子不产生缺陷或可视化图元。Defect 保留来源 StageId 的纯值边界但不为正式算子虚构缺陷语义；Visualization 使用明确 `None` 表示。不得创建 GUI 对象。
- `InspectionCoreOutput` 只包含 decision、measurements、defects 和 visualization，不包含 Frame、InspectionMetadata、时间或任务标识。

### 3.3 动态执行与不可变性

- 配置数据继续不含函数、闭包或可执行对象；程序内固定描述符可以使用函数指针或 trait object 实现构建和执行。
- `InspectionPlan` 只持有构建完成的不可变执行对象、静态绑定和可检查元数据。构建后不得依赖注册表变化或可变全局状态。
- 跨边界共享的 Plan、执行对象、StageOutput 和成功派生产物使用不可变值或 `Arc`；不得通过内部可变性绕过业务不可变约束。
- 累计阶段输出按 Plan 顺序保存，并建立只读 StageId 索引。执行接口只暴露当前阶段在构建期绑定的前序输出，不暴露任意 StageId 查询。

### 3.4 取消边界与固定余量

- CancellationSignal 采用单向、单任务、只会从未取消变为已取消的原子状态；观察端只能读取，不能设置、复位或替换。
- Core 固定在首阶段前、阶段之间、最终判定前和 Completed 构造前观察取消。
- `color_mean_match` 固定在首像素前、每行后、RGB 均值后和 StageOutput 构造前观察同一信号。
- 用户已批准 Inspection Core 取消处理余量为 **200 ms**。
- 正式注册表初始化必须验证每个正式算子的 `max_cancel_latency + 200 ms < AppConfig.inspection_cancellation_grace_period`。使用 checked Duration 运算；溢出或不满足严格小于关系直接 `panic`。
- `max_cancel_latency` 不得凭空填写。必须先在阶段 1 确认的当前目标开发环境、release 构建和最大 Frame 上执行资格验证，再将保守声明值写入正式描述符及验证记录。

### 3.5 派生产物内部表示

- ArtifactKind、ArtifactType 和影响结果的参数形成稳定、可比较、可哈希的键；键必须包含全部结果参数，Frame 不进入键。
- 对算子暴露的 `ArtifactKey<T>` 保持静态类型；Provider 内部允许使用受控类型擦除，但必须同时校验稳定 ArtifactType 和 Rust 运行期类型标识，不匹配直接 `panic`。
- 同一 ArtifactKind 只注册一个生产者；同键成功值使用不可变 `Arc<T>` 缓存。失败或取消不写缓存，下次请求可以重新调用生产者。
- Provider 只能处理 Plan 构建期已绑定并交给当前算子的键；算子不能直接查看、插入、删除或覆盖缓存。

### 3.6 Plan 与判定绑定

- 构建 Plan 前调用阶段 2 的完整配置校验；校验失败仍返回 `ConfigInvalid`。
- 完整校验成功后的参数解析、绑定、执行对象或判定构建失败属于内部契约破坏，释放临时值后直接 `panic`。
- 禁用阶段完成完整配置校验，但不产生 ExecutableStage。
- ExecutableDecisionRule 保留原始结构及可检查引用，同时把每个 StageOutputRef 静态绑定到具体可执行阶段和公开 DecisionField。
- Expression 运行期只读取绑定字段。缺少阶段、字段或类型不符直接 `panic`，不得转换为 Fail 或 ConfigInvalid。
- DecisionEvaluationFailed 仅保留给已声明的、非内部不变量破坏的判定执行故障；v1 内建表达式节点均为全函数。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：建立 Core 结果、输出值和取消观察边界

**目标**

建立不依赖 Actor、GUI 和外部状态的同步检查公共值类型及单任务取消信号。

**文件范围**

- `src/inspection/mod.rs`
- `src/inspection/result.rs`
- `src/inspection/cancellation.rs`
- `src/domain/id.rs`，仅限增加规约要求且现有标识集合缺少的强类型字段标识
- 对应单元测试

**实现要求**

1. 实现 `InspectionCoreOutcome::{Completed, Failed, Cancelled}`、`InspectionCoreOutput` 和 `InspectionDecision::{Pass, Fail}`。
2. 实现 `InspectionError::{OperatorExecutionFailed, DecisionEvaluationFailed}`；Operator 错误必须携带来源 StageId、OperatorId、稳定 code 和非分支 diagnostic。
3. 实现 StageOutput 值、Measurement、Defect 和 Visualization 的阶段 3 公共纯值类型，遵守第 3.2 节边界。
4. 浮点输出只能通过有限值构造边界形成；不得在输出中保存 NaN 或无穷。
5. Measurement、Defect 和非空可视化数据都必须能关联来源 StageId；当前正式可视化仅允许明确 `None`。
6. 实现单任务取消触发端与只读观察端；克隆观察端只能增加独立共享持有者，不得获得写能力。
7. 信号设置必须幂等且不可复位；不得包含取消原因、截止时间、时钟或任务标识。
8. 测试覆盖 Pass/Fail/Failed/Cancelled 可区分性、有限值、输出稳定顺序、观察端只读行为、设置传播和重复设置。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::result
cargo test --lib inspection::cancellation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 四类终止/业务结果没有混用；
- 公共输出不携带元数据、Frame 或外部能力；
- Core 和算子只能观察取消信号。

### 步骤 2：扩展完整 OperatorDescriptor 与不可变注册表

**目标**

在阶段 2 配置契约上建立完整、自校验、发布后不可变的描述符和注册表边界。

**文件范围**

- `src/scheme/registry.rs`
- `src/inspection/operator.rs`
- `src/scheme.rs`
- `src/inspection/mod.rs`
- 对应单元测试及仅测试使用的合成描述符

**实现要求**

1. 保留阶段 2 `ParameterSchema`、`ParameterContract` 和 `OperatorConfigRegistry` 语义，扩展完整参数、输入、输出、构建、执行和取消契约，不复制相互漂移的配置描述符。
2. 输入契约声明 Frame 访问、前序输出绑定和派生产物需求；输出契约声明名义 StageOutput、字段、DecisionField、测量、缺陷和可视化。
3. 执行接口只接收显式 Frame 借用、类型化执行对象、已绑定前序输出、受限 Provider 和取消观察端。
4. 注册表初始化验证 OperatorId 唯一、StageOutputType 与字段标识有效、字段唯一、DecisionField 映射存在且类型一致、错误码命名空间正确、前序输出和派生产物静态类型可解析、构建/执行/取消契约完整。
5. 参数错误必须位于 `operator.<operator_id>.parameter.*`，执行错误必须位于 `operator.<operator_id>.execution.*`，Artifact 错误必须位于 `artifact.<artifact_kind>.execution.*`。
6. 注册表初始化验证取消延迟与 200 ms Core 余量的严格关系；本步骤使用测试描述符的显式延迟，不填写正式颜色算子结果。
7. 注册表发布后只提供确定性只读查询；不得提供注册、替换或删除 API。
8. 运行期 StageOutput 提交前按 OutputContract 验证；类型、字段或顺序不符直接 panic。
9. 测试覆盖每类初始化不变量、重复 ID、错误命名空间、错误映射、取消边界恰好相等时拒绝，以及合法注册表的不可变查询。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::registry
cargo test --lib inspection::operator
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 描述符结构完整且自校验；
- 阶段 2 配置校验继续使用同一契约；
- 正式注册表尚未在无资格数据时伪造颜色算子取消上界。

### 步骤 3：实现 `color_mean_match` 参数契约和不可变构建器

**目标**

实现颜色算子的完整参数模式、稳定首错、类型化参数和不可变执行对象构建。

**文件范围**

- `src/scheme/operators/mod.rs`
- `src/scheme/operators/color_mean_match.rs`
- `src/scheme/registry.rs`，仅限接入描述符所需的小幅调整
- `src/scheme.rs`
- 对应单元测试

**实现要求**

1. 实现 roi、target、tolerance 的全部必填 Float64 字段和类型化不可变参数。
2. Object 字段按规约声明顺序校验；缺失、未知、类型、有限性、单字段范围和跨字段关系按固定顺序遇首错停止。
3. 返回 `ColorMeanMatch.md` 列出的每一个具体稳定参数错误码和精确 ParameterPath，不得降级为 `parameters.invalid` 或通用 `out_of_range`。
4. ROI 依次检查原点、尺寸、边界和 Float64 加法可表示性；不裁剪、不修正、不规范化。
5. 完整参数校验成功后解析为类型化参数。此后解析或构建失败直接 panic，不返回 ConfigInvalid。
6. 构建的执行对象不读取 Frame、像素、时间、GUI、文件或注册表可变状态。
7. 描述符声明 Frame Required、无前序输出、无派生产物、完整输出字段、七个 DecisionField、十项稳定测量、空缺陷和无可视化。
8. 本步骤可以构造待资格化描述符，但不得将未测量的 `max_cancel_latency` 发布为正式注册表结论。
9. 表格测试覆盖所有稳定参数错误码、精确位置、首错顺序、边界有效值和正尺寸加法消失。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::operators::color_mean_match::parameters
cargo test --lib scheme::validation
cargo clippy --all-targets --all-features -- -D warnings
```

如果实际测试模块名称不同，Worker 必须报告等价命令和原因。

**完成条件**

- 有效参数可形成不依赖注册表变化的执行对象；
- 所有无效参数使用规约指定错误码和位置；
- 阶段 2 文档示例仍可完整校验。

### 步骤 4：实现 `color_mean_match` 确定性算法和算子内取消

**目标**

对规范 RGB8 Frame 实现完整、确定、可协作取消的颜色均值匹配算法。

**文件范围**

- `src/scheme/operators/color_mean_match.rs`
- `src/inspection/operator.rs`，仅限算法执行接口必要调整
- 对应单元测试

**实现要求**

1. 使用 Float64 floor/ceil 规则映射归一化 ROI 为半开像素区域；尺寸、乘法、像素数、索引和累加均使用 checked 运算或已验证上界。
2. 按 y 递增、同一行 x 递增顺序使用整数累加 R、G、B；先求归一化 RGB 算术均值，再转换 HSV。
3. HSV 严格使用规约分支顺序和 `mod6` 语义；不得调用可能改变分支或颜色语义的图像库转换。
4. Hue 使用圆周最短距离；H、S、V 分别使用包含边界比较；低饱和度仍比较 Hue。
5. 成功输出全部字段和十项稳定顺序测量；每项关联当前 StageId，单位分别正确；matched=false 仍为 Completed。
6. 不产生 Defect，不产生可视化图元，不分配与 ROI 面积成比例的临时图像。
7. 在首像素前、每行后、RGB 均值后和 StageOutput 构造前观察取消；观察到取消返回 Cancelled 且不提交任何部分输出。
8. 有效参数与规范 Frame 导致空 ROI、越界、溢出、非有限或字段契约不符时直接 panic。
9. 表格测试覆盖黑、白、红、绿、蓝、灰、Hue 0/360、低饱和度、容差相等边界、四边 ROI、整图、最小区域、非整数 floor/ceil、输出范围、类型、测量顺序和取消检查点。
10. 测试证明相同 Frame、参数和取消观察序列得到相同结果。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::operators::color_mean_match::execution
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 算法逐项符合 `ColorMeanMatch.md`；
- 业务不匹配没有变成执行错误；
- 取消不发布部分 StageOutput 或测量。

### 步骤 5：执行取消资格验证并发布唯一正式注册表

**目标**

在目标开发环境取得最大输入取消响应证据，固定正式描述符上界，并发布只含 `color_mean_match` 的注册表。

**文件范围**

- `examples/color_mean_match_qualification.rs` 或等价独立资格工具
- `src/scheme/operators/color_mean_match.rs`
- `src/scheme/registry.rs`
- `src/config.rs`，仅限暴露 200 ms Core 余量或校验关系所需的固定配置
- `docs/plan/v1/exec/03-inspection-core-verification.md`，仅创建并记录本步骤实际资格数据
- 对应自动化测试

**实现要求**

1. 资格工具使用 `MAX_FRAME_WIDTH × MAX_FRAME_HEIGHT` 的规范 Frame、覆盖整图 ROI 和 release 构建，不访问摄像头或 GUI。
2. 分别测量取消在首像素前、首行处理中、最大一行检查点间窗口、RGB 均值后及 StageOutput 前被观察到并返回的延迟；使用足够重复次数并记录机器、构建模式、样本数和最大观测值。
3. 测量代码不得通过不稳定断言进入普通单元测试；普通测试只验证工具输入、检查点和描述符关系。
4. 根据固定工作上界与实测最大值选择保守 `max_cancel_latency`。声明值必须高于全部实测值并保留明确安全余量；不得为追求漂亮数字篡改样本。
5. 正式注册表初始化验证 `max_cancel_latency + 200 ms < 10 s`，并只注册 `color_mean_match`。
6. 资格数据不满足关系时不得放宽规约、减少检查点或隐瞒结果；停止并联系主智能体。
7. 验证记录此时只陈述实际完成的资格步骤，其余阶段条目保持未验证，不得预写通过。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::registry
cargo test --lib scheme::operators::color_mean_match
cargo build --release -p true-strike-tools --features color-qualification --bin color-qualification
cargo run --release -p true-strike-tools --features color-qualification --bin color-qualification
cargo clippy --all-targets --all-features -- -D warnings
```

若采用等价工具名称，Worker 必须报告替代命令。资格工具必须在当前目标开发环境实际运行，不能只编译。

**完成条件**

- 正式描述符具有可追溯的取消资格数据；
- 取消延迟加 200 ms Core 余量严格小于取消宽限期；
- 正式注册表只包含唯一 `color_mean_match`。

### 步骤 6：构建不可变 Inspection Plan 和可执行 DecisionRule

**目标**

从完整有效配置全有或全无地构建可检查、不可变的执行方案和静态绑定判定规则。

**文件范围**

- `src/scheme/plan.rs`
- `src/scheme.rs`
- `src/scheme/registry.rs`，仅限 Plan 构建所需入口
- `src/scheme/expression.rs`，仅限复用静态检查结果所需调整
- 对应单元测试及合成算子

**实现要求**

1. Plan 构建入口先调用完整配置校验，再按配置顺序解析和构建启用阶段。
2. 禁用阶段仍由完整校验覆盖，但不构建、不进入 executable_stages、不产生输出，也不能成为绑定目标。
3. 每个 ExecutableStage 保留 StageId、OperatorId、名义输出类型、不可变执行对象、已绑定前序输出和已绑定 ArtifactKey。
4. 前序输出只能绑定更早启用阶段，类型必须完全一致；执行对象不能任意查询其他 StageId。
5. ExecutableDecisionRule 支持 AlwaysPass、AlwaysFail 和 Expression；保留原 AST 可检查结构并将引用静态绑定到具体阶段及公开字段。
6. Plan 包含 scheme_id、revision、按配置顺序排列的 executable_stages 和显式 decision_rule；空执行方案合法。
7. 构建使用临时局部值，只有全部阶段与判定成功后才返回 Plan；任何内部构建失败释放临时值后 panic。
8. Plan 对外只提供不可变读取；不得提供阶段替换、追加、参数修改或重新绑定 API。
9. 测试覆盖空执行方案、禁用阶段、多阶段顺序、前序绑定、判定引用、原始结构可检查性、部分构建不发布，以及构建后注册表生命周期不影响 Plan。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::plan
cargo test --lib scheme::validation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 有效配置只能得到完整 Plan；
- 空执行方案仍保留显式判定规则；
- Plan 发布后不依赖配置、注册表或外部可变状态。

### 步骤 7：实现任务级类型化派生产物 Provider

**目标**

实现仅存在于单次 Core 调用、按需计算、只缓存成功不可变结果的派生产物基础设施。

**文件范围**

- `src/inspection/artifact.rs`
- `src/inspection/operator.rs`，仅限 Provider 执行接口接入
- `src/scheme/registry.rs`，仅限 Artifact 描述符初始化校验
- 对应单元测试和合成生产者/消费者

**实现要求**

1. 实现稳定 ArtifactKind、ArtifactType、类型化 ArtifactKey 和 `DerivedArtifactOutcome::{Completed, Failed, Cancelled}`。
2. 键包含 ArtifactKind 和全部结果参数；相等与哈希不得依赖对象地址或调用顺序。
3. Provider 由固定 Frame、生产者注册信息、取消观察端和空缓存创建，只在一次 Core 调用中存活。
4. 首次请求缓存未命中时调用唯一生产者；成功后发布 `Arc<T>`，同键后续请求取得共享引用且不重复计算。
5. Failed 或 Cancelled 不发布部分值、不缓存失败项；后续同键请求可再次调用生产者。
6. 请求键必须属于当前 ExecutableStage 的构建期绑定集合；未声明键、ArtifactType 不匹配或 Rust 类型不匹配直接 panic。
7. 生产错误按请求算子已声明的包装错误映射为当前阶段 OperatorExecutionFailed，保留 ArtifactKind 和原因 code 的诊断上下文。
8. Provider drop 后缓存释放，不得进入全局、Plan、Actor 或跨任务存储。
9. 合成测试覆盖同键成功只计算一次、不同参数不同键、共享不可变值、失败后重试、取消后重试、未声明请求拒绝、类型错配 panic 和 Provider 释放后不保留 Frame 借用。
10. `color_mean_match` 不得为使用该基础设施而添加派生产物需求。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::artifact
cargo test --lib inspection::operator
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 同键在单次检查中至多成功计算一次；
- 失败和取消不污染缓存；
- 缓存不跨 Core 调用或 Frame 共享。

### 步骤 8：实现同步 Inspection Core、累计上下文和判定求值

**目标**

完成按 Plan 线性执行、短路、取消和最终判定的同步检查核心。

**文件范围**

- `src/inspection/core.rs`
- `src/inspection/result.rs`，仅限 Core 汇总所需调整
- `src/inspection/operator.rs`，仅限累计输出只读访问接入
- `src/scheme/plan.rs`，仅限执行期只读接口调整
- 对应单元测试和合成算子

**实现要求**

1. 实现 `inspect(frame, plan, cancellation) -> InspectionCoreOutcome`，只使用三个显式输入和当前调用内部上下文。
2. 首阶段前观察取消；每个阶段成功后先提交恰好一个不可变 StageOutput，再在下一阶段前观察取消。
3. 阶段 Failed 包装为含当前 StageId、OperatorId 和稳定 code 的 OperatorExecutionFailed，并立即短路；Cancelled 立即短路。
4. Failed 或 Cancelled 阶段不得提交本阶段输出、测量、缺陷、可视化或部分派生产物；后续阶段和判定不得执行。
5. 已提交输出不得修改或覆盖；重复 StageId、输出类型或字段契约不符直接 panic。
6. 全部阶段成功后，在判定前观察取消。AlwaysPass/AlwaysFail 直接产生对应正常判定。
7. Expression 按 AST 执行：Compare 先左后右；And/Or 按配置顺序短路；Bool/Int64 精确比较；有限 Float64 使用 IEEE 数值比较且正负零相等；String 按 Unicode 标量序列精确区分大小写比较。
8. Expression 只读取构建期绑定的公开 DecisionField；缺少输出、字段或类型不符直接 panic。
9. 判定完成后，在构造 Completed 前再次观察取消；观察到取消释放累计上下文和 Provider 并返回 Cancelled。
10. Completed 按可执行阶段顺序稳定汇总测量、缺陷和可视化；空执行方案仍执行显式规则。
11. Core 不读取时间、不管理截止、不决定取消原因，不访问文件、GUI、摄像头、Store、AppState 或消息通道。
12. 合成测试覆盖多阶段顺序、累计绑定、Failed/Cancelled 短路、全部 Core 取消边界、表达式引用与短路顺序、运行期不变量 panic、相同输入和取消观察序列确定性。

**验证**

```bash
cargo fmt --check
cargo test --lib inspection::core
cargo test --lib scheme::plan
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 固定 Frame 与 Plan 可以同步得到 Pass、Fail、Failed 或 Cancelled；
- 阶段组合遵守成功继续、失败或取消短路；
- Core 没有外部业务副作用。

### 步骤 9：阶段集成验收与证据整理

**目标**

以跨模块测试证明阶段 3 完整交付，并执行项目级质量门禁。

**文件范围**

- `tests/inspection_core.rs` 或等价阶段集成测试
- `tests/support/` 和固定内存样例
- `docs/plan/v1/exec/03-inspection-core-verification.md`
- 仅限修复阶段 3 集成问题所需的源码文件

**实现要求**

1. 使用文档示例配置和固定 RGB Frame 完成：严格解码、完整校验、Plan 构建、Core 执行和结果断言。
2. 建立 Pass、Fail、Failed、Cancelled 四类端到端样例，证明业务 Fail 不等于执行 Failed。
3. 建立空执行方案 + AlwaysPass/AlwaysFail、禁用阶段、Expression、多阶段顺序、失败/取消短路和确定性样例。
4. 汇总颜色算子参数错误码、ROI/HSV 边界、测量顺序、派生产物缓存、取消检查点、Plan 全有或全无和副作用隔离证据。
5. 验证正式注册表只包含 `color_mean_match`，并引用步骤 5 的实际取消资格数据和 200 ms Core 余量关系。
6. 使用 drop 观察或等价确定性替身证明 Core 返回后不保留 Frame、执行上下文或 Provider 缓存借用。
7. 确认测试执行接口无法取得文件、GUI、摄像头、Latest Frame Store、AppState、时间或消息发送能力。
8. 验证记录逐项对应 `03-inspection-core.md` 的实施范围、测试要求、交付物和完成标准；未执行项不得写成通过。
9. 不修改核心规约、阶段计划原文或阶段 2 验证记录。
10. 本步骤不运行 GUI。若发现必须通过 GUI 才能验证的行为，停止并联系用户手工测试。

**验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因，不得伪造 Nix 结果。步骤 5 的 release 资格工具结果必须单独保留，普通 debug 测试不得冒充取消资格数据。

**完成条件**

- 阶段 3 自动化验收矩阵完整；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录只陈述实际证据；
- 无 Actor、Worker 线程、GUI、真实摄像头或文件系统副作用实现。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读计划中该步骤要求和列出的相关规约。除非步骤明确允许，不得修改 `Cargo.toml`、`Cargo.lock`、核心规约、其他阶段计划或既有验证记录。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约要求与本计划已批准决策冲突；
- 现有阶段 2 注册表无法扩展而必须建立第二套参数模式或配置校验；
- 需要定义规约未列出的默认值、隐式转换、错误恢复或状态变化；
- 需要新增正式算子、脚本、图像库颜色转换或不稳定并行归并；
- 类型化 Artifact Provider 无法在不暴露未声明键的情况下实现；
- 完整校验成功后仍出现可恢复构建错误的设计需求；
- `color_mean_match` 取消资格数据不满足声明值加 200 ms 严格小于取消宽限期；
- 需要访问 GUI、摄像头、配置文件、Latest Frame Store、AppState、时间、随机数或应用消息；
- GUI 相关验证成为必要条件；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差和关键公共类型。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: define inspection core outcomes and cancellation signal`
2. `feat: add validated operator descriptors and registry`
3. `feat: build typed color mean match parameters`
4. `feat: execute deterministic color mean matching`
5. `test: qualify color operator cancellation latency`
6. `feat: build immutable inspection plans`
7. `feat: cache typed inspection artifacts per task`
8. `feat: execute synchronous inspection core plans`
9. `test: verify stage-three inspection core`

## 7. 最终验收

必须同时满足：

- `InspectionCoreOutcome` 明确区分 Completed、Failed 和 Cancelled，Completed 内明确区分 Pass 与 Fail；
- StageOutput、测量、缺陷和可视化均为纯值，来源 StageId 和稳定顺序符合规约；
- 完整 OperatorDescriptor 和正式不可变注册表已实现，正式注册表只包含 `color_mean_match`；
- 描述符初始化验证 ID、字段、类型映射、错误码、静态输入、构建、执行和取消契约；
- `color_mean_match` 全部参数错误码、ROI floor/ceil、RGB 累加、HSV 分支、Hue 环绕、包含边界和测量顺序均有测试；
- 最大 Frame 的取消资格数据来自目标开发环境 release 实测，正式 `max_cancel_latency + 200 ms < 10 s`；
- Inspection Plan 从完整有效配置全有或全无构建，发布后不可变且不依赖注册表变化；
- 禁用阶段完整校验但不构建、不执行、不输出且不得被引用；
- 空执行方案仍执行显式 AlwaysPass 或 AlwaysFail，不存在默认 Pass；
- 前序输出和 DecisionField 均在构建期静态绑定，运行期不能任意查询 StageId；
- Provider 首次请求惰性计算，同键至多成功计算一次，失败和取消不缓存，不跨 Core 调用共享；
- Core 按 Plan 线性执行，阶段成功恰好提交一个输出，Failed 和 Cancelled 立即短路且不留下部分输出；
- Expression 保持左后右、配置顺序短路、精确类型和精确值语义；
- Core 与颜色算子覆盖全部规定取消检查点，不读取时间或取消原因；
- 同一显式输入和取消观察序列产生相同结果；
- Core、算子和测试接口不具备文件、GUI、摄像头、Store、AppState 或应用消息能力；
- 未实现 Worker 线程、Inspection Actor、任务超时、竞争裁决、InspectionMetadata、InspectionEvent 或其他正式算子；
- 阶段无需 GUI 测试；若实施中出现 GUI 验证需求，已停止并联系用户手工测试；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
