# 阶段 1：基线固定与测试可靠性

## 1. 阶段目标

在移动类型或模块前，建立可重复的行为基线、真实验收索引和依赖边界检查，并消除 Camera Actor 双设备停止测试中的调度竞争。

## 2. 阶段范围

包含：

- 当前模块依赖快照和禁止依赖规则；
- 配置、Shape 编解码、算子描述、Inspection、应用状态机、关机顺序的回归基线；
- `tests/v1_acceptance.rs` 的可执行证明；
- Camera Actor 双设备停止测试的确定性同步；
- 变更前门禁记录。

不包含：

- 类型或模块迁移；
- workspace 拆分；
- 业务行为、超时值和错误分类调整；
- GUI 外观或交互修改。

## 3. 已批准决策

1. 验收索引采用“机器可读清单 + 实际测试枚举校验”，不再保留纯字符串存在性断言。
2. 清单记录测试 target 和完整测试名；校验器通过 target 级 `cargo test ... -- --list` 精确匹配，零测试视为失败。
3. 覆盖矩阵的说明正文移到文档，测试清单只承担可执行关联。
4. Camera 测试以 Actor 的 `Stopping` projection 建立 happens-before，不增加 `sleep`。
5. GUI 测试遵循用户指令：执行前联系用户，由用户运行并回传结果；实施者不得自行启动 GUI 或运行 GUI test target。

## 4. 工作单元

### WU1.1 行为与依赖基线

**执行顺序：** 首先执行。

**目标/结果：** 固定重构前的依赖、公开类型、序列化和行为证据，使后续阶段能判断是否发生语义漂移。

**范围：**

- 盘点 `src/lib.rs` 暴露模块及当前 `shape ↔ scheme ↔ inspection`、`gui ↔ lifecycle` 引用；
- 为禁止的逆向依赖增加自动检查；
- 固定配置 canonical encoding/golden、Shape codec golden、descriptor、Plan、取消、状态和关机关键测试名；
- 记录根 `Cargo.toml` 的生产依赖基线和 `cargo tree` 快照命令。

**相关文件/符号：**

- `Cargo.toml`、`src/lib.rs`；
- 计划新增的 `scripts/check_architecture.py`（仅使用 Python 标准库）；
- `tests/config_codec.rs`、`tests/config_domain.rs`、`tests/inspection_core.rs`、`tests/inspection_actor.rs`、`tests/application_workflow.rs`、`tests/shutdown_workflow.rs`；
- `src/shape/codec.rs`、`src/scheme/registry_tests/`、`src/scheme/plan_tests.rs`。

**约束：**

- 依赖检查必须分析生产模块，不能只检查文档字符串；
- 临时模块规则与阶段 7 的 Cargo 规则应使用同一禁止方向表；
- 不为固定基线而改写现有稳定输出。

**依赖：** 无。

**验证命令：**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --all-targets --all-features
python3 scripts/check_architecture.py
git diff --check
```

测试按本文件第 5 节执行；GUI 相关测试由用户执行。

**验收条件：**

- 禁止依赖规则可对人工注入的违规样例失败；
- 关键 golden/canonical、状态、取消和关机测试均有可追踪名称；
- 基线命令、环境和结果已记录；
- 未改变生产行为。

### WU1.2 修复 Camera Actor 双设备停止测试竞争

**执行顺序：** WU1.1 后执行，可与 WU1.3 并行；不得修改同一测试辅助文件。

**目标/结果：** 双设备测试不依赖 Tokio 或操作系统调度时序。

**范围：**

- 修改 `src/camera/actor_tests.rs` 中 `different_devices_open_independently_and_release_both_leases`；
- 在释放两个采集 barrier 前，分别等待两个 Actor 到达 `CameraActorProjection::Stopping`；
- 保留 stop response、shutdown completion、lease 释放和 `Closed` receipt 断言。

**相关文件/符号：**

- `src/camera/actor_tests.rs`；
- 复用 `stop::covers_all_states_and_attaches_waiters_until_close_and_join` 的 projection/watch 等待方式；
- `CameraActorProjection::Stopping`。

**排除：**

- 不修改 Actor 生产语义；
- 不增加 `sleep`、重试掩盖器或放宽断言；
- 不改变设备并发模型。

**依赖：** WU1.1。

**验证命令：**

```bash
cargo test --lib different_devices_open_independently_and_release_both_leases
for i in $(seq 1 100); do
  cargo test --lib different_devices_open_independently_and_release_both_leases --quiet || exit 1
done
```

**验收条件：**

- 每次运行实际执行 1 个目标测试，不允许 `0 tests`；
- 连续 100 次通过；
- 两个 Stop 均进入权威 Actor 裁决边界后才释放 barrier；
- 生产代码无变更，或确有必要时先重规划。

### WU1.3 替换虚假的验收索引

**执行顺序：** WU1.1 后执行，可与 WU1.2 并行。

**目标/结果：** 删除或改名已登记测试时，验收校验必然失败。

**范围：**

- 将 `tests/v1_acceptance.rs` 的文字覆盖矩阵迁入 `docs/acceptance/v1.md`；
- 新增 `tests/acceptance/v1_tests.tsv`，记录 test target、完整测试名和对应规约条目；
- 新增仅使用 Python 标准库的 `scripts/verify_acceptance_index.py`，逐 target 调用 `cargo test --test <target> -- --list` 或 `cargo test --lib -- --list`；
- 精确匹配完整测试名，拒绝重复项、缺失 target 和零匹配；
- 校验器提供 `--self-test`，自动证明缺失、改名和零匹配会失败；
- 将两个脚本命令纳入阶段门禁。

**相关文件：**

- `tests/v1_acceptance.rs`；
- `tests/` 下现有验收目标；
- `docs/acceptance/v1.md`；
- `tests/acceptance/v1_tests.tsv`；
- `scripts/verify_acceptance_index.py`。

**排除：**

- 不通过源文件 `contains()` 继续伪装测试存在性；
- 不以过滤命令退出码代替“实际运行数量”判断；
- 不在本 WU 重写现有业务场景。

**依赖：** WU1.1。

**验证命令：**

```bash
cargo test --test v1_acceptance
python3 scripts/check_architecture.py
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
python3 scripts/verify_acceptance_index.py --self-test
```

`--self-test` 必须在隔离的临时清单中覆盖不存在测试、测试改名、重复项和零匹配，不修改工作树。

**验收条件：**

- 真实测试名与 target 被准确验证；
- 删除、改名或零匹配均失败；
- 文字覆盖矩阵与机器清单职责分离；
- 配置、算法、Inspection、应用和关机核心场景均被清单覆盖。

### WU1.4 基线门禁确认

**执行顺序：** WU1.2、WU1.3 完成后执行。

**目标/结果：** 阶段 2 开始前形成一致、稳定、可复查的基线。

**范围：** 自动门禁、连续两轮回归、依赖与测试清单校验、GUI 用户测试回执。

**依赖：** WU1.2、WU1.3。

**验收条件：**

- 非 GUI 自动化测试连续两轮一致；
- Camera 竞争测试连续 100 次通过；
- 验收索引正向和负向验证通过；
- GUI 相关测试已联系用户并取得通过回执，或明确记录为阻塞；
- `git diff --check` 通过且无无关改动。

## 5. 测试执行边界

实施者可运行：

- 非 GUI 模块和 integration target 的窄测试；
- `cargo fmt`、`cargo clippy`、`cargo build`；
- 不启动窗口的依赖检查和索引工具。

实施者不得自行运行：

- `src/gui`、`src/gui_tests` 对应测试；
- 会启动 iced 窗口、文件选择器或真实摄像头的命令；
- 无法排除 GUI 测试的全量 `cargo test --all-targets --all-features`。

阶段门禁需要全量测试时，先向用户提供精确命令，由用户执行并回传退出码和失败输出。

## 6. Reviewer 检查点 CP1

**时机：** WU1.4 后、阶段 2 前。

**审查范围：** Camera 测试同步、验收索引真实性、依赖规则覆盖和基线完整性。

**主要风险：** 目标测试实际运行 0 项、依赖规则只检查字符串、通过 sleep 掩盖竞争、GUI 测试未经用户执行。

**通过条件：** 所有 WU 验收条件满足，无未解释的行为变化或测试覆盖缺口。
