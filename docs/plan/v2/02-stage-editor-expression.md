# 阶段 2：阶段编辑与表达式引用

## 1. 阶段目标

完成阶段显示名称的 GUI 编辑闭环，并使用类型化下拉选择替代判定表达式中 StageOutputRef 的手写 `stage_id` 和 `field_id`。本阶段建立只读算子编辑目录，但不实现通用参数表单。

## 2. 前置条件

- 阶段 1 的 v2 配置、`display_name`、错误位置和 DraftMutation 已稳定；
- DraftConfigSnapshot 包含完整阶段和判定规则；
- OperatorRegistry 能提供每个算子的 DecisionField 描述；
- 既有表达式树编辑和 `ModifyObservation` 协议可用。

## 3. 只读算子编辑目录

- [ ] 定义不含构建函数、执行对象和可变状态的 OperatorEditorCatalog；
- [ ] 每个条目至少包含 OperatorId、用户显示名、DecisionFieldId 和 ExpressionType；
- [ ] 目录从已验证且不可变的正式 OperatorRegistry 纯构造；
- [ ] GUI 可以在应用启动后共享只读目录，不得修改注册表；
- [ ] 目录顺序稳定，字段顺序与 OutputContract 声明一致；
- [ ] 注册表与编辑目录不一致属于初始化契约错误，不在 GUI 中猜测修复；
- [ ] 不向目录复制 Builder、ExecutableOperator、取消对象或 Artifact Provider。

目录可以作为独立只读应用依赖或快照中的不可变共享值。具体传递方式必须保持 GUI 不持有 AppState 和可变注册表。

## 4. 阶段名称编辑

- [ ] 阶段列表优先显示 `display_name`；
- [ ] 名称重复时同时显示 `stage_id`；
- [ ] 当前阶段参数区提供显示名称输入和提交操作；
- [ ] 提交构造一个 `SetStageDisplayName`，不得构造整阶段替换；
- [ ] 名称本地输入与权威快照分离；
- [ ] 提交期间遵守单次 ModifyDraft 在途锁定；
- [ ] 成功后等待可靠响应和目标或更高版本快照；
- [ ] 失败时恢复权威快照名称并定位具体字段；
- [ ] 成功修改后进入未保存状态。

ROI 标签、生产阶段列表和结果明细应逐步使用显示名称，但保留 StageId 作为诊断和消歧信息。

## 5. StageOutputRef 候选模型

建立独立纯逻辑，根据当前草稿和编辑目录生成候选：

```text
ReferenceCandidate
├── stage_id
├── stage_display_name
├── operator_id
├── field_id
└── value_type
```

- [ ] 只为已启用阶段生成有效候选；
- [ ] DecisionRule 候选不应用阶段前向引用限制；
- [ ] 候选保留配置阶段顺序和字段声明顺序；
- [ ] 同名阶段和同名展示文本仍可通过 StageId 唯一区分；
- [ ] 未注册算子或目录缺失字段不得被静默跳过；
- [ ] 候选生成不得执行完整配置校验或读取实际 StageOutput。

## 6. 上下文类型过滤

- [ ] 为选中表达式节点计算已知的期望类型；
- [ ] `Not`、`And`、`Or` 子节点只提供 Bool；
- [ ] `Lt`、`Le`、`Gt`、`Ge` 只提供 Int64 或 Float64；
- [ ] 比较一侧已有确定类型时，另一侧只提供完全相同类型；
- [ ] 无法仅凭局部结构确定类型时，可以显示全部候选并由完整校验裁决；
- [ ] 不执行 Int64/Float64 或其他隐式转换；
- [ ] GUI 过滤不得成为 Scheme Manager 接受配置的依据。

## 7. 下拉编辑交互

- [ ] StageOutputRef 编辑器使用阶段与字段的类型化选择控件；
- [ ] 正常流程不提供自由文本输入；
- [ ] 选择结果直接构造 StageId 和 DecisionFieldId，不重新解析展示文本；
- [ ] 切换阶段后字段选择只显示该阶段公开字段；
- [ ] 当前字段在新阶段中不存在时进入明确未选择状态；
- [ ] 没有候选时显示原因，不生成空字符串引用；
- [ ] 修改表达式仍只在用户提交判定规则时发送一次 `SetDecisionRule`。

### 7.1 失效引用

草稿允许暂时存在因删除、禁用或算子替换产生的失效引用：

- [ ] 已有失效 StageOutputRef 必须保留原 StageId 和 FieldId；
- [ ] GUI 明确标记“阶段不存在”“阶段已禁用”或“字段不存在”；
- [ ] 不自动选择第一个候选；
- [ ] 用户选择新候选后才替换引用；
- [ ] ValidateDraft、SaveDraft 和测试检查继续由完整校验拒绝失效引用。

## 8. 测试要求

### 8.1 编辑目录

- [ ] 目录与正式注册表的 OperatorId 和 DecisionField 一致；
- [ ] 目录不暴露构建或执行能力；
- [ ] 多算子和多字段顺序稳定；
- [ ] 重复或不一致描述符仍由注册表初始化拒绝。

### 8.2 候选与过滤

- [ ] 启用阶段进入候选，禁用阶段不进入；
- [ ] 同名 display_name 仍能区分 StageId；
- [ ] Bool、Int64、Float64 和 String 按上下文正确过滤；
- [ ] DecisionRule 可以引用后置启用阶段；
- [ ] 空阶段和无兼容字段产生明确空候选；
- [ ] 失效引用保留原值且不自动修复。

### 8.3 GUI 与草稿协议

- [ ] 名称修改只产生一个 SetStageDisplayName；
- [ ] 表达式编辑提交只产生一个 SetDecisionRule；
- [ ] 响应先到、快照先到和跳过目标版本均正确协调；
- [ ] 版本冲突和 ConfigInvalid 不自动重试；
- [ ] 返回主页、关机和模式变化清除本地编辑状态。

## 9. 交付物

- 不含执行能力的 OperatorEditorCatalog；
- 阶段名称表单和草稿提交闭环；
- StageOutputRef 候选与类型过滤纯逻辑；
- 表达式引用下拉编辑器和失效引用展示；
- 目录、候选、类型和 GUI 协调测试。

## 10. 完成标准

- 用户无需手写 StageId 和 FieldId 即可建立有效结果引用；
- GUI 不会静默修改失效引用；
- 名称编辑不改变 StageId 和任何引用；
- 所有有效性仍由 App Controller 和 Scheme Manager 独立校验；
- 全部质量门禁通过。

## 11. 非目标

- 不实现通用 ParameterSchema 表单；
- 不实现阶段 ID 重命名；
- 不自动修复悬空引用；
- 不扩展表达式语法；
- 不实现颜色或轮廓提取。

## 12. 主要参考

- `docs/core/Scope/v2.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `src/scheme/registry.rs`
- `src/gui/expression.rs`
- `src/gui/edit_views.rs`
- `src/gui/edit.rs`
- `src/gui/update.rs`
