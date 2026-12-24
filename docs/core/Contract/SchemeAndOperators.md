# 配置、方案与算子规约

本文定义视觉检测配置的有效性、不可变 Inspection Plan 的构建边界，以及不依赖具体算子类型的通用执行契约。配置文件的磁盘表示、读取解析边界和格式演进见[配置文件格式规约](./ConfigFileFormat.md)，DecisionRule.Expression 的封闭抽象语法和静态类型系统见[判定表达式语法与类型规约](./DecisionExpression.md)。整体规约索引见[行为规约](../Contract.md)，方案和任务资源的完整生命周期见[资源生命周期规约](./Resources.md)，Inspection Core 的取消检查点和终止语义见[执行、并发与取消规约](./ExecutionAndCancellation.md)。GUI 的引用候选和类型过滤见[算子编辑目录](./OperatorEditorCatalog.md)。

本文规定所有算子必须遵守的公共契约；完整 `OperatorDescriptor`、稳定错误码和派生产物声明见[算子描述符规约](./OperatorDescriptor.md)。当前注册的 `color_mean_match` 与 `shape_template_match` 由独立算子文档定义。

## 1. 配置模型与术语

### 身份和顺序

1. 完整方案至少声明一个通道。每个通道必须包含 `channel_id`、`display_name` 和 `stages`。数组顺序决定结果排列顺序，不决定物理设备归属。
2. `ChannelId` 在方案内唯一，采用与 `StageId` 相同的词法 `[a-z][a-z0-9_]{0,63}`。通道展示名称沿用阶段展示名称约束。改名或调整顺序保留身份。
3. `StageId` 在整个产品方案内唯一，禁用阶段也占用标识。阶段只属于一个通道，ROI、颜色目标和轮廓模板都以该通道图像为基准。
4. 即使某路暂时没有启用阶段，声明该通道仍表示完整检查需要它的图像。

### 引用边界

| 引用位置 | 可引用的输出 |
| --- | --- |
| 算子参数 | 同一通道内、排在当前阶段之前的启用阶段公开的兼容输出。 |
| 工件判定表达式 | 任意通道启用阶段声明的判定字段。表达式根必须为布尔类型。 |

引用仍以 `stage_id` 和 `field_id` 定位。候选生成与完整校验使用相同的作用域；按通道组织候选不会改变引用编码。沿用[判定表达式](./DecisionExpression.md)的类型、运算符与求值规则。跨通道组合只发生在工件判定层，通道之间没有算子执行依赖。

配置的宏观结构为：

```text
InspectionSchemeConfig
├── scheme_id: SchemeId
├── revision: u64
├── name
├── channels: ChannelConfig[]
│   ├── channel_id: ChannelId
│   ├── display_name: String
│   └── stages: StageConfig[]
└── decision_rule: DecisionRule

StageConfig
├── stage_id: StageId
├── display_name: String
├── operator_id: OperatorId
├── enabled: bool
└── parameters

DecisionRule
├── Expression(expression)
├── AlwaysPass
└── AlwaysFail
```

本章使用以下术语：

- **配置阶段**：`stages` 中声明的一个 StageConfig；
- **启用阶段**：`enabled = true` 的配置阶段；
- **禁用阶段**：`enabled = false` 的配置阶段；
- **可执行阶段**：Scheme Manager 根据一个启用阶段完整构建的 Executable Stage；
- **无配置阶段**：全部通道的 `stages` 均为空；
- **无启用阶段**：配置中不存在启用阶段；
- **空执行方案**：所有 ChannelPlan 的 `executable_stages` 均为空。

“无配置阶段”“无启用阶段”和“空执行方案”不得简称为含义不清的“空阶段”。判定规则不是阶段；`AlwaysPass` 或 `AlwaysFail` 不改变方案是否为空执行方案。

`stage_id` 的约束：

- 每个配置阶段必须具有 StageId；
- StageId 在同一份配置内唯一，禁用阶段也参与唯一性检查；
- 调整阶段顺序不得隐式改变 StageId；
- 阶段输出、执行错误和可视化数据使用 StageId 关联其来源；
- StageId 标识配置中的阶段实例，OperatorId 标识算子类型，二者不得互相替代。

`display_name` 只用于展示，不参与阶段身份、唯一性、引用或执行裁决。同一方案内允许重复。其值必须包含 1 至 128 个 Unicode 标量值且不得包含 Unicode 控制字符；允许首尾空白，不执行裁剪、大小写折叠或 Unicode 规范化。名称无效时分别使用稳定错误码 `stage.display_name.empty`、`stage.display_name.too_long`、`stage.display_name.invalid_character`，位置为 `ConfigLocation::Stage(channel_index, index, StageLocation::DisplayName)`。完整配置按 `stages` 数组顺序校验各阶段的 `display_name`，并在 StageId、OperatorId 及参数校验之前返回首个名称错误。Scheme 的 `name` 继续遵守第 1.1 节既有规则，不受阶段展示名称规则影响。`OperatorDescriptor.editor_display_name` 的展示目录来源于已验证且不可变的算子注册表，不属于配置数据。

每个通道的阶段数组顺序定义本通道启用阶段的执行顺序。当前实现不根据阶段引用自动重排阶段。

### 1.1 草稿字段权限与版本

EditMode 中只有 `name`、`channels` 和 `decision_rule` 可以通过 `ModifyDraft` 修改。`scheme_id` 和 `revision` 是只读字段：`scheme_id` 在整个编辑会话中保持不变；`revision` 只能由成功的 `SaveDraft` 按保存用例递增。当前实现不支持克隆方案、另存为或改变方案身份。

EditMode 另外持有不写入配置文件的 `draft_version: u64`。进入 EditMode 时其值为 `0`；每次成功提交草稿修改（`EditDraft` 或 `ModifyDraft`），以及每次成功执行 `SaveDraft` 并更新 `revision` 后递增一次。业务失败不得改变该值；发生溢出时直接 `panic`。`draft_version` 只标识当前编辑会话内的草稿提交，不替代持久化 `revision`。

`draft_content_id: DraftContentId` 是 Controller 在同一 `ModeSessionId` 内用于比较测试来源的内容代次。进入编辑时初始化；每次提交改变草稿内容（包括改名、排序、启停、参数或判定）时原子换为未用过的代次，并随完整草稿快照发布。仅保存更新 `revision` 与 `draft_version`，不换代；内容未变、失败、本地输入、配对、校验和检查也不换代。该标识不写入配置，不替代 `expected_draft_version` 或候选版本守卫。

`name` 必须包含 1 至 128 个 Unicode 标量值，不得包含 Unicode 控制字符，且首尾不得为空白字符；系统不得隐式裁剪或规范化名称。SchemeId 的词法有效性由对应标识类型的构造契约定义。StageId 必须匹配 `[a-z][a-z0-9_]{0,63}`。

### 1.2 DraftMutation

`ModifyDraft` 使用封闭的强类型修改模型：

```text
DraftMutation
├── SetName(name)
├── InsertChannel(channel_id, display_name, before_channel_id?)
├── RemoveChannel(channel_id)
├── MoveChannel(channel_id, before_channel_id?)
├── SetChannelDisplayName(channel_id, display_name)
├── InsertStage
│   ├── channel_id: ChannelId
│   ├── before_stage_id: Optional<StageId>
│   └── stage: StageConfig
├── RemoveStage(stage_id)
├── MoveStage
│   ├── stage_id
│   └── before_stage_id: Optional<StageId>
├── SetStageEnabled
│   ├── stage_id
│   └── enabled
├── SetStageDisplayName
│   ├── stage_id
│   └── display_name
├── ReplaceStageDefinition
│   ├── stage_id
│   ├── operator_id
│   └── parameters
├── ReplaceStageParameters
│   ├── stage_id
│   └── parameters
└── SetDecisionRule(decision_rule)
```

`before_stage_id = None` 表示追加到阶段列表末尾。插入阶段的 StageId 由命令调用方提供；App Controller 必须校验其有效性和在当前草稿中的唯一性。移动、启用状态修改、展示名称修改、算子替换和参数替换均不得改变目标 StageId。`SetStageDisplayName { stage_id, display_name }` 必须先定位目标阶段；目标不存在时返回既有 `stage.not_found` 及最近的结构化父位置，即使新名称本身无效也不得先校验名称。找到阶段后才按本章规则校验 `display_name`。成功时只替换目标阶段名称，并与新的 `draft_version` 全有或全无地提交一次；失败不得改变草稿、版本或快照。该修改不得改变 StageId、阶段顺序、OperatorId、启用状态、参数、DecisionRule 或任何 StageId 引用。其他阶段 mutation 必须保留已有 `display_name`。算子类型和参数可以通过 `ReplaceStageDefinition` 原子地一起替换；参数单独修改使用 `ReplaceStageParameters`，不提供任意字符串字段路径、通用 JSON Patch、mutation 数组或整表 `ReplaceAllStages`。

一次 `ModifyDraft` 只能携带一个 DraftMutation 变体。App Controller 必须先基于当前草稿形成候选值并完成该变体规定的字段级校验，再全有或全无地提交 Draft Config 和新的 `draft_version`。失败时必须丢弃候选值，不得改变草稿、`draft_version` 或草稿快照。

### 1.3 字段级校验

字段级校验保证 mutation 可以明确定位目标、新值自身合法且修改后的草稿仍可完整表示；它不保证整份草稿能够通过完整配置校验或构建 Inspection Plan。

设备绑定属于工作模式会话。通道增删与绑定的联动见[编辑用例](./UseCases.md#2-进入编辑模式)。字段校验和完整配置校验均只检查方案数据。

| Mutation | 必须执行的字段级校验 | 延迟到完整配置校验的事项 |
| --- | --- | --- |
| `SetName` | 名称满足第 1.1 节约束 | 无跨字段事项 |
| `InsertChannel` | 身份有效且唯一，名称合法，指定的锚点存在；创建空阶段列表 | 无 |
| `RemoveChannel` | 目标存在；同时移除所属阶段 | 剩余通道数量和判定引用 |
| `MoveChannel` | 目标存在，指定的锚点存在且不是目标自身 | 无 |
| `SetChannelDisplayName` | 目标存在且新名称合法 | 无 |
| `InsertStage` | 目标通道存在，指定的锚点属于目标通道；StageId 有效且唯一；OperatorId 已注册；参数符合该算子的参数模式 | 阶段引用、执行顺序和判定规则引用 |
| `RemoveStage` | 目标阶段存在 | 其他阶段或判定规则是否仍引用该阶段 |
| `MoveStage` | 目标存在，指定的锚点与目标同通道且不是目标自身 | 移动后的阶段引用顺序 |
| `SetStageEnabled` | 目标阶段存在 | 启用状态变化造成的跨阶段引用有效性 |
| `SetStageDisplayName` | 先确认目标阶段存在，再校验新名称；位置使用 `StageLocation::DisplayName`，GUI 映射到独立 `StageErrorArea::DisplayName` | 无跨字段事项 |
| `ReplaceStageDefinition` | 目标存在；新 OperatorId 已注册；参数符合新算子的参数模式 | 后续阶段和判定规则的输出引用兼容性 |
| `ReplaceStageParameters` | 目标存在；参数符合当前算子的参数模式 | 参数中跨阶段引用的存在性、顺序和类型 |
| `SetDecisionRule` | 规则变体、表达式结构、字面量和不依赖阶段类型环境即可判定的类型关系合法 | 被引用阶段的存在性、启用状态、判定字段存在性及完整表达式类型 |

字段级类型校验必须拒绝不需要解析 StageOutputRef 即可确定的类型错误，例如以 `Int64` 字面量作为 `Not` 的操作数。只要类型判断依赖 StageOutputRef 的实际字段类型，就延迟到完整配置校验；字段级校验不得猜测引用类型。

因此，字段修改成功后草稿可以暂时包含悬空引用、对禁用阶段的引用、前向引用或输出类型不匹配。`ValidateDraft`、`SaveDraft` 和 `StartTestInspection(Workpiece)` 必须通过完整配置校验发现这些问题。单通道测试只校验目标通道、涉及它的身份冲突和本路依赖，允许其他通道或工件规则尚未完成。禁用阶段在字段级修改中仍执行与启用阶段相同的 StageId、OperatorId 和参数自身校验。

`ConfigInvalid.location` 使用以下封闭类型：

```text
ConfigLocation
├── Root
├── SchemeId
├── Revision
├── Name
├── Channels
├── Channel(index: u64, field: Self | ChannelId | DisplayName | Stages)
├── Stage(channel_index: u64, index: u64, location: StageLocation)
└── DecisionRule(location: DecisionRuleLocation)

StageLocation
├── Self
├── StageId
├── DisplayName
├── OperatorId
├── Enabled
└── Parameters(path: ParameterPath)

ParameterPath
└── segments: ParameterPathSegment[]

ParameterPathSegment
├── Field(field_id)
├── Index(index: u64)
├── ReferenceStageId
└── ReferenceFieldId

DecisionRuleLocation
├── Self
├── Kind
└── Expression(path: ExpressionPath)

ExpressionPath
└── segments: ExpressionPathSegment[]

ExpressionPathSegment
├── Operand
├── OperandAt(index: u64)
├── Left
├── Right
├── Operator
├── LiteralType
├── LiteralValue
├── ReferenceStageId
└── ReferenceFieldId
```

空 `ParameterPath.segments` 表示参数根，空 `ExpressionPath.segments` 表示 Expression 根。Stage 的 `index` 是从零开始的数组位置，并以产生错误时正在校验的候选配置为准；不得只用 StageId 定位，因为重复或词法无效的 StageId 仍必须能够被唯一定位。错误发生在不存在的 mutation 目标、锚点或无法进一步定位的配置级关系时，必须返回能够表达该问题的最近现有父位置，例如 `Channels`、`Channel(channel_index, Stages)`、`Stage(channel_index, index, Self)` 或 `DecisionRule(Self)`。

`ConfigLocation` 及其子类型的变体名称、字段和语义是稳定接口。GUI 必须按类型变体定位界面控件，不得解析格式化路径或 `diagnostic` 决定行为。实现可以将位置格式化为 `channels[0].stages[2].parameters.roi.x` 等诊断文本，但该文本不是接口表示。

字段级校验失败统一返回 `ConfigInvalid(location: ConfigLocation, code, diagnostic)`；完整配置校验使用同一位置类型。每个错误都必须携带位置，无法细化时使用 `Root` 或最近的父位置。稳定错误码至少包括：

```text
name.empty
name.too_long
name.invalid_character
stage.display_name.empty
stage.display_name.too_long
stage.display_name.invalid_character
stage.not_found
stage.anchor_not_found
stage.invalid_id
stage.duplicate_id
stage.self_anchor
operator.unknown
parameters.invalid
decision_rule.invalid_structure
decision_rule.invalid_expression
decision_rule.expression_too_deep
decision_rule.expression_too_large
decision_rule.invalid_literal
decision_rule.invalid_arity
decision_rule.invalid_operand_type
```

`parameters.invalid` 只作为算子描述符未声明适用参数错误描述符时的兜底结构错误码；具体算子已声明参数错误描述符的，必须使用 `operator.<operator_id>.parameter.<code>` 命名空间下的错误码，不得降级为 `parameters.invalid`。完整配置校验的跨字段错误码至少包括 `reference.stage_not_found`、`reference.stage_disabled`、`reference.forward_reference`、`reference.output_type_mismatch`、`decision_rule.reference_stage_not_found`、`decision_rule.reference_stage_disabled`、`decision_rule.reference_field_not_found`、`decision_rule.reference_type_mismatch` 和 `decision_rule.root_type_mismatch`。错误码是稳定分类，诊断文本只用于展示和诊断。Expression 错误的 `location` 必须定位到对应 AST 节点；GUI 不得依赖节点位置的展示文本推断错误类别。

## 2. 配置有效性

### 2.1 校验层级

Scheme Manager 只对已经完整形成的内存 `InspectionSchemeConfig` 执行校验。校验必须按以下层级进行，遇到首个问题时停止并返回 `ConfigInvalid`：

1. `scheme_id`、`revision` 和 `name` 满足字段值约束，然后按阶段数组顺序校验每个 `display_name`；
2. StageId 在整份配置中唯一；
3. 每个 OperatorId 均能在算子注册表中唯一查得；
4. 每个阶段的参数均能按对应算子声明解析为类型化参数并通过校验；
5. 启用阶段对其他阶段输出的引用有效；
6. DecisionRule 满足静态结构、类型和引用约束。

`revision` 从 `1` 开始。其递增和溢出规则由保存配置草稿用例规定，普通字段修改不得绕过该规则提交 revision。

配置不得包含：

- 可执行代码、脚本、任意函数地址或闭包；
- 未注册算子；
- 依赖运行期全局状态才能解释的参数；
- 启用阶段对不存在阶段、禁用阶段或执行顺序中后续阶段输出的引用；
- DecisionRule 对不存在阶段、禁用阶段或未声明判定字段的引用；
- 类型与被引用输出声明不匹配的引用。

### 2.2 禁用阶段

禁用阶段必须接受与启用阶段相同的结构、OperatorId、参数和 StageId 校验，但不构建为 Executable Stage。

禁用阶段：

- 不参与执行；
- 不产生阶段输出、测量、缺陷或可视化数据；
- 不得被启用阶段或 DecisionRule 引用；
- 不得因为当前禁用而掩盖未知算子、无效参数或重复 StageId。

启用阶段只允许引用同通道内执行顺序更早的启用阶段。前向引用和循环依赖均为 `ConfigInvalid`；Scheme Manager 不通过自动重排修复引用顺序。

### 2.3 判定规则有效性

`decision_rule` 是必填字段，不存在空值或隐式默认规则；目录、候选、过滤、表单和失效状态的完整封闭模型见[算子编辑目录与引用候选规约](./OperatorEditorCatalog.md)：

- `Expression(expression)` 是符合[判定表达式语法与类型规约](./DecisionExpression.md)的类型化声明式表达式；
- `AlwaysPass` 是始终产生 `Pass` 的规则；
- `AlwaysFail` 是始终产生 `Fail` 的规则。

Expression 只能读取字面量和启用阶段在输出契约中显式声明的判定字段。每个判定字段必须具有稳定类型。

完整配置校验必须根据全部启用阶段的判定字段声明建立引用类型环境，并按表达式语法规约检查每个引用、操作数和根节点。每个 StageOutputRef 必须满足：

1. StageId 存在且对应阶段已启用；
2. 对应算子的输出契约声明了该 DecisionFieldId；
3. 引用取得的 ExpressionType 满足所在表达式节点的类型要求。

DecisionRule 在所有启用阶段完成后求值，因此可以引用配置中任意位置的启用阶段，不适用阶段间引用的前向引用限制。所有引用都必须静态校验，包括因 `And` 或 `Or` 短路而可能未在某次执行中读取的引用。

配置校验不得执行算子、读取实际 StageOutput 或读取实际 Frame。依赖实际图像内容的业务结果属于检查执行，不属于配置有效性。

## 3. 算子注册表

程序维护固定的算子注册表。注册表在应用初始化完成后必须不可变，每种算子必须提供符合[算子描述符规约](./OperatorDescriptor.md)的完整描述符；GUI 需要的只读编辑目录必须从该已验证注册表纯构造，且不能反向取得注册表或执行能力。目录结构、候选和表单协议见[算子编辑目录与引用候选规约](./OperatorEditorCatalog.md)：

```text
OperatorDescriptor
├── operator_id: OperatorId
├── parameter_contract
├── input_contract
├── output_contract
├── build_contract
├── execution_contract
├── cancellation_contract
└── editor_display_name: String
```

输出契约必须声明封闭的 StageOutput 名义类型，并显式列出可供 DecisionRule 读取的顶层判定字段。DecisionFieldId 必须匹配 `[a-z][a-z0-9_]{0,63}`，在同一个 OutputContract 中唯一且稳定；其 ExpressionType 必须与被映射 StageOutput 字段完全一致。没有判定字段时使用空数组。

公共约束：

- OperatorId 在注册表中唯一；
- 查询注册表是确定性的，不产生外部业务副作用；
- 参数解析不得进行未声明的隐式类型转换；
- 输入和输出契约必须足以在构建期检查阶段引用和 DecisionRule 的判定字段引用；
- 构建成功的 Executable Stage 不得依赖注册表后续变化；
- 重复 OperatorId、无效描述符或注册表初始化失败属于组件初始化失败，直接 `panic`，不作为 `ConfigInvalid`；
- 未在注册表中找到配置引用的 OperatorId 属于 `ConfigInvalid`。

每个具体算子必须另行声明参数模式、可读取输入、完整 StageOutput、DecisionField、正常业务结果、稳定参数及执行错误码、取消检查方式、最坏取消响应时间和资源上界。尚未给出有界取消保证的算子不得声称支持有界优雅取消。

## 4. 方案构建

### 4.1 构建流程

Scheme Manager 负责执行以下同步流程：

```text
InspectionSchemeConfig
    → 完整校验
    → 解析启用阶段的类型化参数
    → 按配置顺序构建 Executable Stage
    → 构建 DecisionRule
    → Immutable Executable Inspection Plan
```

Inspection Plan 的宏观结构至少包含：

```text
InspectionPlan
├── scheme_id: SchemeId
├── revision: u64
├── channels: ChannelPlan[]
│   ├── channel_id + display_name
│   └── executable_stages: ExecutableStage[]
│       └── stage_id + display_name + executable definition
└── decision_rule: ExecutableDecisionRule
```

单通道测试独立构建一个 ChannelPlan，不构建或执行工件判定。以下完整方案的构建必须是全有或全无的：

- 只有所有可执行阶段和判定规则均构建成功后，才能发布 Inspection Plan；
- 部分阶段、部分解析参数或部分判定结构不得作为 Inspection Plan 返回；
- App Controller 只接收完整 Inspection Plan，不接收部分构建结果；
- 完整校验成功的配置无法构建为完整 Inspection Plan 时，必须释放全部构建临时资源并直接 `panic`；
- 构建未完成时不得向 Inspection Actor 提交检查申请。

### 4.2 错误边界

配置处理按操作边界分为三个阶段：

- `ConfigLoadFailed`：Scheme Manager 在配置文件格式规约定义的 `Open`、`Read` 或 `Decode` 阶段失败，未能形成完整的内存 `InspectionSchemeConfig`；
- `ConfigInvalid`：已经形成内存 `InspectionSchemeConfig`，但未通过完整静态校验；
- 方案构建致命错误：已经通过完整校验的配置无法构建为完整 Inspection Plan，表示校验器、算子描述符或构建器之间的内部契约被破坏，直接 `panic`。

外围 JSON 结构错误与领域、算子、表达式及引用校验错误的具体分类以[配置文件格式规约](./ConfigFileFormat.md#7-读取和错误边界)为准。

`ConfigSaveFailed` 只表示保存事务中的 `Serialize`、`WriteTemporaryFile` 或 `ReplaceOriginal` 阶段失败；封闭阶段枚举和分类见[配置文件格式规约](./ConfigFileFormat.md#8-保存格式)。保存成功保证同一运行环境中替换后的文件对后续读取可见，不承诺掉电或操作系统崩溃后的持久性，不要求额外执行文件或目录同步。方案已经构建并开始执行后，算子或判定求值失败产生 `InspectionError`，并由 Inspection Actor 在适用条件下发布 `InspectionFailed`。

配置校验成功不产生 Inspection Plan。保存草稿和发起测试检查仍必须按各自用例实际构建方案；保存草稿以实际构建成功为提交前提，构建出的方案不进入模式状态。

### 4.3 可检查性和实现边界

Inspection Plan 是不可变的跨组件契约，其方案身份、revision、阶段顺序、StageId、构建时的 `display_name`、OperatorId 和判定规则种类必须可检查。每个可执行阶段克隆并保留对应启用 StageConfig 构建时的 `display_name`；后续草稿或文件变化不改变已构建 Plan 的展示身份。`display_name` 只供展示，重复名称不影响构建；阶段引用、输出关联、内部选择和执行裁决始终只按 `stage_id`。

函数指针、trait object、闭包或其他动态分派机制可以作为 Plan 的内部实现，但不得：

- 作为配置数据或跨组件宏观契约；
- 隐式捕获可变业务状态；
- 捕获摄像头、配置文件、GUI、持久化入口或其他外部业务能力；
- 绕过 StageId、输入输出声明、取消或错误契约。

Inspection Actor 和 Inspection Worker 不构建或组装方案；Inspection Core 只执行已经完整构建的 Plan。

## 5. 空执行方案与判定

完整测试与生产方案允许各路 `executable_stages` 均为空，仍需固定所有通道图像并执行 DecisionRule。

空执行方案的执行语义为：

1. 不调用任何算子；
2. 在最终判定前按执行与取消规约观察取消信号；
3. 求值已声明的 DecisionRule；
4. 正常产生 `Completed(Pass)` 或 `Completed(Fail)`。

具体结果完全服从已声明规则：

```text
[] + AlwaysPass → Completed(Pass)
[] + AlwaysFail → Completed(Fail)
```

不存在“空执行方案默认 Pass”的隐式行为。需要空执行方案通过时，配置必须显式声明 `AlwaysPass`；实现不得忽略或覆盖 `AlwaysFail`。Expression 若引用任何阶段输出，则至少必须存在满足引用约束的启用阶段，否则配置无效。

`Pass` 和 `Fail` 都表示检查正常完成：

- `Completed(Pass)`：执行正常完成且判定通过；
- `Completed(Fail)`：执行正常完成且判定未通过；
- `Failed(InspectionError)`：算子或判定无法正常执行；
- `Cancelled`：检查按协作式取消终止。

业务判定 `Fail` 不得转换为 InspectionError。

## 6. 算子执行与阶段组合

### 6.1 显式输入与副作用边界

算子只能读取当前调用显式提供的能力：

```text
OperatorInput
├── frame
├── typed_parameters
├── declared_prior_outputs
├── derived_artifact_provider
└── cancellation
```

算子不得：

- 读取 AppState、Latest Frame Store、配置文件、GUI 或未声明的全局状态；
- 控制摄像头、写文件、访问数据库、发送应用消息或执行其他外部业务副作用；
- 修改 Frame、此前阶段输出或已发布的派生产物；
- 在调用结束后保留对执行上下文的借用；
- 隐式执行未在输入契约中声明的其他阶段。

读取 CancellationSignal 和请求任务级派生产物是显式允许的受控执行能力，不视为外部业务副作用。

### 6.2 不可变累计输出

Inspection Core 为每个通道的固定帧独立建立累计上下文和派生产物缓存。以下阶段组合和缓存规则均限于一个 ChannelPlan，按通道内顺序执行，跨通道不得复用帧派生产物：

```text
InspectionExecutionContext
├── frame
├── stage_outputs: StageId → StageOutput
└── derived_artifacts: ArtifactKey → ImmutableArtifact
```

阶段组合采用 Monad Bind 的短路语义，可概念化为：

```text
initial_context
    bind execute_stage_1
    bind execute_stage_2
    bind ...
    bind evaluate_decision
```

这里的 Bind 是行为语义，不要求实现定义特定名称的 Monad 类型：

- 前一步成功后，下一步才执行；
- 阶段成功时，以旧上下文和本阶段输出形成新的逻辑上下文；
- 已提交的先前阶段输出不得修改或覆盖；
- `Failed(error)` 立即短路，后续阶段和判定不再执行；
- `Cancelled` 立即短路，后续阶段和判定不再执行；
- 本阶段失败或取消时，本阶段尚未提交的输出和临时资源全部释放；
- 所有阶段成功后才求值 DecisionRule。

每个 Executable Stage 恰好对应一个启用配置阶段，并保留其 StageId 和构建时的 `display_name`。一个阶段成功后必须恰好向累计输出表提交一个符合其输出契约的 StageOutput；重复 StageId 或输出类型不符属于内部不变量破坏。

## 7. 通用派生产物缓存

多个算子需要相同通用中间产物时，例如使用相同转换参数的灰度图，不应重复计算。Inspection Core 为任务中的每个通道独立提供 Provider 和派生产物缓存；完整描述符和类型规则见[算子描述符规约](./OperatorDescriptor.md#8-任务级派生产物)。

```text
ArtifactKey<T>
├── artifact_kind
└── all_result_affecting_parameters
```

派生产物采用首次请求时惰性计算，不在 Plan 执行前预计算全部需求。第一个请求方触发 Provider 调用该 ArtifactKind 唯一注册的生产者；成功结果发布为不可变共享产物，后续相同键请求直接取得共享引用。

缓存契约：

- 缓存只属于当前一次 Inspection Core 调用，不跨检查任务或 Frame 共享；
- ArtifactKey 必须包含所有影响计算结果的参数；
- 同一 ArtifactKind 只能有一个稳定生产语义，改变语义必须更换 ArtifactKind；
- 每路固定帧的同一键在一次检查中至多成功计算一次；
- 成功发布的派生产物不可变，多个算子可以共享读取；
- 计算失败或观察到取消时，不得发布部分产物或失败缓存项；
- 算子只能请求描述符已声明并在构建期绑定的类型化键，不得直接删除、覆盖、修改缓存项或自行发布共享产物；
- 派生产物不是阶段输出，不得被 DecisionRule 或其他阶段通过 StageId 引用；
- 首次生产失败归入当前请求阶段的 OperatorExecutionFailed；
- Core 调用完成、失败或取消后释放整个缓存及其中间资源。

通道内阶段按顺序执行。Provider 对同一键只发布一个确定结果。

## 8. 判定规则执行

完整检查在所有通道的可执行阶段成功后求值一次 DecisionRule。单通道测试只返回阶段数据。工件规则的行为如下：

- `Expression` 只读取字面量和已静态解析的累计阶段输出判定字段；
- `AlwaysPass` 产生 `Pass`；
- `AlwaysFail` 产生 `Fail`；
- Expression 根节点求值为 `true` 时产生 `Pass`，为 `false` 时产生 `Fail`；
- 判定求值不得修改累计输出或派生产物缓存；
- 判定求值失败产生 `InspectionError`，不得伪装为业务 `Fail`；
- 判定前和构造 Completed 输出前必须执行[执行、并发与取消规约](./ExecutionAndCancellation.md)规定的取消检查。

Expression 按 AST 递归求值。`Compare` 先求值左操作数，再求值右操作数；`And` 和 `Or` 按操作数配置顺序从左到右求值，`And` 遇到 `false` 后短路，`Or` 遇到 `true` 后短路。求值顺序不得由实现、编辑器或优化过程改变。

`Bool` 和 `Int64` 使用对应值的精确比较；`Float64` 只比较有限值，并使用 IEEE 754 的数值比较关系，其中正零和负零相等；`String` 按 Unicode 标量值序列精确、区分大小写地比较，不执行裁剪、大小写折叠或 Unicode 规范化。

Expression 求值必须是确定性的且无外部业务副作用。相同表达式和相同累计阶段输出必须产生相同结果。Scheme Manager 可以将 Expression 构建为内部可执行表示，但该表示必须保持原 AST 的可检查结构、类型、引用、求值顺序和结果语义。

通过完整校验并成功构建后，所有 StageOutputRef 均已绑定到具体启用阶段和判定字段。运行期缺少已绑定阶段输出或判定字段，或者实际字段类型不符合 OutputContract，表示阶段输出或 Plan 内部不变量被破坏，直接 `panic`，不得转换为 `Fail` 或 `ConfigInvalid`。表达式节点本身均为全函数；`DecisionEvaluationFailed` 保留用于判定执行无法正常完成的其他已声明错误，不得用于掩盖内部不变量破坏。

## 9. 阶段输出与可视化公共契约

本章不规定具体算子的 StageOutput 字段，只规定公共约束：

- StageOutput 必须符合注册表中该算子的输出契约；
- StageOutput 在提交到累计上下文后不可变；
- 输出中的测量、缺陷和可视化数据必须能够关联到来源 StageId；
- 后续阶段只能按声明的类型读取更早阶段输出；
- StageOutput 必须为 OutputContract 中每个判定字段提供一个类型完全一致的不可变值；
- DecisionRule 不得读取 OutputContract 未声明为判定字段的 StageOutput 内容；
- 未检测到目标等正常业务事实应表达为算子声明的正常输出，不应仅因判定可能为 Fail 就产生 InspectionError；
- 算法库错误、输入格式不支持或算子无法履行输出契约属于执行错误。

可视化数据是可选的正常输出数据：

- 没有可视化数据必须使用明确的缺省表示，不构造虚假图元；
- 可视化数据不得持有 GUI 对象或执行 GUI 操作；
- 多阶段可视化按可执行阶段顺序稳定合并，阶段内保持算子输出顺序；
- 算子失败或取消时，本阶段未提交的可视化数据随其他临时输出释放；
- 最终可视化必须映射到关联固定 Frame，并遵守下述封闭图元契约。

```text
InspectionCoreOutput
├── scope_result: ChannelTest | Workpiece(Pass | Fail)
└── channels[]
    ├── channel_id
    ├── stage_outputs: OrderedStageOutput[]
    ├── measurements
    ├── defects
    └── optional_visualization

OrderedStageOutput { stage_id: StageId, output: StageOutput }

InspectionPresentation
├── metadata
├── frame_set: FrameSet
├── stage_identities: PresentationStageIdentity[]
│   └── { channel_id: ChannelId, stage_id: StageId, display_name: String }
└── outcome

Visualization
├── None
└── Primitives(VisualizationPrimitive[])

VisualizationPrimitive
├── source_stage_id: StageId
├── semantic: SearchRegion | ExpectedTemplate | BestMatch | MissingTemplate
└── geometry: PixelRect | PixelPointSet
```

`stage_outputs` 仅含正常完成的已启用阶段，顺序与固定 Plan 可执行阶段一致；Core 在所选范围执行完成、通过输出前取消检查后一次提交。`PresentationStageIdentity` 只能从当前任务固定 Plan 克隆，顺序与 Plan 一致，display_name 可重复，关联只用唯一 StageId。

图元坐标为 Presentation 中对应通道的固定 Frame 左上角像素坐标，X 向右、Y 向下，全部有限且在 Frame 内。SearchRegion 只能使用 PixelRect，其他三类只能使用最多 8192 点的 PixelPointSet。shape 阶段正常完成时严格按 SearchRegion → ExpectedTemplate → BestMatch → MissingTemplate 贡献四项；缺失点为空时仍贡献稳定空集合。ExpectedTemplate 是 ROI 原点加原始模板点，BestMatch 是正式旋转/平移和量化后的模板点，MissingTemplate 是最终候选中未满足覆盖距离阈值的变换点。GUI 不重算旋转、量化、距离或缺失判定。

Core 按 descriptor 校验 semantic、geometry、StageId 归属和上限，再在各通道内按阶段顺序稳定合并；全部为空为 `Visualization::None`，否则为 `Primitives`。`color_mean_match` 保持 `Visualization::None`。Failed 或 Cancelled 不提交部分输出或图元；GUI 只在 Presentation 固定 Frame 上绘制，实时预览只绘制当前配置 ROI。

## 10. 方案所有权摘要

Inspection Plan 的详细资源规则以 [资源生命周期规约](./Resources.md#7-inspection-plan) 为准。本章只重申构建相关边界：

- ProductionMode 持有不可变生产方案；
- 测试方案只属于单次测试命令和对应任务，不进入 EditMode；
- 检查申请通过不可变共享引用携带完整 Plan；
- Worker 接受任务后，Actor 和 Worker 分别持有执行所需引用，Actor 随后提交 `Running`；
- 申请返回 `Busy` 时释放申请持有的 Frame 和 Plan 引用；
- 被拒绝的生产申请不影响 ProductionMode 持有的生产方案；
- Plan 不使用空引用表示缺少方案，但各通道的 executable_stages 可以为空。

## 11. 本章不变量

1. 配置不包含可执行代码、任意函数地址或未注册算子。
2. StageId 在同一配置中唯一，且独立于阶段顺序和 OperatorId。
3. 禁用阶段完整校验但不构建、不执行、不产生输出且不得被引用。
4. 启用阶段只能引用执行顺序中更早的启用阶段。
5. DecisionRule 始终存在，并且只能是 Expression、AlwaysPass 或 AlwaysFail；Expression 必须符合独立语法规约并且根节点类型为 Bool。
6. 空执行方案仍执行其已声明的 DecisionRule，不存在隐式默认判定。
7. Inspection Plan 只有完整构建成功后才能发布，发布后始终不可变。
8. Inspection Actor、Inspection Worker 和 Inspection Core 不构建或修改 Plan。
9. 算子只使用显式输入，不执行外部业务副作用。
10. 阶段输出提交后不可变；失败或取消不得提交本阶段部分输出。
11. 阶段组合遵循成功继续、失败或取消短路的 Bind 语义。
12. 相同 ArtifactKey 的通用派生产物在单次检查中至多成功计算一次，且不跨任务共享。
13. Pass 和 Fail 都是正常判定结果，不得与执行失败或取消混淆。
14. 具体算子必须满足其声明的输入、输出、错误和取消契约。
15. 完整校验成功的配置必须构建为完整 Inspection Plan，否则直接 `panic`。
16. DecisionRule 只能读取启用阶段显式声明的判定字段；运行期判定字段缺失或类型不符属于内部不变量破坏。


## 12. 标准算子集合

各通道共用[颜色均值匹配](../Operators/ColorMeanMatch.md)和[轮廓模板匹配](../Operators/ShapeTemplateMatch.md)算子契约。模板和参数归各阶段所有。

`shape_template_match` 的完整参数校验在 Plan 构建前完成，模板解码后不可变并由 Plan 持有；搜索 ROI 与模板尺寸关系错误不得延迟为执行错误。未来轮廓提取候选必须复用同一预处理和模板构造语义。
