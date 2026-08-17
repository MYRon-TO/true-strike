# 阶段 6：App Controller 与生产模式闭环

## 1. 阶段目标

实现 App Controller、Scheme Manager、应用启动、Home/ProductionMode 和最小 iced GUI，形成 v1 第一个完整可用闭环：选择配置文件、进入生产模式、持续预览、手动发起检查并展示结果。

编辑模式和完整优雅关机分别留到阶段 7、8。

## 2. 前置条件

- 阶段 3 可从有效配置构建不可变 Plan 并执行检查；
- 阶段 4 的 Worker、Inspection Actor、领域事件和投影可用；
- 阶段 5 的 Camera Actor 和 Latest Frame Store 可用；
- 配置 codec、结构化错误及时间/ID 基础已完成。

## 3. 实施范围

### 3.1 Scheme Manager

- [ ] 实现读取路径、打开文件、读取字节、严格 Decode、完整校验和 Plan 构建。
- [ ] 将 Open、Read、Decode 失败映射为稳定 ConfigLoadFailed phase。
- [ ] 将形成内存配置后的首个静态错误映射为 ConfigInvalid。
- [ ] 完整校验成功但 Plan 构建失败进入致命错误路径。
- [ ] Scheme Manager 不持有 AppState、当前路径、当前配置或当前 Plan。
- [ ] 可能阻塞的读取、解析、校验和构建在独立执行环境中执行。
- [ ] App Controller 异步等待时可处理 InspectionEvent 和发布快照，但不得处理后续应用命令。
- [ ] v1 不为 Scheme Manager 操作设置超时或隐式重试。

保存事务在阶段 7 完成。

### 3.2 应用生命周期和启动

- [ ] 实现 Starting、Running、ShuttingDown、Terminated 的类型和守卫。
- [ ] 本阶段完整实现 Starting → Running；关机步骤在阶段 8 补齐。
- [ ] 初始化固定注册表、Store、Worker、Inspection Actor、Camera Actor、App Controller 和发布边界。
- [ ] 启动 Camera Actor，并等待 CameraCapturing 响应。
- [ ] Camera 已 Capturing 后，在同一启动成功边界提交 Home 与 Running。
- [ ] 启动完成不等待首帧；首帧前预览为空，检查可返回 NoFrame。
- [ ] 任一组件初始化失败按 v1 致命错误处理。

### 3.3 AppState 与模式资源

- [ ] 实现 Home 和 ProductionMode 的互斥状态。
- [ ] Home 不持有文件选择结果、配置路径、配置、Plan、Presentation 或 ModeSessionId。
- [ ] ProductionMode 持有新 ModeSessionId、路径、已加载配置、不可变生产 Plan 和可选 Presentation。
- [ ] App Controller 是 ApplicationLifecycle、AppState 和模式资源的唯一领域所有者。
- [ ] GUI、Scheme Manager 和 Actor 不持有或自行转换 AppState。

### 3.4 应用命令串行边界

- [ ] 实现命令队列和一次性可靠响应。
- [ ] 当前命令未完成时，后续命令保持排队，不得越过。
- [ ] 生命周期守卫先于 AppState 守卫。
- [ ] 模式不匹配返回 InvalidMode，且不执行命令内容。
- [ ] 实现 command_seq 和 `Executing(operation) / Idle` 最新值投影。
- [ ] 开始命令先发布 Executing；结束时先提交领域变化，再发布 Idle，最后完成响应。
- [ ] command_status 只用于展示，不作为命令成功或完成依据。

### 3.5 进入生产模式

- [ ] GUI 在 Home 本地选择文件，路径只作为命令输入。
- [ ] Home 中处理 EnterProductionMode 时，在状态外读取、校验并构建 Plan。
- [ ] 准备期间仍保持 Home，临时资源不进入 AppState。
- [ ] 全部成功后生成新 ModeSessionId 并一次性提交 ProductionMode。
- [ ] 从已提交状态生成并发布生产屏幕快照，再发布 Idle 并完成响应。
- [ ] 失败时释放临时配置和 Plan，保留 Home。
- [ ] ProductionMode 运行期间不自动重新读取配置。

### 3.6 发起生产检查

严格按顺序：

- [ ] 先验证当前模式为 ProductionMode；
- [ ] 固定当前 ModeSessionId；
- [ ] 取得生产 Plan 的独立共享引用；
- [ ] 从 Store 读取并固定最新 Frame；
- [ ] 无帧时返回 NoFrame，不联系 Actor；
- [ ] 提交 Production 类型申请；
- [ ] Actor Busy 时返回携带 active_metadata 的 Busy；
- [ ] Accepted 时将 metadata 作为可靠命令响应返回。

App Controller 不缓存 active inspection_id，也不从投影推断 Actor 是否会接受。

### 3.7 InspectionEvent 处理

- [ ] App Controller 在其串行边界处理领域事件。
- [ ] 只在 Running、当前为业务模式且 ModeSessionId 匹配时接纳事件。
- [ ] Completed/Failed 从 Presentation.metadata 取得会话标识。
- [ ] TimedOut 从事件 metadata 取得会话标识。
- [ ] 通过过滤的 Completed/Failed 原子替换当前 ProductionMode Presentation。
- [ ] TimedOut 不替换已有 Presentation。
- [ ] 被过滤事件整体释放，不恢复旧模式或任务状态。
- [ ] 请求响应、关机等待和关闭确认不套用模式事件过滤。

### 3.8 ReturnHome

- [ ] Home 中幂等成功，不发送取消。
- [ ] ProductionMode 中先记录被关闭 ModeSessionId。
- [ ] 提交 Home 并释放配置、Plan 和 Presentation 等模式资源。
- [ ] 再无条件发送该会话的 ReturnHome 取消通知。
- [ ] 不查询 Actor 投影，不等待取消完成。
- [ ] Home 提交后到达的旧会话事件必须被过滤。
- [ ] 旧任务未终止时允许进入新模式，但检查状态展示 BusyWithPreviousSession。

### 3.9 AppViewSnapshot

- [ ] 实现 lifecycle、screen、camera_status、inspection_status、command_status 的不可变快照。
- [ ] Screen 与生命周期/AppState 严格一致。
- [ ] App Controller 将领域状态和 Actor 投影纯组合，不产生组合副作用。
- [ ] 快照采用替换式最新值发布，GUI 可跳过中间值。
- [ ] 可靠命令结果和高频预览 Frame 不进入快照。
- [ ] Actor 非 Idle 且会话不匹配或当前 Home 时组合为 BusyWithPreviousSession。
- [ ] GUI 不长期借用 AppState，只持有本地最新快照。

### 3.10 iced Home 与生产界面

- [ ] Home 提供文件选择和进入生产模式操作。
- [ ] 文件对话框状态与候选路径只存在于 GUI 本地。
- [ ] Production 页面显示方案标识、修订号和名称。
- [ ] GUI 按自身刷新节奏读取 Store，并最多持有一个预览 Frame。
- [ ] 将规范 RGB8 转换为 iced 可展示图像，不修改 Frame。
- [ ] 展示 Camera、Inspection 和前台命令状态。
- [ ] 提供生产检查和返回 Home 操作。
- [ ] 展示 Pass/Fail、测量、执行错误及关联检查 Frame。
- [ ] GUI 不直接访问 Camera Actor、Inspection Actor 或 Core。
- [ ] GUI 以可靠响应处理一次性成功/失败提示。

## 4. 测试要求

### 4.1 App Controller 状态测试

- [ ] 启动边界和首帧前状态；
- [ ] Home → ProductionMode 成功及每种配置失败；
- [ ] InvalidMode 不执行命令内容；
- [ ] NoFrame 的处理顺序；
- [ ] Accepted/Busy 不建立第二检查状态；
- [ ] ReturnHome 幂等、资源释放和会话取消；
- [ ] 旧会话事件过滤和 BusyWithPreviousSession。

### 4.2 投影与响应测试

- [ ] Executing、领域提交、Idle、可靠响应的顺序边界；
- [ ] 快照通道跳过中间值不影响命令结果；
- [ ] Running/Cancelling 的同会话和异会话组合；
- [ ] Completed/Failed 替换 Presentation，TimedOut 不替换；
- [ ] 快照不借用 AppState，旧快照可独立存活。

### 4.3 集成测试

使用 FakeCamera 和内存/临时配置：

- [ ] 启动 → Home → ProductionMode → 检查 → 结果 → Home；
- [ ] 新帧发布后，已接受任务仍使用原固定 Frame；
- [ ] 配置文件变化不影响已进入 ProductionMode 的 Plan；
- [ ] 返回 Home 后旧事件不能恢复结果；
- [ ] 旧任务取消期间新会话检查返回 Busy。

### 4.4 手工 GUI 验收

- [ ] 目标摄像头持续预览且界面可操作；
- [ ] 中间帧被跳过，不出现预览积压；
- [ ] 可选择有效配置并完成生产检查；
- [ ] Pass、Fail、NoFrame、Busy 和配置错误可区分展示；
- [ ] 返回 Home 后生产资源和展示被清除。

## 5. 交付物

- Scheme Manager 读取/校验/构建边界；
- App Controller、应用命令、Home 和 ProductionMode；
- AppViewSnapshot 及投影组合；
- Home/Production iced GUI 与预览；
- 生产模式端到端自动化和手工验收结果。

## 6. 完成标准

- 真实应用可以完成生产模式首个端到端闭环；
- App Controller 是模式状态唯一所有者；
- 检查固定最新 Frame 和当前生产 Plan；
- GUI 不阻塞采集或执行，也不依赖投影确认命令完成；
- 返回 Home 不等待取消，旧会话不会污染新模式；
- 配置和运行错误按规约分类展示。

## 7. 非目标

- 不实现 EditMode、DraftMutation GUI 或保存；
- 不实现配置热重载；
- 不实现历史检查结果；
- 不在本阶段宣称优雅关机完成；
- 不增加自动生产检查触发。

## 8. 主要参考规约

- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Architecture.md`
