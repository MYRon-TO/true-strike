# 阶段 2 执行计划：领域模型与配置系统

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/02-config-domain.md`。阶段目标是实现不依赖 GUI、Actor、文件系统和真实摄像头的领域基础类型与 v1 配置系统，使配置能够严格解码、形成完整内存模型、执行确定性校验、应用单个草稿修改并稳定序列化。

本阶段不得构建可执行 Inspection Plan，不得实现 `color_mean_match`，不得访问真实配置文件或执行原子替换，不得提交 AppState、`draft_version` 或 `revision` 状态变化，不得实现摄像头采集或 GUI 表单。

阶段 2 不需要 `/dev/video0`，也没有 GUI 手工测试。若实施中出现 GUI 相关验证需求，必须停止并联系用户手工测试，不得由 Worker 擅自替代。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Contract/FrameFormat.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/02-config-domain.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约。

## 3. 已批准决策

### 3.1 标识类型

- `ModeSessionId`、`InspectionId`、`FrameId` 和 `CommandSeq` 保持阶段 1 的运行期非零 `u64` 顺序标识及独立生成器。
- 新增配置文本标识：`SchemeId`、`StageId`、`OperatorId`、`DecisionFieldId`、参数字段标识及表达式引用字段标识。
- 上述配置文本标识统一匹配 `[a-z][a-z0-9_]{0,63}`。构造器集中执行词法检查，调用点不得散落正则或重复字符判断。
- 文本标识保留原始字符串，不裁剪、不折叠大小写、不执行 Unicode 规范化。
- 标识类型按语义分离，即使词法相同也不得互换。

### 3.2 模块边界

- `src/config.rs` 继续只承载应用级固定部署配置，不混入方案文件模型。
- `src/domain/frame.rs` 承载规范 `Rgb8Image` 和 `Frame`。
- `src/scheme.rs` 作为 Scheme Manager 领域能力模块入口，子模块放在 `src/scheme/`：
  - `model.rs`：配置、参数值、DecisionRule 和 Expression AST；
  - `error.rs`：配置阶段、结构化位置、稳定错误和 `AppCommandError` 配置相关变体；
  - `codec.rs`：严格 JSON 解码与稳定序列化；
  - `expression.rs`：表达式结构与静态类型检查；
  - `registry.rs`：阶段 2 所需的只读算子配置契约和测试注册表边界；
  - `validation.rs`：完整配置校验；
  - `mutation.rs`：`DraftMutation` 候选值逻辑。
- 允许根据 Rust 可见性和循环依赖调整文件拆分，但不得把固定应用配置、GUI、Actor、文件 I/O 或算子执行混入方案领域模块。

### 3.3 参数值与严格 JSON

- `ParameterValue` 使用封闭枚举保留 Null、Bool、Int64、Float64、String、Array 和 Object。
- Object 使用有序字段序列表示，不使用会静默覆盖重复键或隐式重排字段的普通映射作为解码中间结果。
- 解码器必须在所有 Object 层级检测重复字段，包括参数 Object、Expression 节点和外围结构。
- 字节入口先显式拒绝 UTF-8 BOM 和无效 UTF-8，再执行严格 JSON 解码。
- 数值类别按词法确定：无小数和指数为整数；含小数或指数为浮点。超出 `i64`、`u64` 或有限 `f64` 表示范围时在 Decode 阶段失败，不执行隐式转换。
- Decode 只形成完整内存配置；标识词法、名称、revision 领域范围、算子、参数、表达式结构上限和引用有效性由后续校验处理。

### 3.4 算子配置契约边界

阶段 2 只实现配置校验所需的只读契约，不实现正式算子或可执行描述符。该边界至少提供：

- 按 `OperatorId` 确定性查询；
- 封闭 `ParameterSchema` 及声明顺序；
- 参数自身校验及稳定参数错误位置、错误码；
- 参数中的 StageOutputReference 声明、目标输出名义类型和字段类型；
- 算子的 StageOutput 名义类型；
- 可供 DecisionRule 使用的公开判定字段及 `ExpressionType`。

测试使用内存注册表。阶段 3 在此边界上接入正式描述符，不得要求阶段 2 构建或执行算子。

### 3.5 校验和序列化

- 完整配置校验严格按规约顺序执行并遇首错停止。
- 表达式检查分别支持：不依赖引用环境的字段级检查，以及使用显式类型环境的完整检查。字段级检查不得猜测 StageOutputRef 类型。
- 稳定序列化 API 接收配置和算子配置注册表，使用 ParameterSchema 声明顺序输出参数 Object。
- 稳定序列化只接受能够通过完整配置校验的配置；失败归入 `ConfigSavePhase::Serialize` 所需的结构化错误数据，不执行文件写入。
- Float64 使用可往返的最短有限十进制表示，并保证输出仍含小数部分或指数；整数数值至少输出 `.0`。
- 序列化输出固定为两个空格缩进、LF 和一个末尾换行；非 ASCII Unicode 不做非必要转义。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须先运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：补齐领域标识和 UTC 时间边界

**目标**

建立运行期标识与配置文本标识的清晰类型边界，并复核已有 UTC 时间实现满足阶段 2 要求。

**文件范围**

- `src/domain/id.rs`
- `src/domain/time.rs`
- `src/domain/mod.rs`
- 对应单元测试

**实现要求**

1. 保持阶段 1 四类运行期标识生成器的唯一、不复用和耗尽 panic 行为。
2. 为配置文本标识建立独立强类型构造器，统一执行第 3.1 节词法规则。
3. 提供稳定比较、哈希和只读字符串访问；不得公开可绕过校验的公共构造入口。
4. `UtcTimestamp` 继续拒绝 `nanosecond >= 1_000_000_000`。
5. 不给 `UtcTimestamp` 增加超时、竞争排序或单调时钟转换 API。
6. 测试覆盖最短、最长、非法首字符、非法字符、超长、类型不可混用的可观察行为，以及既有运行期标识独立性和耗尽行为。

**验证**

```bash
cargo fmt --check
cargo test --lib domain::id
cargo test --lib domain::time
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 配置标识只能通过统一词法构造器形成；
- 运行期数值标识和配置文本标识职责分离；
- UTC 时间未获得任何超时排序能力。

### 步骤 2：实现不可变规范 Frame

**目标**

实现由类型自身保证紧凑 RGB8 布局的不可变图像和 Frame。

**文件范围**

- `src/domain/frame.rs`
- `src/domain/mod.rs`
- `src/config.rs`，仅限复用已验证帧尺寸上限所需的最小公开调整
- 对应单元测试

**实现要求**

1. `Rgb8Image` 构造时检查宽高非零、不超过固定上限，且字节长度严格等于 `width × height × 3`。
2. 所有像素数、字节长度和坐标偏移使用 checked 运算，并安全转换到平台索引类型。
3. 图像在构造后只暴露宽高、只读像素切片和有界像素读取；不得暴露可变字节入口。
4. 像素读取遵守左上原点、行优先、RGB 交错、无填充布局。
5. `Frame` 只包含 `FrameId`、合法 `UtcTimestamp` 和 `Rgb8Image`，不得加入运行期格式标识或 SDK 缓冲区类型。
6. 测试覆盖零尺寸、超上限、长度不符、checked 算术辅助边界、越界坐标、RGB 通道顺序和共享后无可变入口。

**验证**

```bash
cargo fmt --check
cargo test --lib domain::frame
cargo test --lib config::
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 任意已构造 `Rgb8Image` 都满足规范布局；
- Frame 与 nokhwa、GUI 和摄像头代码无依赖；
- 测试不访问 `/dev/video0`。

### 步骤 3：建立配置模型、表达式 AST 和错误位置类型

**目标**

建立完整、封闭且不含执行能力的 v1 内存模型和结构化错误接口。

**文件范围**

- `src/scheme.rs`
- `src/scheme/model.rs`
- `src/scheme/error.rs`
- 必要的 `src/lib.rs` 导出调整
- 对应单元测试

**实现要求**

1. 实现 `InspectionSchemeConfig`、`StageConfig`、`DecisionRule`、`ParameterValue`、`ExpressionValue`、`Expression`、`ComparisonOperator` 和 `ExpressionType`。
2. 数组和 Object 保持输入顺序；模型不得包含函数指针、闭包、脚本或可执行算子对象。
3. Float64 值只允许通过能保证有限值的构造边界形成；字符串长度等领域限制留给校验器，不在 Decode 时误分类。
4. 实现 `ConfigLoadPhase`、`ConfigSavePhase`、`ConfigLocation`、`StageLocation`、`ParameterPath`、`DecisionRuleLocation`、`ExpressionPath` 及全部封闭路径段。
5. 实现 `AppCommandError` 中 `ConfigLoadFailed`、`ConfigInvalid` 和 `ConfigSaveFailed` 的结构化部分；稳定 `code` 与 `diagnostic` 分离。
6. 位置索引使用可表达规约 `u64` 的类型，并在内部从容器索引转换时检查。
7. 测试断言模型顺序、变体封闭性、路径组合和错误字段，不只匹配格式化文本。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::model
cargo test --lib scheme::error
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- v1 配置和表达式可完整表示；
- GUI 后续可直接按位置变体定位，无需解析诊断字符串；
- 模型不携带任何执行或外部资源能力。

### 步骤 4：实现严格 JSON 解码

**目标**

从字节严格形成完整 `InspectionSchemeConfig`，并稳定区分 Decode 错误与后续 ConfigInvalid。

**文件范围**

- `src/scheme/codec.rs`
- `src/scheme.rs`
- `tests/fixtures/config/` 下的解码样例
- 对应单元测试或集成测试
- `Cargo.toml`、`Cargo.lock`，仅当严格解码确需最小依赖或 serde_json feature 调整

**实现要求**

1. 提供纯字节解码入口，不打开文件。
2. 显式拒绝 BOM、无效 UTF-8、非严格 JSON、顶层非 Object、重复字段、外围未知字段、缺失字段和类型错误。
3. 只接受整数词法 `format_version = 1`；未知版本不迁移、不降级。
4. DecisionRule、Expression 节点、显式 literal type 和比较操作符使用封闭判别值，拒绝未知 kind、operator 和多余字段。
5. 在所有 Object 层级检测重复字段，参数 Object 不得被映射静默覆盖。
6. 参数外围解码保留 Null；Null 的拒绝留给参数校验。
7. 严格区分 Int64、Float64 和 revision 词法及表示范围；不得把 `1` 解码为 Float64 或把 `1.0` 解码为 Int64。
8. 标识词法、`revision = 0`、名称、表达式结构上限和引用错误不得在 Decode 阶段拒绝。
9. Decode 错误产生 `ConfigLoadPhase::Decode` 所需数据，诊断可包含 JSON 行列但不得成为分支接口。
10. 测试覆盖文档示例、字段顺序变化、BOM、UTF-8、注释、尾逗号、各层重复字段、未知字段、缺失字段、未知变体、数值词法和范围。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::codec::decode
cargo test --test config_codec --no-fail-fast
cargo clippy --all-targets --all-features -- -D warnings
```

如果测试目标尚未单独建立，可使用实际创建的等价测试目标名称，但必须在 Worker 报告中说明。

**完成条件**

- 文档示例可形成完整内存模型；
- 所有结构解码错误稳定归入 Decode；
- 所有已形成模型后的领域错误留给后续校验。

### 步骤 5：实现表达式结构和静态类型检查

**目标**

实现确定性的表达式字段级与完整静态检查，并产生精确 `ExpressionPath`。

**文件范围**

- `src/scheme/expression.rs`
- `src/scheme/error.rs`，仅限补充已计划的稳定错误码表示
- 对应单元测试

**实现要求**

1. 检查 Float64 有限性和字符串最多 256 个 Unicode 标量值。
2. 检查最大深度 64、节点总数 1024、And/Or 操作数 2～64；根深度按 1 计算。
3. 实现 Literal、StageOutputRef、Not、And、Or、Eq、Ne、Lt、Le、Gt、Ge 的类型规则。
4. 禁止隐式转换、Bool/String 顺序比较和完整检查中的非 Bool 根节点。
5. 定义显式引用类型环境接口，根据 `(StageId, DecisionFieldId)` 返回 `ExpressionType` 或结构化引用错误。
6. 字段级检查对不依赖引用类型即可判定的错误立即拒绝；依赖 StageOutputRef 实际类型的关系返回“待完整环境解析”，不得猜测。
7. 采用固定深度优先、从左到右顺序，首错路径精确追加 Operand、OperandAt、Left、Right、Operator、LiteralType、LiteralValue、ReferenceStageId 或 ReferenceFieldId。
8. 测试覆盖四种类型、全部操作符、边界深度/节点数/arity、Unicode 标量长度、引用缺失、类型不匹配、根类型及稳定首错。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::expression
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 同一 AST 和类型环境始终产生同一首错、位置和 code；
- 字段级检查和完整检查边界明确；
- 所有类型检查均无运行期值读取或外部副作用。

### 步骤 6：实现算子配置契约和完整配置校验

**目标**

通过内存注册表接口完成参数、阶段引用和 DecisionRule 的确定性完整校验。

**文件范围**

- `src/scheme/registry.rs`
- `src/scheme/validation.rs`
- `src/scheme/error.rs`，仅限完整校验错误码补充
- 测试注册表与对应单元测试

**实现要求**

1. 实现第 3.4 节最小只读算子配置契约和封闭 `ParameterSchema`；不得实现执行、构建、取消或算法逻辑。
2. 参数模式覆盖 Bool、Int64、Float64、String、Enum、Object、Array 和 StageOutputReference；不接受 Null、不补默认值、不隐式转换。
3. Object 按模式字段声明顺序、Array 按索引、跨字段规则按声明顺序校验，遇首错停止。
4. 参数错误使用具体 `operator.<operator_id>.parameter.<code>`；仅测试契约未提供具体描述时才使用 `parameters.invalid` 兜底。
5. 完整配置严格按以下顺序校验：scheme_id、revision、name、stages 字段值；StageId 唯一性；OperatorId 注册；各阶段参数；启用阶段引用；DecisionRule。
6. 名称检查 1～128 个 Unicode 标量值、禁止控制字符和首尾空白；不裁剪、不规范化。`revision` 必须至少为 1。
7. 禁用阶段参与标识、注册和参数校验，也参与 StageId 唯一性，但不得被启用阶段或 DecisionRule 引用。
8. 启用阶段的参数引用只能指向更早启用阶段，且名义输出类型和字段类型必须匹配；不自动重排。
9. DecisionRule 可引用任意位置的启用阶段，但字段必须公开且类型匹配；AlwaysPass、AlwaysFail、无配置阶段和无启用阶段均按规约处理。
10. 所有错误携带候选配置的零基 Stage index 和精确 ParameterPath、ExpressionPath 或最近父位置。
11. 测试覆盖名称、revision、文本标识、重复阶段、未知算子、Null/类型/范围/未知参数字段、禁用阶段、缺失/前向引用、输出类型不匹配、DecisionRule 引用和确定性首错。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::registry
cargo test --lib scheme::validation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 测试注册表足以验证阶段 2 全部配置规则；
- 未注册算子和参数错误不会混入 Decode；
- 完整校验无执行、摄像头、GUI、Actor 或文件系统依赖。

### 步骤 7：实现 DraftMutation 候选值逻辑

**目标**

实现单个 mutation 的全有或全无纯逻辑，不维护编辑会话状态。

**文件范围**

- `src/scheme/mutation.rs`
- `src/scheme/model.rs`，仅限加入封闭 `DraftMutation`
- 对应单元测试

**实现要求**

1. 实现 SetName、InsertStage、RemoveStage、MoveStage、SetStageEnabled、ReplaceStageDefinition、ReplaceStageParameters 和 SetDecisionRule 全部变体。
2. 每次基于原配置形成候选值；失败返回结构化 `ConfigInvalid`，原值保持不变。
3. 严格执行规约字段级校验：目标和锚点、名称、新 StageId 唯一性、算子注册、参数自身和不依赖引用环境的表达式错误。
4. `before_stage_id = None` 表示追加；MoveStage 锚点不得是目标自身。
5. 普通 mutation 不得改变 `scheme_id` 或 `revision`；移动、启用、定义替换和参数替换不得改变目标 StageId。
6. 字段级成功允许产生悬空、前向、禁用阶段引用和依赖引用环境的类型不匹配；完整校验必须随后能够拒绝。
7. 本模块不持有或递增 `draft_version`，不递增 revision，不提交 AppState。
8. 每个变体至少覆盖成功、目标或锚点不存在和边界失败；额外覆盖失败原值不变、StageId 保持和字段级成功但完整校验失败。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::mutation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 所有 mutation 只返回完整候选值或结构化错误；
- 原配置在任何失败路径上保持逻辑不变；
- 字段级校验没有错误扩大为完整配置校验。

### 步骤 8：实现稳定序列化和 codec 往返测试

**目标**

按固定字段顺序和数值类别生成逐字节稳定的 v1 JSON。

**文件范围**

- `src/scheme/codec.rs`
- `src/scheme/validation.rs`，仅限复用完整校验入口
- `tests/fixtures/config/` 下的规范输出样例
- 对应单元测试或集成测试
- `Cargo.toml`、`Cargo.lock`，仅当最短浮点格式确需最小依赖

**实现要求**

1. 序列化前执行完整配置校验；无效配置不得产生可保存字节。
2. 固定输出顶层、Stage、DecisionRule 和各 Expression 变体字段顺序。
3. 参数 Object 按 ParameterSchema 声明顺序输出，Array、stages 和 And/Or operands 保持配置顺序。
4. 使用两个空格缩进、LF、一个末尾换行；不得补默认值、保留未知字段或输出 v1 外格式。
5. revision 和 Int64 使用整数词法；Float64 使用最短可往返有限表示，并保留浮点类别。
6. JSON 必需字符正确转义，其他 Unicode 直接输出 UTF-8。
7. 提供纯内存字节 API，不打开、写入或替换文件。
8. 测试逐字节断言文档示例规范输出、Unicode、转义、嵌套参数顺序、浮点整数值、指数值、负零和数组顺序。
9. 测试 `decode(encode(config))` 逻辑等价，并再次完整校验；测试多次编码结果完全一致。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::codec::encode
cargo test --test config_codec --no-fail-fast
cargo clippy --all-targets --all-features -- -D warnings
```

如果测试目标使用其他实际名称，Worker 必须报告替代命令和原因。

**完成条件**

- 文档示例可严格读取、完整校验并稳定写回；
- Int64/Float64 类别在往返中保持；
- 序列化不产生文件系统副作用。

### 步骤 9：阶段集成验收与证据整理

**目标**

以跨模块测试证明阶段 2 完整交付，并执行项目级质量门禁。

**文件范围**

- `tests/config_domain.rs` 或等价阶段集成测试
- `tests/fixtures/config/`
- `docs/plan/v1/exec/02-config-domain-verification.md`
- 仅限修复阶段 2 集成问题所需的源码文件

**实现要求**

1. 建立文档示例端到端测试：严格解码、完整校验、稳定编码、再次解码与逻辑等价。
2. 建立无配置阶段、无启用阶段、AlwaysPass、AlwaysFail 和有效 Expression 的完整样例。
3. 建立 Decode 与 ConfigInvalid 分类矩阵，覆盖阶段计划 4.2 和 4.3 的错误类别。
4. 汇总 Frame、Expression、DraftMutation 和稳定序列化要求的自动化证据。
5. 验证记录逐项对应 `02-config-domain.md` 的实施范围、测试要求、交付物和完成标准；未执行项不得写成通过。
6. 确认没有 GUI、Actor、真实摄像头、文件打开、原子保存、Inspection Plan 或具体算子实现。
7. 不修改核心规约和阶段计划原文。

**验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因，不得伪造 Nix 结果。

**完成条件**

- 阶段 2 自动化验收矩阵完整；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录只陈述实际证据；
- 无阶段 2 非目标实现。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读计划中该步骤要求和列出的相关规范。除非步骤明确允许，不得修改 `Cargo.toml`、核心规约、其他阶段计划或阶段 1 验证记录。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约要求与本计划已批准决策冲突；
- serde/serde_json 无法在不丢失重复字段或数值词法的情况下实现严格解码；
- 稳定 Float64 输出无法同时满足最短往返和类别保留；
- 参数模式与阶段 3 OperatorDescriptor 的边界需要新增未批准能力；
- 需要定义规约未列出的错误恢复、默认值、隐式转换或状态变化；
- 需要引入 GUI、摄像头、Actor、文件 I/O、具体算子或 Inspection Plan；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出和计划偏差。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: add validated configuration identifiers`
2. `feat: add immutable rgb frame domain types`
3. `feat: define v1 configuration domain model`
4. `feat: decode strict v1 configuration json`
5. `feat: validate decision expressions`
6. `feat: validate scheme configurations`
7. `feat: apply atomic draft mutations`
8. `feat: serialize stable v1 configuration json`
9. `test: verify stage-two configuration domain`

## 7. 最终验收

必须同时满足：

- 配置文本标识统一通过批准词法构造；
- `UtcTimestamp` 纳秒范围有效且不承担超时排序；
- `Rgb8Image` 自身保证非零、受限、紧凑 RGB8 布局和不可变访问；
- 完整 v1 配置、ParameterValue、DecisionRule 和 Expression AST 已实现；
- BOM、无效 UTF-8、非严格 JSON、重复字段、未知字段和未知封闭变体均在 Decode 阶段拒绝；
- 已形成模型后的标识、领域、算子、参数、表达式和引用错误归入 ConfigInvalid；
- Int64 与 Float64 不发生隐式转换，往返保持类别；
- Expression 深度、节点数、arity、字面量和全部静态类型规则已覆盖；
- 每个 ConfigInvalid 都携带结构化 location、稳定 code 和非分支 diagnostic；
- 完整配置校验遵守固定层级和确定性首错；
- 禁用阶段完整校验但不得被引用；
- DraftMutation 全有或全无，不修改 scheme_id、revision 或 draft_version；
- 稳定序列化遵守固定字段顺序、参数模式顺序、两个空格、LF 和一个末尾换行；
- 文档示例可严格读取、完整校验、稳定写回并逻辑等价往返；
- 所有测试无需 GUI、Actor、真实摄像头和真实配置文件；
- 未实现具体算子、Inspection Plan、文件保存事务、AppState 或摄像头采集；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
