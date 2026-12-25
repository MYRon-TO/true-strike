# 算子编辑目录与引用候选规约

GUI 使用只读算子目录生成引用候选、过滤字段类型并检查 StageOutputRef 本地表单。完整配置校验由 Scheme Manager 负责。

## 1. 设计边界

GUI 只能通过应用启动后注入的只读目录获得算子元数据；不得取得 `OperatorRegistry`、Builder、ExecutableOperator、BuildContract、CancellationSignal、Artifact Provider 或任何执行能力。目录只提供不可变查询，不提供增删改接口。应用启动时从同一个 `Arc<OperatorRegistry>` 构造 `Arc<OperatorEditorCatalog>`；`SchemeManager` 继续持有注册表；`StartedApplication` 只向 GUI 提供目录；目录不进入 `AppViewSnapshot`。

目录和候选只由已验证且不可变的数据纯构造；构造失败直接 `panic`。GUI 只使用目录做候选过滤，不把过滤结果当作权威校验。

## 2. 目录模型

```text
OperatorEditorCatalog
└── entries: OperatorEditorEntry[]
    ├── operator_id: OperatorId
    ├── display_name: String
    ├── editor_capability: Optional<OperatorEditorCapability>
    ├── authoring_capability: Optional<OperatorAuthoringCapability>
    └── decision_fields: OperatorEditorDecisionField[]
        ├── field_id: DecisionFieldId
        └── value_type: ExpressionType
```

```text
OperatorEditorEntry
├── operator_id: OperatorId
├── display_name: String
├── editor_capability: Optional<OperatorEditorCapability>
├── authoring_capability: Optional<OperatorAuthoringCapability>
└── decision_fields: OperatorEditorDecisionField[]
```

```text
OperatorEditorDecisionField
├── field_id: DecisionFieldId
└── value_type: ExpressionType
```

约束：

- 目录只能从已验证且不可变的 `OperatorRegistry` 纯构造；
- 算子顺序保持注册表声明顺序；
- 字段顺序保持 `OutputContract.decision_fields` 声明顺序；
- 只复制算子身份、展示名称、editor/authoring capability 和判定字段元数据；
- 不复制或暴露参数模式、Builder、ExecutableOperator、BuildContract、取消对象、Artifact Provider 或注册表引用；
- 目录条目必须与同源注册表的 OperatorId、字段 ID 和字段类型完全一致；
- 构造发现不一致直接 `panic`，GUI 不修补、不回退映射、不猜测替代字段；
- `display_name` 来自 `editor_display_name`，不得由 `operator_id` 格式化、翻译或推断。
- GUI 按 `editor_capability` 选择颜色或轮廓专用表单，按 `authoring_capability` 启用提取；不得定义或比较内置算子 ID 字面量。
- 未知表单条目保持可见但禁用；缺少展示适配器的阶段投影为 `EditorValues::Unsupported`。
- `DraftConfigSnapshot.editors` 由应用注入的编辑适配器生成，提供颜色数值、轮廓数值和模板摘要；GUI 不解析 `ParameterValue`，不接收算法模板对象。
- GUI 提交 `EditRequest`。参数编码、候选应用和单次 `DraftMutation` 构造属于应用适配器与 Controller。

## 3. 引用候选模型

```text
ReferenceCandidate
├── stage_id: StageId
├── stage_display_name: String
├── operator_id: OperatorId
├── field_id: DecisionFieldId
└── value_type: ExpressionType
```

候选生成输入仅为：

- 当前 `DraftConfigSnapshot` 中的阶段值；
- `OperatorEditorCatalog`。

生成规则：

- 工件判定候选来自所有通道的已启用阶段，候选保留来源 `ChannelId`，引用仍以 `StageId` 和字段标识定位；
- 不应用阶段前向引用限制；
- 依次保持通道顺序、通道内阶段顺序和目录字段顺序；
- 不读取实际 StageOutput，不执行算子，不调用完整配置校验；
- 同名阶段在展示文本中必须同时包含 `stage_id`；
- 草稿阶段的 `OperatorId` 在目录中不存在时返回显式 `ReferenceCandidateError`，不得静默跳过；
- 空候选必须区分：没有启用阶段、启用阶段没有判定字段、没有兼容类型字段、目录与草稿不一致。

```text
ReferenceCandidateError
├── MissingOperator
├── CatalogInconsistent
├── NoEnabledStage
├── NoDecisionField
└── NoCompatibleField
```

## 4. 局部类型约束

```text
CandidateTypeConstraint
├── Any
├── Exact(ExpressionType)
└── Numeric
```

约束计算：

- 表达式根节点期望 `Bool`；
- `Not`、`And`、`Or` 的子节点期望 `Bool`；
- `Lt`、`Le`、`Gt`、`Ge` 的任一侧基础约束为 `Numeric`；
- `Eq`、`Ne` 在另一侧类型可由局部结构确定时使用相同的 `Exact` 类型，否则为 `Any`；
- 顺序比较另一侧已知为 `Int64` 或 `Float64` 时，使用对应 `Exact` 类型；
- 顺序比较另一侧已知为 `Bool` 或 `String` 时没有兼容候选，并给出明确原因；
- 局部已知类型包括字面量、逻辑/比较节点的固定 Bool 结果，以及能由当前目录和草稿解析的已有引用；
- 已有引用失效或局部结构不足时不得猜测，退回父节点能够确定的最宽约束；
- 不执行 `Int64`/`Float64` 或其他隐式转换；
- GUI 只做过滤，不改变 Scheme Manager 的完整校验权威。

过滤规则：

- 先计算目标位置的 `CandidateTypeConstraint`；
- 再按 `ExpressionType` 与约束匹配候选；
- 过滤结果保持原候选顺序；
- 无兼容字段与表达式上下文本身已明显冲突必须返回不同原因。

## 5. StageOutputRef 本地表单

```text
StageOutputRefForm
├── pending_channel_id: Optional<ChannelId>
├── stage_id: Optional<StageId>
└── field_id: Optional<DecisionFieldId>
```

规则：

- 从权威 AST 建立表单时保留原始类型化 StageId 和 DecisionFieldId，即使引用当前失效；
- 位置类型过滤后只展示一组「通道 → 阶段 → 字段」单选，逐级限定下级候选。通道和阶段展示名称及标识，选择只使用类型化标识，不解析展示文本；
- 新建引用或用户显式选择上级时，逐级将唯一候选写入表单；有多个候选就停在该级等待选择，无候选时保留分类提示。切换上级清除不再适用的下级选择；
- 未选阶段时仅当前节点暂存通道，不改变工作空间编辑路径。选好阶段后清除暂存，按 StageId 从草稿推断通道；提交仍只使用 StageId 和 DecisionFieldId，未选完整时报本地表单错误；
- 载入或刷新不自动修复失效引用，即使只有一个有效替代，也须保留原标识并允许用户显式重选。

## 6. 失效状态

```text
ReferenceStatus
├── Valid
├── StageUnselected
├── FieldUnselected
├── StageMissing
├── StageDisabled
├── FieldMissing
└── CatalogInconsistent
```

规则：

- `StageMissing`、`StageDisabled` 和 `FieldMissing` 必须显示明确中文提示，并继续显示原 `StageId` 和 `FieldId`；
- `CatalogInconsistent` 表示目录与草稿不一致，必须保持原 ID，不得自动修复；
- `StageUnselected` 与 `FieldUnselected` 是本地表单错误，不向权威配置写入空字符串；
- GUI 不得根据展示文本反解析 StageId 或 FieldId。

## 7. 与其他规约的关系

- `DecisionExpression.md` 固定 AST、操作符和值类型；
- `SchemeAndOperators.md` 固定配置阶段、字段级校验和完整配置校验；
- `Messages.md` 和 `Resources.md` 固定目录只读注入、快照边界和 GUI 所有权；
- `UseCases.md` 固定草稿修改、保存和失败恢复协议。
