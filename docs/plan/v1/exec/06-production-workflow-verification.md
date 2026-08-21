# 阶段 6：App Controller 与生产模式闭环验证记录

## 1. 验证范围与边界

本记录对应 `docs/plan/v1/06-production-workflow.md` 的实施范围、测试要求、交付物和完成标准，并执行阶段 6 执行计划步骤 8。自动门禁由本步骤在 Nix 开发环境中实际执行；GUI 与真实摄像头证据仅记录用户手工返回结果，未使用自动点击、截图识别、虚拟 compositor 或其他 GUI 自动化。

本步骤不处理用户报告的双实例 panic 与预览闪烁，两问题已移入后续改进计划、不纳入 v1 完成范围；返工仅修正失败相关测试的观察顺序与资源存活断言，未修改生产实现。阶段 6 不包含 EditMode、配置保存、热重载、自动检查、历史结果、多摄像头、摄像头恢复或阶段 8 的完整优雅关机协调。

## 2. 用户手工 GUI 与摄像头证据

### 2.1 实际环境与总体结果

- 用户已在 `nix develop .` 环境中运行 `cargo run --bin true-strike`。
- 用户报告启动后基本正常、无阻塞，Home/Production 主要流程可操作。
- 该证据没有逐项覆盖执行计划要求的全部 GUI 项目，因此不得据此宣称完整 GUI 手工验收通过。

### 2.2 手工验收逐项记录

| 手工验收项 | 用户实际证据 | 结论 |
| --- | --- | --- |
| 启动进入 Home，持续采集时界面可操作 | 用户称启动后基本正常、无阻塞，Home/Production 主要流程可操作 | 手工通过（总体操作性） |
| 文件对话框打开、取消、选择及候选路径仅在 Home | 未逐项明确确认取消行为、选择行为和候选路径边界 | 证据未完整 |
| 首帧前无预览及 NoFrame | NoFrame 未手工复现 | 未手工复现；依赖自动化测试，项目级自动门禁已通过 |
| 预览持续更新、允许跳帧且无积压/增长延迟 | GUI 摄像头预览在空白和实时图像间反复闪烁 | 已明确归因：单帧 RGBA 超过 iced 0.14 wgpu 后端 2 MiB 同步上传阈值，异步上传期间无可绘制内容；v1 以 960×540 缩放规避并确认闪烁消失 |
| 有效配置进入 ProductionMode并显示 scheme_id、revision、name | Production 主要流程可操作，但用户未逐项确认全部方案字段 | 证据未完整 |
| Pass、Fail、测量、执行错误、关联检查 Frame | 用户确认可以展示包括 Fail 在内的关键信息；未明确声称 Pass、关联检查 Frame及每类执行错误均已验证 | 部分手工证据；完整结果展示未确认 |
| NoFrame、Busy、配置读取错误、ConfigInvalid、执行错误可区分 | 配置读取错误与 ConfigInvalid 可区分；NoFrame、Busy 未复现；每类执行错误未明确确认 | 配置错误分类手工通过；其余证据未完整/未复现 |
| Return Home 清除配置/Plan 展示、Presentation、本地提示，旧结果不恢复 | 用户确认 Return Home 后信息正确清除 | 手工通过（用户所观察的信息清除）；未获得各内部资源逐项手工证据 |
| Camera、Inspection、Command 状态文案可理解且界面不冻结 | 用户称基本正常且无阻塞，但未逐项确认所有状态文案 | 无阻塞手工通过；状态文案证据未完整 |

### 2.3 手工发现缺陷

1. 同时启动两个实例时，第二个实例发生 panic：

   ```text
   thread tokio-rt-worker panicked at src/app_controller/actor.rs:128:14: app controller dropped startup confirmation: RecvError(())
   ```

   状态：已移入后续改进计划，不纳入 v1 完成范围；后续版本实施时必须重新设计、测试和验收。
2. GUI 摄像头预览曾在空白和实时图像间反复闪烁。归因：摄像头输出为 1280×720 RGB8，原实现每次刷新将完整图像转换为新的 RGBA `iced::image::Handle`；单帧 RGBA 为 3,686,400 字节，超过 iced 0.14 wgpu 后端的 2 MiB 同步上传阈值，新纹理异步上传期间没有可绘制内容，导致预览在空白和实时图像间闪烁。v1 已将实时预览缩放到最大 960×540，对应 RGBA 为 2,073,600 字节，低于该阈值；GUI 验证确认闪烁消失，该缩放仅用于 v1。

   状态：已移入后续改进计划，不纳入 v1 完成范围；后续版本采用持久 GPU 纹理承载实时预览，实施时必须重新设计、测试和验收。

## 3. 阶段范围验收矩阵

| 阶段范围 | 自动化/手工证据 | 实际结论 |
| --- | --- | --- |
| Scheme Manager：Open/Read/Decode/Validate/Build、错误分类、无缓存及独立阻塞环境 | 全目标测试中 manager、codec、validation、plan 相关测试通过；用户确认配置读取错误与 ConfigInvalid 可区分 | 自动与手工分类证据通过 |
| Starting → Running、CameraCapturing 后 Home、启动不等待首帧 | `startup::starting_then_running_home_without_waiting_for_a_frame` 在本次测试运行中通过；用户启动可用 | 自动定向用例通过、手工基本通过 |
| Home/ProductionMode 互斥资源与 App Controller 唯一所有权 | state、snapshot、controller 对应用例通过；类型边界参与 Clippy/build | 自动证据通过 |
| 应用命令 FIFO、Executing → 领域提交 → Idle → 响应 | commands 和 scheme_wait 对应用例通过 | 自动证据通过 |
| 进入生产模式的全有或全无与异步等待 | enter_production、scheme_wait、manager 用例在本次运行中通过；用户称 Production 主要流程可操作 | 自动定向用例及部分手工证据通过 |
| 生产检查固定会话、Plan、Frame；NoFrame/Accepted/Busy | inspection 对应用例在本次运行中通过；NoFrame、Busy 未手工复现 | 自动定向用例通过；手工证据不完整 |
| InspectionEvent 当前会话过滤与 Presentation 更新 | events 对应用例在本次运行中通过 | 自动定向用例通过；未获得逐类完整手工证据 |
| ReturnHome 先提交 Home、释放资源、旧事件隔离、旧任务 Busy | 用户确认信息正确清除；修正观察顺序后的 `return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` 定向及全目标测试通过 | 手工与自动证据通过 |
| AppViewSnapshot 替换语义、状态组合和响应/Frame 分离 | snapshot 用例通过；ReturnHome 测试明确保留旧快照并证明其可延长 Presentation/Frame 物理存活，释放旧快照后 Weak 才失效 | 自动证据通过 |
| Home/Production GUI、状态/错误/结果展示和实时预览 | 主要流程可操作，配置读取错误与 ConfigInvalid 可区分，Return Home 信息清除；预览闪烁已归因并经 960×540 缩放规避，多个项目未明确确认 | 部分手工通过，完整 GUI 验收未通过（手工证据缺口） |
| 正式组件组合与无 GUI 端到端自动化 | 全目标 build 通过；185 项库测试、22 项集成测试、3 项 example 参数测试全部通过，其余目标 0 项 | 自动门禁通过 |

## 4. 测试要求、交付物与完成标准核对

### 4.1 测试要求

- App Controller 状态、投影与响应测试：ReturnHome 定向测试及 185 项库测试全部通过。原失败属于测试观察顺序缺陷：进入 Production 后未先消费既有 watch 版本，后续 `changed()` 可立即返回旧变化，导致检查事件仍在队列中且持有 Frame；并非 ReturnHome 实现未释放资源。
- 修复后的测试先以 `borrow_and_update()` 建立明确观察屏障，再等待 Presentation 快照；取消探针确认最新快照已为 Home，同时显式保留的旧不可变快照仍可延长 Frame 存活；释放旧快照后 Weak 才失效。未使用 sleep，未放宽资源释放断言。
- 集成测试：camera_actor 1、config_codec 7、config_domain 5、inspection_actor 1、inspection_core 5、production_workflow 1、support_tools 2，共 22 项集成测试全部通过；另有 example 参数测试 3 项通过。
- 手工 GUI 验收：主要流程基本可操作，配置错误分类及 Return Home 信息清除得到用户确认；预览闪烁已明确归因并经 960×540 缩放规避；NoFrame、Busy、Pass、关联 Frame、每类执行错误、文件对话框取消、方案字段和所有状态文案证据不完整。因此 4.4 不完整通过。

### 4.2 交付物

- Scheme Manager、App Controller、应用命令、Home/ProductionMode、AppViewSnapshot、Home/Production iced GUI 与预览均参与全目标 Clippy 和 build，二者通过。
- 生产模式自动化验收完整通过；手工验收结果仍存在已记录缺陷和证据缺口，自动门禁不替代手工验收。

### 4.3 完成标准

| 完成标准 | 结论 |
| --- | --- |
| 真实应用完成生产模式首个端到端闭环 | 主要流程可操作，但完整逐项 GUI 证据不足，不能完整确认 |
| App Controller 是模式状态唯一所有者 | 类型/测试和构建证据支持；本次 Clippy/build 通过 |
| 检查固定最新 Frame 和当前生产 Plan | 对应自动用例及全测试门禁通过 |
| GUI 不阻塞采集或执行，且不依赖投影确认命令完成 | 用户称无阻塞；预览闪烁已归因并经 960×540 缩放规避；完整手工验收未通过（证据缺口） |
| Return Home 不等待取消，旧会话不污染新模式 | 信息清除获手工确认；修正观察顺序后的专门自动测试通过 |
| 配置和运行错误按规约分类展示 | 配置读取错误与 ConfigInvalid 已确认；每类执行错误未明确确认，证据不完整 |

项目级自动完成标准已满足；双实例 panic 与预览闪烁已移入后续改进计划、不纳入 v1 完成范围（状态与归因见 2.3）；手工证据仍不完整，阶段 6 的完整 GUI 手工完成标准仍未满足。

## 5. 项目级自动门禁（实际执行）

返工定向验证：`env -u LD_LIBRARY_PATH nix develop --command cargo test --lib app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` 通过，1/1。首次格式检查发现测试代码需要 rustfmt，执行 `env -u LD_LIBRARY_PATH nix develop --command cargo fmt` 后，以下五条正式步骤 8 门禁重新执行并全部通过。

| 命令 | 实际结果 |
| --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过；退出码 0，无输出 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过；退出码 0，dev profile 完成，无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过；退出码 0。库测试 185 项、集成测试 22 项、example 参数测试 3 项，共 210 项通过，0 失败、0 忽略；main 与其余 example 目标亦通过 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过；退出码 0，dev profile 完成 |
| `git diff --check` | 通过；退出码 0，无输出 |

四条 Cargo 命令均按计划使用 `env -u LD_LIBRARY_PATH nix develop --command`，没有使用直接 Cargo 命令替代。自动门禁不能替代 GUI 和真实摄像头手工验收。

## 6. 偏差、阻塞项、残余风险与范围确认

### 6.1 偏差

- 无范围扩大。返工仅修正失败相关的阶段 6 ReturnHome 测试观察顺序与资源存活断言，并更新本验证记录；未修改生产实现；双实例 panic 与预览闪烁已移入后续改进计划，不纳入 v1 完成范围。
- 用户实际是在 `nix develop .` 环境中直接运行 `cargo run --bin true-strike`；本记录未将其改写为外层 `env -u LD_LIBRARY_PATH nix develop --command` 形式。
- 手工证据不完整，故没有宣称完整 GUI 手工验收通过。

### 6.2 阻塞项

- 项目级自动门禁无阻塞项。
- 双实例 panic 与预览闪烁已移入后续改进计划，不纳入 v1 完成范围，不再阻塞 v1 完成。
- 文件对话框取消、方案字段、所有状态文案、NoFrame、Busy、Pass、关联检查 Frame 和每类执行错误缺少完整或明确手工确认。

### 6.3 残余风险

- 双实例启动时第二实例 panic；已移入后续改进计划，不纳入 v1 完成范围。
- 摄像头预览曾反复闪烁；归因：单帧 RGBA 超过 iced 0.14 wgpu 后端 2 MiB 同步上传阈值；v1 以 960×540 缩放规避并确认闪烁消失；已移入后续改进计划，不纳入 v1 完成范围。
- 未手工复现 NoFrame、Busy，且结果展示与状态文案证据不完整。
- 窗口关闭仅视为进程退出行为。本阶段没有实现或验收阶段 8 完整优雅关机，绝不据此宣称 `ShuttingDown → Terminated` 已完成。

### 6.4 范围与工作树

本步骤修改失败相关测试 `src/app_controller/actor.rs` 并更新 `docs/plan/v1/exec/06-production-workflow-verification.md`；未修改生产实现、核心规约、阶段计划或既有验证记录，未修改或暂存用户未跟踪的 `docs/plan/v1/exec/06-production-workflow-execution.md`；未提交或暂存任何文件。
