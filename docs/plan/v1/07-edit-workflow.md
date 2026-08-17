# 阶段 7：编辑模式闭环

## 1. 阶段目标

在阶段 6 的应用闭环上实现 EditMode，包括完整草稿快照、串行草稿修改、校验、基于未保存草稿的测试检查、原子保存和 `color_mean_match` 专用 GUI 表单。

阶段完成后，Scope 中面向用户的 v1 功能应全部可用，剩余工作集中在严格关机和系统验收。

## 2. 前置条件

- 阶段 6 的 App Controller、Home、生产模式、预览和事件过滤稳定；
- 阶段 2 的 DraftMutation、配置位置、严格 codec 和稳定序列化可用；
- 阶段 3 可从任意完整有效草稿构建临时 Plan；
- 阶段 4 支持 Test/Production 两种 inspection_kind。

## 3. 实施范围

### 3.1 EditMode 状态和资源

- [ ] 扩展 AppState，加入与 Home、ProductionMode 互斥的 EditMode。
- [ ] EditMode 持有 ModeSessionId、原配置路径、唯一权威可变 Draft Config、draft_version 和可选 Presentation。
- [ ] 进入 EditMode 时 draft_version 初始化为 0。
- [ ] scheme_id 在编辑会话中只读，revision 只由成功 SaveDraft 修改。
- [ ] EditMode 不持有生产 Plan；测试 Plan 只属于单次命令和任务。
- [ ] 返回 Home 时释放草稿、路径和 Presentation，并按会话取消当前测试任务。

### 3.2 进入编辑模式

严格按状态外准备和单点提交实施：

- [ ] Home 中读取并严格解析选定配置文件；
- [ ] 执行完整配置校验，无效配置不得进入 EditMode；
- [ ] 从有效配置创建 Draft Config；
- [ ] 生成新的 ModeSessionId；
- [ ] 一次性提交 EditMode 和 draft_version = 0；
- [ ] 从已提交的完整草稿生成编辑屏幕快照；
- [ ] 发布快照、Idle 后完成 EnteredEditMode 响应；
- [ ] 任一步骤失败释放临时资源并保留 Home。

进入 EditMode 不构建持久 Plan。

### 3.3 DraftConfigSnapshot

- [ ] 快照包含 draft_version、scheme_id、revision、name、完整 stages、参数和 decision_rule。
- [ ] 快照可独立于 AppState 存活，不借用可变草稿。
- [ ] 可以使用不可变共享或结构共享，但不得与权威草稿形成可变别名。
- [ ] GUI 只读取本地最新快照，不直接读取 App Controller 草稿。
- [ ] 成功 ModifyDraft 和 SaveDraft 后，必须从同一提交后的草稿和版本生成快照。

### 3.4 ModifyDraft 命令提交

- [ ] 命令携带 `expected_draft_version` 和单个 DraftMutation。
- [ ] 先检查生命周期和 EditMode，再比较 expected 与 actual 版本。
- [ ] 版本冲突返回 DraftVersionConflict，不执行 mutation。
- [ ] 基于当前草稿形成只应用一个 mutation 的候选值。
- [ ] 按 mutation 类型执行字段级校验，不擅自升级为完整配置校验。
- [ ] 校验成功后检查 draft_version 加一不溢出。
- [ ] 候选草稿和新 draft_version 原子提交。
- [ ] 根据提交后状态发布完整编辑快照，再发布 Idle 并完成 DraftModified 响应。
- [ ] 失败时草稿、版本、Presentation 和快照均保持不变。
- [ ] 修改草稿不清除已有测试 Presentation。

### 3.5 全部 DraftMutation GUI 操作

- [ ] 修改方案名称；
- [ ] 插入 `color_mean_match` 阶段；
- [ ] 删除阶段；
- [ ] 移动阶段；
- [ ] 启用或禁用阶段；
- [ ] 替换阶段定义；
- [ ] 替换阶段参数；
- [ ] 设置 AlwaysPass、AlwaysFail 或 Expression 判定规则。

GUI 创建 StageId 时必须符合 `[a-z][a-z0-9_]{0,63}` 且在当前草稿唯一；App Controller 仍独立校验。

### 3.6 GUI 单修改在途约束

- [ ] 同一时间最多发送一个 ModifyDraft。
- [ ] 发送后禁止下一次草稿编辑，但不阻塞快照接收和界面刷新。
- [ ] 成功后同时等待可靠 DraftModified(version) 和版本不低于该值的编辑快照。
- [ ] 不假定响应与快照谁先到达。
- [ ] 失败后以未改变的当前快照恢复编辑。
- [ ] command_status 不代替上述可靠响应和版本观察条件。
- [ ] 本地表单临时输入与已提交 DraftConfigSnapshot 明确分离。

### 3.7 ValidateDraft

- [ ] 只在 EditMode 执行。
- [ ] 对命令处理时的当前草稿执行完整静态校验。
- [ ] 遇到首个错误返回带 ConfigLocation 和稳定 code 的 ConfigInvalid。
- [ ] 成功返回 DraftValid。
- [ ] 不构建 Plan，不修改草稿、版本、文件或 Presentation。
- [ ] GUI 按结构化位置定位字段，不解析 diagnostic 决定控件。

### 3.8 StartTestInspection

严格按规约错误顺序：

- [ ] 先确认 EditMode；
- [ ] 对当前草稿执行完整校验；
- [ ] 构建本次命令专用不可变临时 Plan；
- [ ] 固定当前 ModeSessionId；
- [ ] 从 Store 固定最新 Frame；
- [ ] 以 Test 类型向 Actor 提交申请；
- [ ] 依次可能返回 ConfigInvalid、NoFrame、Busy；
- [ ] Accepted 后临时 Plan 只由任务相关持有者继续持有；
- [ ] 申请拒绝时释放临时 Plan 和 Frame 引用；
- [ ] 后续草稿修改不影响已接受测试任务；
- [ ] 结果 Presentation 明确由 metadata.inspection_kind 标识为 Test。

完整校验成功后构建失败直接 panic。

### 3.9 SaveDraft 原子事务

提交前：

- [ ] 对当前草稿执行完整校验；
- [ ] 实际构建一次完整 Plan，作为保存成功前提；
- [ ] 计算并检查新 revision 和新 draft_version 均不溢出；
- [ ] 使用新 revision 生成待保存配置；
- [ ] 按固定格式完整序列化。

文件事务：

- [ ] 在原文件同一替换语义所需位置创建唯一临时文件；
- [ ] 完整写入并关闭临时文件；
- [ ] 以原子替换方式覆盖原配置路径；
- [ ] 将失败稳定区分为 Serialize、WriteTemporaryFile、ReplaceOriginal；
- [ ] 失败时清理临时资源，保持原文件和内存已提交版本不变；
- [ ] 不检测编辑期间的外部文件修改，不执行隐式合并。

提交后：

- [ ] 原子替换成功后，提交草稿的新 revision 和新 draft_version；
- [ ] 从同一提交后的草稿发布完整编辑快照；
- [ ] 发布 Idle 后完成 DraftSaved 响应；
- [ ] 保存用 Plan 在命令结束时释放，不进入 EditMode；
- [ ] 保存不清除已有 Presentation。

v1 不要求额外 fsync 或掉电持久性保证。

### 3.10 编辑 GUI

- [ ] 显示路径、scheme_id、revision、name 和 draft_version。
- [ ] 显示完整阶段列表，支持插入、删除、移动和启停。
- [ ] 直接硬编码 v1 唯一标准算子 `color_mean_match` 的参数表单。
- [ ] 表单覆盖 ROI、目标 HSV 和容差全部 Float64 字段。
- [ ] 不实现通用注册表查询或描述符驱动表单。
- [ ] 提供 AlwaysPass、AlwaysFail 和结构化 Expression 编辑能力。
- [ ] 提供校验、测试检查、保存和返回 Home 操作。
- [ ] 显示字段级/完整校验错误、保存阶段错误和测试检查结果。
- [ ] 测试结果、生产结果在展示上可明确区分。
- [ ] GUI 表单校验只改善交互，App Controller 仍是有效性判定边界。

## 4. 测试要求

### 4.1 EditMode 与版本测试

- [ ] 进入 EditMode 发布 draft_version = 0 的完整快照；
- [ ] ModifyDraft 成功递增一次，失败不递增；
- [ ] SaveDraft 成功同时递增 revision 和 draft_version；
- [ ] 版本冲突不执行 mutation；
- [ ] 溢出进入致命路径；
- [ ] 旧快照无法修改当前草稿。

### 4.2 Mutation 测试

- [ ] 每个变体经过 App Controller 命令边界；
- [ ] 一次命令只提交一个 mutation；
- [ ] 字段级成功但完整校验失败的草稿可继续编辑；
- [ ] StageId 在移动、启停、参数和算子替换后不变；
- [ ] Presentation 不因修改、校验或保存被清除。

### 4.3 保存事务测试

- [ ] 有效保存后磁盘、内存草稿和快照 revision 一致；
- [ ] Serialize、临时文件写入和替换失败分别分类；
- [ ] 各失败点保持原文件、revision 和 draft_version 不变；
- [ ] 临时 Plan 不进入 EditMode；
- [ ] 保存结果可由严格读取器重新读取并完整校验；
- [ ] 输出字节形式符合固定格式。

### 4.4 测试检查集成测试

- [ ] 未保存修改参与测试检查；
- [ ] 测试任务固定命令时草稿构建的 Plan 和最新 Frame；
- [ ] 后续修改或保存不影响在途任务；
- [ ] InvalidMode、ConfigInvalid、NoFrame、Busy 顺序正确；
- [ ] ReturnHome 后旧测试事件被过滤。

### 4.5 GUI 观察顺序测试

- [ ] 响应先到、快照后到；
- [ ] 快照先到、响应后到；
- [ ] 最新值跳过目标版本但到达更高版本；
- [ ] ModifyDraft 失败恢复；
- [ ] 在途期间无法发送第二次修改。

## 5. 交付物

- EditMode、DraftConfigSnapshot 和编辑命令；
- 完整 DraftMutation App Controller 集成；
- ValidateDraft、StartTestInspection 和 SaveDraft；
- 原子文件替换事务；
- v1 专用编辑 GUI；
- 编辑、测试和保存端到端测试。

## 6. 完成标准

- 用户可进入编辑模式并修改完整配置草稿；
- draft_version 协议在响应和快照乱序时仍正确；
- 未保存草稿可以执行测试检查；
- 有效草稿可以原子保存，失败不产生部分提交；
- 编辑 GUI 只硬编码规约允许的唯一算子；
- 返回 Home 后草稿资源释放，旧测试事件不能污染后续模式。

## 7. 非目标

- 不实现通用算子发现或描述符驱动表单；
- 不实现另存为、方案克隆或 scheme_id 修改；
- 不实现文本表达式 DSL；
- 不实现配置热重载、外部修改检测或冲突合并；
- 不实现自动保存和保存重试。

## 8. 主要参考规约

- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
