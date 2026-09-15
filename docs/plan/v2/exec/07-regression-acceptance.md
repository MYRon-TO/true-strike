# 阶段 7 执行计划：回归、性能与 v2 验收

## 1. 目的

本文件指导子智能体实施[阶段 7：回归、性能与 v2 验收](../07-regression-acceptance.md)。本阶段冻结 P0、P1 功能，不新增用户功能；工作重点是建立可追溯的规约与测试覆盖矩阵，补齐必要的自动化回归，复核既有轮廓资格证据，运行最终质量门禁，并形成 v2 发布证据。

参考工控机相关测试不再拆分详细执行步骤。用户已确认：提交 `a970bb5` 已在工控机上完成测试，运行状态良好且未发现异常；由于设备当前不在用户身边，原始测试数据未导出。该用户确认视为阶段 7 的参考工控机端到端、单次性能、取消、GUI 手工检查和 30 分钟连续运行验收已经完成。执行记录只能如实记录该结论、提交号和“无原始数据”，不得虚构环境参数、逐项测量值、资源曲线或操作流水。

## 2. 当前基线

计划编写时：

- 当前分支为 `pkg`；
- HEAD 为 `a970bb5a9a0ff2e05f9f2c77c706bc04a9a0f651`；
- 工作区干净；
- 阶段 6 执行日志已将 WU0～WU12 标记完成，最终 Reviewer 无阻塞发现，GUI 功能逻辑手工门禁通过；
- 当前 HEAD 在阶段 6 后还包含 GUI 重构、颜色提取调整、文档整理和 Nix 打包修正，因此阶段 7 必须以当前 HEAD 重新建立自动化证据，不能直接复用阶段 6 的全量测试结果；
- `OperatorRegistry::formal()` 已注册 `color_mean_match` 和 `shape_template_match`；
- 已提交轮廓资格报告保留首次 2/4 失败及唯一授权重试 4/4 通过的历史；`--group qualification` 执行额度已经消耗且入口永久关闭；
- 阶段 4 的参考设备资格曾由用户豁免；本阶段另有当前 HEAD `a970bb5` 的工控机整体测试完成确认；两项证据必须分别记录，不得互相改写；
- P2 阶段 8、9 尚未实施，不阻塞 v2 发布，阶段 7 只验证 P0、P1 不依赖这些能力。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的验收决策

### 3.1 工控机测试证据

对提交 `a970bb5`：

1. 用户提供的工控机测试结论按阶段 7 已完成证据记录；
2. 不要求重新制定或执行工控机测试计划；
3. 不要求用户补造未导出的明细、采样或资源曲线；
4. 发布证据必须明确说明数据来源是用户确认，原始数据未导出；
5. 不得把该结论改写成阶段 4 资格样本曾在工控机重新执行；
6. 若阶段 7 在 `a970bb5` 之后修改生产运行时代码、GUI、摄像头、打包依赖或性能相关配置，监督者必须先做影响判断：
   - 仅文档或测试代码变化不使该证据失效；
   - GUI 行为变化必须联系用户执行受影响的手工测试；
   - 摄像头、渲染、算法性能、资源生命周期或打包运行时变化必须停止并联系用户决定是否需要新的工控机验收或明确豁免；
   - 其他生产逻辑局部修复必须重新运行受影响自动化测试，并在发布证据中记录该工控机证据对应的仍是 `a970bb5`。

### 3.2 轮廓资格执行边界

1. 不得运行、恢复、复制或绕过：

```bash
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group qualification
```

2. 阶段 7 使用以下证据组合：
   - 已提交的首次资格失败和唯一授权重试 4/4 报告；
   - `--check-reports` 对冻结值、报告和清单的只读核对；
   - 当前代码对 committed synthetic 样本的生产路径回归；
   - 本机存在冻结 tuning 资产时，对 tuning 分组执行生产路径回归；
   - 当前 HEAD 的工控机整体测试完成确认。
3. 不得修改资格标签、冻结 ROI、模板身份、评分、推荐值或报告历史以制造通过结果。
4. 若 `--check-reports` 因本地 ignored manifest 缺失失败，不得重建、猜测或伪造本地清单；记录阻塞并联系监督者。

### 3.3 测试补齐原则

1. 先建立“要求 → 现有测试/证据 → 缺口”矩阵，再编写测试；
2. 已有测试足以证明要求时不得机械复制同类用例；
3. 大量测试按配置与表达式、颜色与轮廓、Actor 与并发、端到端流程四个工作单元拆分；
4. 并发测试不得使用不稳定 sleep 证明顺序、取消或资源释放；应使用门闩、受控通道、边界 hook、测试时钟或显式握手；
5. 资源释放使用引用计数、Drop 探针、线程/通道关闭确认或有界资源公式证明，不以单次进程内存快照替代确定性测试；
6. Worker 可以运行 GUI 纯状态、消息、几何和视图辅助自动化测试，但不得自行宣称新的 GUI 手工验收通过。

## 4. 交付物与记录位置

执行阶段使用以下稳定文件：

- 执行计划：`docs/plan/v2/exec/07-regression-acceptance.md`；
- 执行日志：`docs/plan/v2/exec/07-regression-acceptance-log.md`；
- 发布证据：`docs/plan/v2/acceptance/v2-release-evidence.md`；
- 既有轮廓资格报告：`docs/plan/v2/qualification/shape-qualification-report.md`；
- 既有轮廓样本说明：`docs/plan/v2/qualification/shape-samples.md`；
- 既有调参报告：`docs/plan/v2/qualification/shape-tuning-report.md`。

执行日志只记录基线、WU 状态、提交、验证结果、批准偏差、用户手工验收和遗留问题。发布证据保存最终覆盖矩阵、命令结果、资格引用、工控机确认、P2 状态和已知问题。不得把大量命令原始输出粘贴进计划文件。

## 5. 通用执行规则

每个 Worker 必须：

1. 只执行收到的 WU，不实施后续 WU；
2. 读取本计划、阶段 7 文件、指定正式规约和完成 WU 所需的直接依赖；
3. 先核对现有覆盖，再补最小必要测试；
4. 报告修改文件、测试新增或复用依据、验证结果、偏差、残余风险和阻塞；
5. 不创建子智能体，不提交代码；
6. 不修改执行开始前已有的无关改动；
7. 不运行 qualification 分组，不读取或提交未跟踪真实样本；
8. 不新增功能、配置字段、算子、表达式语法、自动容差或 P2 实现；
9. 遇到规约冲突、算法结果变化、公共接口扩张、资源上限变化、未批准产品决策或 GUI 运行时行为变化时停止并联系监督者；
10. 新建或修改的代码文件原则上不超过 500 行；测试按职责拆分；
11. 所有新增测试必须确定性、可独立复现，并明确对应阶段 7 矩阵项；
12. GUI 自动化测试不能替代用户手工测试。

生产代码默认不属于“补测试”WU。若测试发现缺陷，Worker 只提交最小复现和根因说明；监督者必须新增明确的缺陷修复 WU，规定范围、批准决策、影响验证和是否使工控机证据失效。不得让 Worker 顺手修复。

监督者按“接受、一次聚焦返工、重新规划、联系用户”裁决。只有通过当前 WU 验收标准后才能更新执行日志和提交。每个被接受的 WU 可以形成独立提交；互相紧耦合且单独状态不完整时延后至检查点提交。

## 6. 工作单元与依赖

```text
WU0 基线与记录初始化
  ↓
WU1 规约、范围与覆盖矩阵审计
  ├── WU2 配置、草稿与表达式回归 ──┐
  ├── WU3 颜色、轮廓与资格证据回归 ─┤ 可并行，文件不重叠时使用独立 worktree
  └── WU4 Actor、并发与资源回归 ────┘
                         ↓
              Reviewer 检查点 A
                         ↓
WU5 应用端到端与跨域集成回归
                         ↓
              Reviewer 检查点 B
                         ↓
WU6 最终门禁、发布证据与阶段收尾
                         ↓
                最终 Reviewer
```

WU2～WU4 只有在 WU1 明确缺口后才补测试；某一领域无缺口时，该 WU 可以只完成验证和证据登记，不为凑数量修改代码。并行执行必须使用独立 worktree，且不得同时修改同一测试支持文件或发布证据文件；执行日志和发布证据由监督者串行更新。

### 6.1 当前执行状态

| 项目 | 状态 | 证据 |
| --- | --- | --- |
| WU0 | 完成 | `653af99` |
| WU1 | 完成 | `eed5fb8` |
| WU2 | 完成 | `2deca78` |
| WU3 | 完成 | `fc4de10` |
| WU4 | 完成 | `7dd1913` |
| Reviewer 检查点 A | 通过 | Reviewer 对 WU2～WU4 无 blocker/major；监督者复验通过 |
| WU5 | 完成 | G5-1～G5-3 已关闭；GUI 纯逻辑与集成组合通过 |
| Reviewer 检查点 B | 通过 | 无 blocker/major；监督者范围核验通过，Latest Frame 确定性等待已加固 |
| WU6 | 完成 | WU6-A 门禁记录提交 `2b4c2d4`；WU6-B 收口提交 `07262b1` |
| 最终 Reviewer | 通过 | PASS，无 blocker/major；阶段 7 可最终接受，v2 P0/P1 可发布 |

## 7. 分步实施

### WU0：建立阶段 7 基线与记录

**目标**：确认当前 HEAD、工作区和前置阶段状态，创建执行日志与发布证据骨架，并重新运行当前开发环境的完整基础门禁。

**范围文件**：

- `docs/plan/v2/exec/07-regression-acceptance-log.md`（新建）；
- `docs/plan/v2/acceptance/v2-release-evidence.md`（新建）；
- 只读检查 `docs/plan/v2/exec/01-*` 至 `06-*` 日志；
- 只读检查 `docs/plan/v2/qualification/`；
- `Cargo.toml`、`Cargo.lock`、`flake.nix`。

**实施内容**：

1. 记录分支、完整 HEAD、工作区状态和阶段 1～6 日志完成状态；
2. 在日志中原样记录用户的 `a970bb5` 工控机测试确认及“原始数据未导出”；
3. 建立发布证据章节：范围/规约、自动化矩阵、轮廓资格、工控机确认、质量门禁、P2 状态、已知问题；
4. 运行格式、Clippy、全量测试、轮廓报告只读检查和 Nix 打包；
5. 任一基础门禁失败时停止，不进入 WU1；记录失败并由监督者决定缺陷 WU，不得把失败混入后续测试补齐。

**验证**：

```bash
git status --short --branch
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
nix build .#true-strike
git diff --check
```

`nix build` 产生的 `result` 符号链接不得提交；验证后移除或保持为明确未跟踪构建产物。

**验收标准**：基础门禁全部通过；qualification 未执行；日志和发布证据骨架存在；工控机结论准确且没有伪造明细；无关文件未变化。

---

### WU1：规约一致性、P0/P1 范围与现有覆盖审计

**目标**：把阶段 7 第 4、5、6、9、11 节要求逐项映射到正式规约、实现符号、现有测试或既有证据，形成后续 WU 的唯一缺口清单。

**范围文件**：

- `docs/core/Scope/v2.md`；
- `docs/core/Architecture.md`；
- `docs/core/Contract/ConfigFileFormat.md`；
- `docs/core/Contract/SchemeAndOperators.md`；
- `docs/core/Contract/Messages.md`；
- `docs/core/Contract/UseCases.md`；
- `docs/core/Contract/Resources.md`；
- `docs/core/Contract/ExecutionAndCancellation.md`；
- `docs/core/Contract/OperatorDescriptor.md`；
- `docs/core/Contract/SystemInvariants.md`；
- `docs/core/Operators/ColorMeanMatch.md`；
- `docs/core/Operators/ShapeTemplateMatch.md`；
- `docs/plan/v2/07-regression-acceptance.md`；
- `docs/plan/v2/acceptance/v2-release-evidence.md`；
- 只读检查 `src/` 与 `tests/` 中相关实现和测试。

**实施内容**：

1. 为 P0-1～P1-5 建立“范围条目 → 正式规约 → 实现 → 自动化/手工证据 → 状态”表；
2. 为阶段 7 自动化矩阵每一项登记现有测试函数或明确缺口；不得用“全量测试通过”代替逐项映射；
3. 核对稳定字段、错误码、单位、GUI 文本、固定 Frame、StageId、ModeSessionId、draft_version、候选所有权、Visualization 坐标和 Plan 身份；
4. 核对颜色和轮廓正式描述符与文档，包括参数字段顺序、DecisionField、测量、图元、取消值和资源上限；
5. 核对 P2-1～P2-3 未实施，且 P0/P1 不存在对单实例锁、摄像头部署配置或持久纹理的依赖；
6. 将缺口按 WU2、WU3、WU4、WU5 分类；缺口必须描述预期行为、现有证据不足点和建议测试位置；
7. 只允许修正文档中的明显笔误或实现已固定后的描述不一致。若实现与正式规约存在行为冲突，停止并提交监督者裁决，不得自行选择以代码或文档为准。

**验证**：

```bash
git diff --check
```

并人工检查覆盖矩阵不存在空泛的“已有覆盖”结论，每项均有具体路径、测试名、报告章节或用户确认。

**验收标准**：P0/P1、阶段 7 矩阵和 P2 状态均可追溯；WU2～WU5 无需自行决定测试范围；没有未裁决的规约冲突。

---

### WU2：配置、草稿与表达式自动化回归

**依赖**：WU1 完成。

**目标**：关闭配置/草稿和表达式矩阵中的真实缺口，不修改生产语义。

**主要范围**：

- `tests/config_codec.rs`；
- `tests/config_domain.rs`；
- `tests/edit_workflow_stage2.rs`；
- `src/scheme/*_tests.rs` 及其已有拆分测试目录；
- `src/gui/expression_tests.rs`；
- `src/gui/reference_candidates_tests.rs`；
- 仅在缺口需要时新增职责单一的测试文件。

**必须覆盖或登记现有证据**：

1. 严格 `format_version = 2` 读写、未知/缺失/错误版本拒绝；
2. `display_name` 校验、重复名称、修改后 StageId 和引用稳定；
3. 插入、删除、移动、启停、替换参数、单 mutation 原子性；
4. 模板严格编码/解码、最大输入、完整性首错和保存失败无部分提交；
5. draft version 冲突、响应/快照两种观察顺序、更高版本观察和未保存确认；
6. 多算子 DecisionField、完整候选、上下文类型过滤；
7. 禁用、删除、替换算子后的失效引用保留；
8. 静态类型校验、运行期求值、无隐式转换、无自动引用修复。

**排除**：不修改 GUI 布局或交互；不建立通用表单；不扩展表达式 AST；不重复轮廓算法测试。

**验证**：

```bash
cargo test --test config_codec
cargo test --test config_domain
cargo test --test edit_workflow_stage2
cargo test scheme
cargo test gui::expression::tests
cargo test gui::reference_candidates::tests
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

测试过滤器实际执行 0 项时视为失败，Worker 必须报告每条命令的实际测试数量。

**验收标准**：WU1 分配给本 WU 的缺口全部关闭或以具体既有测试证明；无生产行为、公共类型和 GUI 运行时变化；测试确定性通过。

---

### WU3：颜色、轮廓与资格证据自动化回归

**依赖**：WU1 完成。

**目标**：关闭颜色和轮廓矩阵缺口，证明当前正式算子、提取路径、确定性、最大输入、取消和既有资格证据一致。

**主要范围**：

- `src/color_measurement*` 及对应测试；
- `src/shape/` 及对应测试；
- `src/scheme/operators/color_mean_match*`；
- `src/scheme/operators/shape_template_match*`；
- `tests/inspection_core/` 中算子组合测试；
- `tests/fixtures/shape/manifest.json` 和已提交 synthetic fixture 只读，除非 WU1 发现明确的测试资产缺口；
- `docs/plan/v2/qualification/` 只读；
- `docs/plan/v2/acceptance/v2-release-evidence.md` 由监督者汇总。

**必须覆盖或登记现有证据**：

1. Hue 圆周距离；黑、白、灰忽略 Hue；忽略 Hue 时 S/V 仍拒绝；
2. 颜色提取与正式算子共享同一测量语义；候选确认只替换 target，tolerance 不变；
3. 轮廓提取成功及 NoEdges、TooFewEdges、TooManyEdges、EdgesTouchRoiBoundary 和资源错误；
4. 有限平移/旋转、超限、破损、干扰、相似错误图案及无边缘正常不匹配；
5. 七字段 StageOutput、六项测量、DecisionField 和四类图元；
6. 最大模板、最大 Frame、最大搜索范围、资源公式和全部取消检查点；
7. 相同输入重复执行逐字段、逐点确定；
8. synthetic 与可用 tuning 分组使用当前生产实现通过；
9. 资格历史和报告检查通过，qualification 执行入口保持关闭。

**验证**：

```bash
cargo test color
cargo test shape
cargo test --test inspection_core
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group synthetic
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group tuning
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --max-workload
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --cancellation
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

如果本机冻结 tuning 资产缺失，只记录明确阻塞，不创建替代样本；`--group qualification` 在任何情况下都不得运行。

**验收标准**：颜色和轮廓自动化矩阵完整；当前生产路径的 synthetic/tuning、最大工作量、取消和只读报告检查通过；资格历史、标签、推荐值和算法语义未变化；无 GUI 或 App Controller 行为变化。

---

### WU4：Actor、并发、取消、关机与资源自动化回归

**依赖**：WU1 完成。

**目标**：关闭应用协调与并发矩阵缺口，证明固定输入、竞争裁决、可靠消息和资源释放保持系统级不变量。

**主要范围**：

- `src/app_controller/actor_tests/`；
- `src/inspection/actor_tests/`；
- `src/inspection/worker_tests.rs`；
- `src/camera/actor_tests.rs`；
- `src/frame_store*` 及其测试；
- `tests/camera_actor.rs`；
- `tests/shutdown_workflow.rs`；
- 仅在缺口需要时修改对应测试 support。

**必须覆盖或登记现有证据**：

1. 检查固定申请时的 Frame、不可变 Plan、阶段身份和模式会话；
2. Busy、执行超时、取消宽限、上一会话仍忙和旧事件过滤；
3. ReturnHome、Shutdown 和 WorkerOutcome 的所有关键竞争顺序；
4. 提取阻塞期间后续命令 FIFO、事件处理和按钮锁定所依赖的命令状态；
5. Camera、Worker、Inspection Actor、App Controller 的停止顺序与幂等关闭；
6. 候选、Frame、Plan、Presentation、任务缓冲和通道载荷的拒绝/取消/终止释放；
7. Latest Frame Store 与 PreviewFrameSlot 只保留最新值，不建立队列；
8. 可靠响应、WorkerOutcome 和关闭确认恰好一次，不用投影代替协议。

**排除**：不修改真实摄像头适配；不实现 P2；不以 sleep 增加测试“稳定性”；不修改 GUI 视图。

**验证**：

```bash
cargo test app_controller::actor::tests
cargo test inspection::actor::tests
cargo test inspection::worker::tests
cargo test camera::actor::tests
cargo test frame_store::tests
cargo test --test camera_actor
cargo test --test shutdown_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：WU1 分配的并发和资源缺口关闭；测试通过显式协调证明裁决；无不稳定 sleep；没有摄像头、生命周期或公共消息语义变化。

---

## 8. Reviewer 检查点 A

WU2～WU4 合并并通过各自验证后，启动独立只读 Reviewer，审查从 WU1 后到当前的累计差异。

**审查输入**：

- 本计划和 WU1 覆盖矩阵；
- WU2～WU4 Worker 摘要、测试数量和验证结果；
- 累计 diff；
- 阶段 7 自动化矩阵及正式规约。

**重点**：

1. 新增测试是否真正覆盖缺口，而非复制实现或使用脆弱断言；
2. 是否存在漏测的首错、边界、取消、乱序或资源释放；
3. 是否误改生产语义、资格样本、报告或 P2 范围；
4. 三个 WU 的测试支持是否互相冲突；
5. 是否存在需要使工控机证据失效的运行时变化。

无阻塞发现后才能进入 WU5。局部测试缺陷进行一次聚焦返工；实现或规约假设失效时重新规划；GUI/硬件影响无法关闭时联系用户。

## 9. WU5：应用端到端与跨域集成回归

**依赖**：检查点 A 通过。

**目标**：在领域级测试完成后，以少量闭环测试验证配置、编辑、提取、测试检查、保存重载、生产检查、取消和关机的跨组件集成，避免把所有组合堆进一个超大测试文件。

**主要范围**：

- `tests/edit_workflow/`；
- `tests/edit_workflow.rs`；
- `tests/color_extraction_workflow.rs`；
- `tests/production_workflow.rs`；
- `tests/shutdown_workflow.rs`；
- `tests/v1_acceptance.rs`；
- `tests/support/`（仅必要的共享 fixture/helper）；
- GUI 纯消息和状态测试：`src/gui/update_tests/`、`src/gui_tests/`。

**分步内容**：

1. **WU5-A 编辑与颜色闭环**：Home → EditMode、格式 v2、名称/顺序/启停、表达式引用、颜色提取、单次确认、未保存草稿测试检查、保存重载；
2. **WU5-B 轮廓闭环**：真实生产提取 API → 新增 → 重提取保持身份/容差 → 测试检查 → StageOutput/测量/图元 → 保存重载 → Plan 重建；
3. **WU5-C 生产、取消与关机**：ProductionMode 固定 Frame/Plan、正常匹配与不匹配、返回 Home 旧会话隔离、提取或检查后的可靠关机；
4. **WU5-D GUI 纯逻辑回归**：命令锁定、候选失效、视图输入、ROI/图元几何和结构化中文错误映射。只测试纯状态与视图辅助，不声称手工 GUI 验收。

优先复用现有闭环。只有 WU1 或检查点 A 指出的跨域缺口才新增测试；每个新增文件只覆盖一个闭环责任。

**验证**：

```bash
cargo test --test edit_workflow
cargo test --test color_extraction_workflow
cargo test --test production_workflow
cargo test --test shutdown_workflow
cargo test --test v1_acceptance
cargo test gui::update_tests
cargo test gui_tests
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**GUI 手工门禁**：若 WU5 只修改测试、测试支持和文档，不要求重复用户手工测试，继续使用 `a970bb5` 工控机确认。若任何返工修改 GUI 生产代码或用户可见文本，监督者必须联系用户并提供仅覆盖受影响路径的手工清单；用户结果返回前 WU5 不得标记完成。

**验收标准**：Home、EditMode、ProductionMode 的 P0/P1 闭环均有自动化证据；颜色和轮廓保存重载及生产 Plan 可执行；取消、返回和关机无旧状态污染；无超范围组合测试和不稳定等待。

---

### WU6：最终门禁、发布证据与阶段收尾

**依赖**：WU5 完成，所有缺陷 WU 和 GUI 手工门禁已关闭。

**目标**：运行集成状态最终门禁，完成发布证据、阶段 7 清单和执行日志，确认 v2 P0/P1 可发布。

**范围文件**：

- `docs/plan/v2/acceptance/v2-release-evidence.md`；
- `docs/plan/v2/exec/07-regression-acceptance-log.md`；
- `docs/plan/v2/07-regression-acceptance.md`；
- `docs/core/Scope/v2.md`（只在需要标记完成状态且不改变范围时修改）；
- 全仓只读核对和最终验证。

**实施内容**：

1. 汇总 P0/P1 逐项证据和阶段 1～6 回归状态；
2. 汇总全量门禁命令、结果、测试数量和最终提交；
3. 引用既有轮廓资格报告，记录当前 synthetic/tuning/最大工作量/取消/报告检查结果，不改写资格历史；
4. 记录用户对 `a970bb5` 的工控机测试完成确认和无原始数据事实；
5. 记录 P2-1～P2-3 未实施，并证明 P0/P1 无隐式依赖；
6. 记录所有已知问题，区分阻塞、非阻塞和范围外；不得隐瞒失败或用修改样本标签关闭问题；
7. 对照阶段 7 文件逐项勾选已有具体证据支持的条目；无证据项不得勾选；
8. 检查工作区只包含计划内文档、测试或已批准缺陷修复；移除构建产物；
9. 运行最终 Reviewer 前冻结候选提交范围。

**最终验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group synthetic
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group tuning
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --max-workload
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --cancellation
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
nix build .#true-strike
git diff --check
git status --short
```

`--group qualification` 不得加入最终命令。`result` 等构建产物不得提交。

**验收标准**：

- 格式、Clippy、全量测试、Nix 打包和报告核对通过；
- P0/P1 每项均有正式规约、实现和自动化或用户证据；
- 轮廓资格历史完整，当前生产路径回归通过；
- 工控机验收按用户确认准确记录，没有伪造细节；
- P2 未实施不影响 P0/P1；
- 阶段 7 清单、执行日志和发布证据一致；
- 无未解决 blocker/major、无意外范围漂移、无无关改动。

## 10. 最终 Reviewer

WU6 验证通过后，启动独立只读 Reviewer。Reviewer 必须获得：

- 本计划；
- 阶段 7 完成标准；
- 阶段 7 起点到候选 HEAD 的累计 diff/提交；
- WU1 覆盖矩阵；
- WU2～WU6 摘要和验证结果；
- 检查点 A 的材料发现及处理结果；
- 发布证据、资格报告引用和用户工控机确认。

Reviewer 检查：

1. P0/P1 范围、正式规约、实现与测试是否一致；
2. 测试是否存在虚假覆盖、不稳定并发断言或遗漏边界；
3. 资格证据是否被重写、qualification 是否被违规重跑；
4. 工控机证据是否被夸大为不存在的明细；
5. P2 是否被误实现或成为隐式依赖；
6. 最终门禁、已知问题和阶段清单是否一致；
7. 是否有范围漂移、无关改动或运行时变化未重新评估手工证据。

Reviewer 结论仅作为建议。监督者验证 material finding 后执行接受、聚焦返工、重新规划或联系用户。全部 material finding 关闭后，才可提交阶段 7 收尾并标记 v2 P0/P1 验收完成。

## 11. 缺陷处理与重新验收规则

阶段 7 发现缺陷时，监督者新增 `DF-n` 工作单元，至少写明：

- 失败证据和根因；
- 允许修改的生产文件；
- 不允许改变的规约和范围；
- 回归测试；
- 受影响 WU；
- 是否影响 `a970bb5` 工控机证据；
- 是否需要用户 GUI/工控机复测。

缺陷修复后必须重跑目标测试、所属 WU 验证和最终全量门禁。涉及算法评分、模板格式、资源上限、摄像头、渲染、GUI 行为或打包运行时的修复不得直接视为局部修复，必须重新规划或联系用户。

### DF-1：修复 WU0 基线静态检查与报告路径

**状态**：执行就绪；WU0 阻塞，WU1 不得开始。

**失败证据与根因**：

- Clippy 在 `-D warnings` 下发现三个基线问题：测试专用属性后的空行、`LocalRoiSource` 四个变体共享 `Stage` 后缀、测试先默认构造再覆盖字段；这些是阶段 6 后 GUI 重构留下的静态检查问题；
- `examples/shape_report_check.rs` 仍读取旧目录 `docs/qualification/`，而资格报告已经位于 `docs/plan/v2/qualification/`，导致 `--check-reports` 无法读取已提交报告。

**允许修改**：

- `src/gui/color_extraction.rs`：只删除 `#[cfg(test)]` 与目标函数之间的空行；
- `src/gui/roi.rs`、`src/gui/interaction.rs`、`src/gui/refresh.rs` 及 `src/gui/update_tests/{forms,dispatch,shape_edit}.rs`：将 `LocalRoiSource` 变体机械重命名为 `NewColor`、`NewShape`、`ExistingColor`、`ExistingShape`，不得改变匹配分支、状态转换或数据；
- `src/gui/update_tests/forms.rs`：使用结构体更新语法在构造时设置 `new_stage_editor`，不得改变断言；
- `examples/shape_report_check.rs`：只把三个报告常量改为 `docs/plan/v2/qualification/` 下的真实路径；
- `docs/plan/v2/exec/07-regression-acceptance-log.md` 和 `docs/plan/v2/acceptance/v2-release-evidence.md`：记录修复和复验结果。

**禁止修改**：公共类型与协议、GUI 文本/布局/交互、算法、资格报告内容、样本/标签、冻结值、P2、Nix 打包语义；不得增加 Clippy allow 规避问题；不得运行 `--group qualification`。

**验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
nix build .#true-strike
git diff --check
git status --short
```

**影响判断**：变更仅为私有标识符机械重命名、测试构造整理和只读报告路径修正，不改变 GUI 或生产行为，不使 `a970bb5` 工控机证据失效，不需要用户重复 GUI 手工测试。若实施中需要超出上述范围，停止并重新规划。

**验收标准**：三个 Clippy 问题消失；报告检查读取现有权威文件并通过；515 项或更多全量测试通过；Nix 构建通过；qualification 未执行；WU0 日志与发布证据更新为修复后真实状态。DF-1 通过后重新裁决 WU0。

## 12. 完成定义

只有同时满足以下条件，阶段 7 才完成：

1. 阶段 1～6 交付物在当前集成状态通过回归；
2. P0/P1 范围逐项具备正式规约、实现和证据；
3. 配置、表达式、颜色、轮廓、Actor/并发及端到端矩阵没有未关闭缺口；
4. 轮廓资格历史与当前生产回归证据完整，且未违规重跑 qualification；
5. 用户对 `a970bb5` 的工控机测试确认已准确记录；
6. 全部质量门禁和 Nix 打包通过；
7. P2 状态和已知问题已记录且不阻塞 P0/P1；
8. Reviewer 的 material finding 全部关闭；
9. 执行日志、阶段清单和发布证据一致；
10. 最终收尾提交只包含计划内变更。
