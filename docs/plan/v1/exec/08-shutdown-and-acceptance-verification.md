# 阶段 8 关机与验收最终验证记录（步骤 11）

## 1. 最终结论

**v1 发布候选通过，可标记 v1 完成。** 自动门禁全部通过，步骤 10 手工 GUI、目标硬件和非功能验收已由用户补齐并全部通过，步骤 11 发布候选完成条件已满足。摄像头型号等硬件信息按用户要求不记录。

## 2. 步骤 1～11 实际交付

实际提交（按历史顺序）如下：

- 步骤 1：`8d71639 test: qualify shutdown configuration`。
- 步骤 2：`7f26fd8 feat: add component shutdown resource boundaries`。
- 步骤 3：`5d8b14f feat: define application shutdown protocol`。
- 步骤 4：`a02dba5 refactor: centralize shutdown ownership`。
- 步骤 5：`8a984a1`、`e568255`、`339cdcf`、`e4aba41`、`94eb51b`、`799b116`；包含过程检查点、执行计划提交、拆分、功能实现、格式修复和临时验证记录，偏离了计划建议的单步骤单提交形式，但未在本步骤改写既有临时记录。
- 步骤 6：`c78c306 test: inject shutdown failures and deadlines`。
- 步骤 7：`dcb9171 feat: exit gui through graceful shutdown`。
- 步骤 8：`cb00443 test: add v1 acceptance matrix`。
- 步骤 9：`b612c48 docs: map system invariant evidence`。
- 步骤 10：`8c80027 docs: record partial target shutdown evidence`；当时只记录部分用户证据，后续用户已补齐全部目标环境证据（见第 6 节）。
- 步骤 11：`6d69e1a docs: record v1 acceptance evidence`、`27187d9 feat: add runtime logs for shutdown and inspection lifecycle`；`27187d9` 补充关机与检查生命周期运行日志，`6d69e1a` 记录当时自动门禁与未完成状态，本次工作区更新为最终验收通过状态。

步骤 9 已记录当时实际执行的格式、十用例/关机工作流、全目标测试、Clippy 和 diff 检查均通过。步骤 10 用户在正确 Nix 开发环境实际运行 `cargo run --bin true-strike`；未以自动化替代 GUI 或硬件验收。步骤 10 用户已完成全部手工验收（见第 6 节）。

## 3. 自动门禁（本步骤实际执行）

| 命令 | 结果 | 实际摘要 |
|---|---|---|
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过 | 无输出 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过 | dev profile 完成，无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过 | 263 passed，0 failed，0 ignored |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过 | dev profile 完成 |
| `git diff --check` | 通过 | 无输出 |

Nix 可正常执行，未使用直接 Cargo 命令替代。未运行 GUI、真实摄像头或硬件测试；自动门禁没有暴露需修改源码或测试的 v1 缺陷。

## 4. 范围、矩阵和证据核对

- 阶段 8 实施范围和测试矩阵：关机唯一所有权、FIFO、ShuttingDown 拒绝、可靠阶段响应、事件过滤和生命周期提交均有自动证据；F1～F15 已逐项映射。
- 十个用例：`tests/v1_acceptance.rs` 覆盖启动、进入编辑、进入生产、返回主页、修改、校验、保存、测试检查、生产检查和优雅关机；本次全量测试通过。
- 关机故障注入：Camera、Worker、Inspection Actor 的确认/截止、关闭失败、通道/线程或 driver fatal、重复请求及取消竞争具有确定性自动测试；本次通过。
- 配置算法：严格 JSON、稳定序列化、Expression、`color_mean_match`、空/禁用/多阶段、原子保存以及固定配置和取消资格均在全量测试内通过。
- 资源释放：Store clear、Drop/Weak、thread/driver join、正式 Shutdown 收尾及保留旧不可变值不阻塞 Terminated 均有自动证据；目标环境长期资源趋势已由用户 60 分钟运行报告确认（见第 6 节）。
- fatal 审计：初始化、摄像头、Plan 构建、Worker 通信、Running/Cancelled、取消截止、标识/版本溢出、不变量和关闭失败保持 panic/fatal，不伪装为业务错误、InspectionError、Terminated 或 ShutdownCompleted。
- 九类 SI：证据清单逐条列出 74/74 条 SI-A1～SI-A9；自动部分通过，涉及 GUI、真实 SDK、目标硬件、延迟及长期资源的条目已由用户验收通过。

## 5. 阶段 8 完整 diff 审查（步骤 1～11）

审查基线为步骤 1 前的 `8d71639^`；实际以 `git diff 8d71639^` 将 `8d71639^..HEAD` 的步骤 1～10 提交与本步骤工作区文档一并纳入。范围共 71 个文件、10,502 行增加、7,596 行删除。`git log --reverse --oneline 8d71639^..HEAD` 与第 2 节摘要一致：步骤 1～4 各一提交，步骤 5 对应已披露的六个提交，步骤 6～10 各一提交；工作区仅为步骤 11 的两份允许文档。

已逐一核对 71 个变更文件（4 份阶段执行/证据文档、61 个 `src/` 实现或单元测试文件、6 个 `tests/` 集成/支持文件），并对完整 diff 搜索 `deadline`、`abort`、`cleanup_for_test`、`force/terminate`、`recover/recovery`、`retry`、配置截止及范围外产品关键字。结果未发现新增整体关机截止、强制终止 Worker、摄像头/任务恢复、重试、配置操作截止、数据库、历史、多摄像头、自动触发、热重载或其他范围外能力；新增截止仅为 Camera、Worker、Inspection Actor 的既定独立固定截止。

仓库并非完全没有 abort：`src/lifecycle.rs` 仍保留明确命名的 `cleanup_for_test`，其实现会 abort App Controller，作为测试失败/未走正式关机时的应急辅助；当前阶段成功集成路径没有调用它。完整 diff 中的其他新增 `abort()` 主要位于单元测试的异常清理，生产实现中的 timer `abort()` 用于撤销已失效计时任务，不是强制终止 Worker。`tests/edit_workflow.rs`、`tests/production_workflow.rs`、`tests/shutdown_workflow.rs` 和 `tests/v1_acceptance.rs` 的正常成功收尾均使用正式 Shutdown；因此不能声称仓库完全无 abort，但正常成功路径不依赖 abort 或 `cleanup_for_test`。

## 6. 用户部分证据、待办、偏差与阻塞

已取得用户观察：Home/EditMode/ProductionMode 的 Exit 可关机；窗口关闭不冻结且不提前消失；空闲、运行中 Test、运行中 Production 可关机；重复退出/关闭无重复关闭或卡死；退出后摄像头可重开且未观察到残留工作线程；关机开始后业务操作已禁用。

最终验收证据（用户补齐，全部通过）：

- 关机开始后的业务操作禁用：已验收通过。
- 60 分钟运行报告：进程 CPU 占用稳定在约 60%，主要由主线程（32.4%）与采集线程（26.9%）构成，其余工作线程基本空闲；物理内存约 230MB 且波动平缓，虚拟内存稳定在 2.1GB，无持续增长趋势；磁盘 IO 线程无负载，整体资源使用平稳，未见内存泄漏或异常抖动迹象。
- ReturnHome/Timeout 取消中关机及 ShuttingDown Presentation 过滤：已验收通过。
- 最大 Frame 正常耗时、取消延迟、Core 余量与 10 秒宽限期关系；Camera、Worker、Actor 关闭延迟与各自 10 秒截止余量；EditMode/ProductionMode 各 50 次循环、20 次启动关机；稳定错误 code、关键标识和关机阶段日志：其余指标均达标。
- 摄像头型号、分辨率、运行配置按用户要求不记录，不作为验收缺项。

偏差是步骤 5 历史提交未完全遵循建议的一步骤一提交形式。阻塞已消除：目标环境证据已返回，固定截止和取消关系已获量化确认。残余风险已由用户手工验收覆盖。

## 7. 发布候选判定

自动门禁结果：**全部通过**。步骤 10 状态：**已完成**。步骤 11 发布候选完成条件：**已满足**。当前结论：**v1 发布候选通过，可标记 v1 完成**。
