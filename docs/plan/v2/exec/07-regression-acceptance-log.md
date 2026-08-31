# 阶段 7 执行日志：回归、性能与 v2 验收

## 基线

- 分支：`pkg`
- HEAD：`a970bb5a9a0ff2e05f9f2c77c706bc04a9a0f651`
- 开始时 `git status --short --branch`：分支为 `pkg`，仅有执行开始前已存在的未跟踪计划文件 `docs/plan/v2/exec/07-regression-acceptance.md`。
- 阶段 1～6：逐份只读核对 `docs/plan/v2/exec/01-*-log.md` 至 `06-*-log.md`，各日志均将其阶段步骤或 WU 标记完成；阶段 6 的 WU0～WU12 完成，最终 Reviewer 无阻塞发现，GUI 功能逻辑手工门禁通过。

## WU 状态

| WU | 状态 | 提交 | 说明 |
| --- | --- | --- | --- |
| WU0 | 完成 | `653af99` | DF-1 修复后格式、Clippy、全量测试、报告只读检查、Nix 构建和 diff 检查全部通过；基础门禁解除。 |
| WU1～WU6 | 未开始 | — | WU0 已通过；本次仅执行 DF-1，未开始后续 WU。 |

## 工控机确认

用户确认：提交 `a970bb5` 已在工控机上运行阶段 7 所需测试，运行状态良好、未发现异常。该确认覆盖阶段 7 的参考工控机端到端、单次性能、取消、GUI 手工检查和 30 分钟连续运行验收。设备当前不在用户身边，原始测试数据未导出，因此没有可记录的环境参数、逐项测量值、资源曲线或操作流水。

此确认与阶段 4 的参考设备资格豁免是两项独立证据；不得将本确认改写为阶段 4 资格样本曾在工控机执行。

## WU0 修复后质量门禁

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `git status --short --branch` | 通过 | `## pkg`；仅执行前已有的未跟踪阶段 7 执行计划。 |
| `cargo fmt --check` | 通过 | 无输出。 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 | DF-1 修复三项基线问题后无告警。 |
| `cargo test --all-targets --all-features` | 通过 | 20 个测试二进制/目标汇总 515 passed、0 failed（其中若干 example 目标为 0 tests）。 |
| `cargo run --release --example shape_qualification -- --check-reports` | 通过 | `shape qualification reports valid`；`qualification_images_read=false qualification_executed=false`。 |
| `nix build .#true-strike` | 通过 | 成功构建 `true-strike-0.1.0` derivation；产生的 `result` 符号链接已移除。 |
| `git diff --check` | 通过 | 无输出。 |

## 轮廓资格边界

- 已提交资格报告保留首次 2/4 失败，以及确认采集平移错误后唯一一次用户授权重试 4/4 通过的历史。
- 阶段 4 参考工控机门禁采用明确用户豁免，不是参考设备测量证据。
- `--group qualification` 的执行额度已消耗，入口永久关闭；WU0 未运行该命令。
- DF-1 修正只读检查的报告路径后，`--check-reports` 已通过；输出确认 `qualification_images_read=false qualification_executed=false`。

## 批准偏差与遗留问题

- 偏差：无。DF-1 仅实施批准的机械重命名、测试构造整理、报告路径修正和记录更新。
- 阻塞：WU0 的 Clippy 与报告路径阻塞均已由 DF-1 关闭。
- 已知问题骨架：后续 WU 尚未审计非阻塞和范围外问题。
- P2：阶段 8 的单实例与启动期摄像头部署配置、阶段 9 的持久预览纹理均未实施；WU0 未验证 P0/P1 对其不存在隐式依赖，该项留待 WU1。

## DF-1：修复 WU0 基线静态检查与报告路径

- 状态：完成；提交 `653af99`。
- 变更：删除测试属性后的空行；将私有 `LocalRoiSource` 变体机械重命名为 `NewColor`、`NewShape`、`ExistingColor`、`ExistingShape`；测试在构造 `Shell` 时设置 `new_stage_editor`；三个只读报告常量指向 `docs/plan/v2/qualification/`。
- 行为影响：无 GUI 文本、布局、交互、状态分支或数据变化；不影响 `a970bb5` 工控机证据，无需用户复测。
- 复验：`cargo fmt --check`、Clippy、515 项全量测试、报告只读检查和 Nix 构建均通过；未运行 qualification 分组；Nix `result` 符号链接已移除。
