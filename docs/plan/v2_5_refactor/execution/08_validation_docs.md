# 阶段 8：集成回归、文档同步与最终验收

## 1. 阶段目标

证明 v2.5 重构保持外部行为、依赖方向和资源语义，并同步正式架构、规约、README、工具说明和验收矩阵。

## 2. 完成前提

- CP1 至 CP6 全部通过；
- 所有 WU 已由主执行者接受；
- workspace 依赖图稳定；
- 无未解决的 Reviewer material finding；
- GUI/真实设备测试可联系用户执行。

## 3. 工作单元

### WU8.1 自动化集成门禁

**执行顺序：** CP6 后首先执行。

**目标/结果：** 验证非 GUI 生产 crate、构建、依赖、并发和验收索引在集成状态下稳定。

**范围：**

- 格式化、Clippy、workspace build；
- domain、vision、inspection、application 的独立测试；
- integration tests 的非 GUI target；
- Camera 双设备停止测试 100 次；
- 验收索引正向/负向校验；
- production cargo tree 和禁止依赖检查；
- 全部非 GUI 回归连续两轮。

**排除：** 实施者不运行 GUI test target，不启动 GUI、文件选择器或真实摄像头。

**依赖：** CP6。

**验证命令：**

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --workspace --all-targets --all-features
cargo test -p true-strike-domain
cargo test -p true-strike-vision
cargo test -p true-strike-inspection
cargo test -p true-strike-application
cargo check -p true-strike-adapters --all-targets
cargo check -p true-strike-gui --all-targets --all-features
cargo check -p true-strike-bin --all-targets --all-features
cargo check -p true-strike-tools --all-targets --all-features
for i in $(seq 1 100); do
  cargo test -p true-strike-application different_devices_open_independently_and_release_both_leases --quiet || exit 1
done
python3 scripts/check_architecture.py
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
python3 scripts/verify_acceptance_index.py --self-test
git diff --check
```

上述非 GUI 测试组整体重复执行两次。

**验收条件：**

- 所有命令通过且测试数量非零；
- 两轮结果一致；
- Camera 竞争测试 100/100；
- 生产依赖无 nokhwa、qualification、GUI 下沉；
- 验收索引能发现删除/改名；
- 无 staged/unrelated changes。

### WU8.2 行为等价审计

**执行顺序：** WU8.1 后执行，可与 WU8.3、WU8.4 并行，只读审计者不得修改文件。

**目标/结果：** 按正式不变量逐项核对行为保持要求。

**审计矩阵：**

| 行为 | 证据 |
| --- | --- |
| `format_version = 2` 与 canonical 编码 | config golden、codec tests |
| ID、错误码、字段含义 | domain/config tests、API diff |
| Controller 独占生命周期和状态 | application tests、shutdown review |
| Camera/Inspection/Frame Store 权威所有权 | actor tests、architecture review |
| 请求固定 Frame/Plan/session/version | inspection/application workflow |
| 测试/生产检查与两类 authoring 结果 | integration/qualification evidence |
| ReturnHome/Shutdown/取消/超时裁决顺序 | state/actor/shutdown tests |
| GUI 无可执行/可变/设备能力 | public API 与依赖检查 |
| 算法参数、阈值、确定性、资源上界 | vision/builtin golden 与 qualification |
| 配置规范编码不变 | byte-for-byte golden |

**依赖：** WU8.1。

**验收条件：** 每项有测试、静态检查或 Reviewer 证据；任何差异先判断为缺陷，不得用“架构变化”解释稳定行为改变。

### WU8.3 用户 GUI 与真实设备验收

**执行顺序：** WU8.1 后执行，可与 WU8.2、WU8.4 并行。

**目标/结果：** 取得用户对 GUI、桌面集成和真实 V4L 设备行为的明确回执。

**流程：**

1. 停止自动执行并联系用户；
2. 提供待测 commit、构建环境、精确命令和 `09_manual_gui_checklist.md`；
3. 用户执行 GUI test target、启动应用和真实设备场景；
4. 用户回传每项 PASS/FAIL、平台信息和必要日志；
5. FAIL 时停止最终验收，按缺陷归属进入 focused rework 或 replan；
6. 修复后只重测受影响项目及其依赖项目。

**依赖：** WU8.1。

**验收条件：** MG-01 至 MG-10 均有有效回执；不存在未解释失败；实施者未自行操作真实设备或 GUI。

### WU8.4 文档同步

**执行顺序：** WU8.1 后执行；依赖图和公开 API 已稳定时可与 WU8.2、WU8.3 并行。

**目标/结果：** 正式文档描述最终 v2.5 实现，不再把 v2 能力写成阶段 1 探针。

**必须更新：**

- 根 `README.md`：版本、能力、workspace、构建、运行和工具命令；
- `docs/core/Architecture.md`：crate/module、依赖方向、bootstrap、adapter 和工具边界；
- `docs/core/Contract.md`；
- `docs/core/Contract/{SchemeAndOperators.md,OperatorDescriptor.md,OperatorEditorCatalog.md}`；
- `docs/core/Contract/{ExecutionAndCancellation.md,Messages.md,Resources.md,StateMachines.md,UseCases.md}`；
- Shape production preview/visualization 相关规约；
- qualification 样本、调优和报告文档；
- workspace 各 crate 的职责与公开边界说明；
- `docs/acceptance/v1.md` 与机器清单维护说明。
- 新增仅使用 Python 标准库的 `scripts/check_docs.py`，验证仓库内相对链接、最终 package 名和已登记命令。

**约束：**

- 文档只描述已实现并通过验收的状态；
- 不借文档同步修改稳定行为；
- 工具命令使用最终 package/feature 名称；
- 删除旧内容时直接删除，不写“已移除”“未设置”等占位废话。

**依赖：** WU8.1。

**验证命令：**

```bash
python3 scripts/check_docs.py
cargo metadata --no-deps
git diff --check
```

**验收条件：**

- 架构、规约、README、工具和验收文档与最终代码一致；
- 无旧模块名、旧生产类型名或失效命令；
- 不再描述 v2 已实现能力为探针阶段。

## 4. 最终 Reviewer

**触发：** WU8.1 至 WU8.4 完成后必须执行。

**输入：**

- 本目录全部计划文件；
- WU/commit 映射；
- CP1 至 CP6 的 material findings 与解决结果；
- 自动门禁摘要；
- GUI/设备用户回执；
- 最终依赖树和公开 API 说明。

**审查范围：**

- 目标依赖方向和循环消除；
- 配置/算法/运行时/应用/GUI/bootstrap 边界；
- 行为等价、测试真实性和资源语义；
- workspace 依赖、feature、工具隔离；
- 文档一致性和范围漂移。

**通过条件：** 无未解决 blocker/major finding；minor finding 已修复或记录为不影响 v2.5 的明确后续项。

## 5. 用户全量测试门禁

由于用户要求 GUI 相关测试由用户手动执行，以下 README 规定的全 workspace 测试命令由用户运行两次：

```bash
cargo test --workspace --all-targets --all-features
cargo test --workspace --all-targets --all-features
```

用户需回传：

- 两次退出码；
- executed/passed/failed 数量摘要；
- 任一失败的完整测试名与相关日志；
- 操作系统、图形会话类型和是否连接摄像头。

## 6. v2.5 最终完成判定

只有同时满足以下条件才可完成：

1. 所有 WU 和 CP 完成；
2. `scheme`、`inspection`、`shape` 无循环；
3. GUI/lifecycle 无循环且只有一个 bootstrap；
4. 配置、算子、Plan、Runtime、应用、GUI 和 adapter 边界符合计划；
5. 算子 ID、limits 和 preview projector 各只有一个权威；
6. Cargo 阻止主要逆向依赖；
7. 生产依赖不含 nokhwa/qualification 专用依赖；
8. 自动门禁和用户门禁全部通过；
9. 用户 GUI/真实设备清单全部通过；
10. 文档同步完成且最终 Reviewer 无 material finding。
