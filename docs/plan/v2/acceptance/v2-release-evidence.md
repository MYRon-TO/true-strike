# v2 发布证据

> 状态：阶段 7 WU0 经 DF-1 修复后基础门禁通过；本文仍是发布证据骨架，不代表阶段 7 或 v2 已完成发布验收。

## 1. 范围与规约

- 候选基线：分支 `pkg`，HEAD `a970bb5a9a0ff2e05f9f2c77c706bc04a9a0f651`。
- 发布范围：v2 P0、P1；阶段 7 冻结功能，不新增用户功能。
- 正式规约、实现和逐项证据映射：待 WU1 审计。
- 阶段 1～6 的执行日志均将所属步骤或 WU 标记完成；当前集成状态的 WU0 自动化基础门禁已通过。

## 2. 自动化回归矩阵

| 领域 | 规约/范围项 | 实现 | 自动化或其他证据 | 状态 |
| --- | --- | --- | --- | --- |
| 配置与草稿 | 待 WU1 逐项登记 | 待登记 | WU0 全量测试通过；不足以替代逐项映射 | 待审计 |
| 表达式 | 待 WU1 逐项登记 | 待登记 | WU0 全量测试通过；不足以替代逐项映射 | 待审计 |
| 颜色 | 待 WU1 逐项登记 | 待登记 | WU0 全量测试通过；不足以替代逐项映射 | 待审计 |
| 轮廓 | 待 WU1 逐项登记 | 待登记 | WU0 全量测试与报告只读检查通过 | 待审计 |
| Actor、并发与资源 | 待 WU1 逐项登记 | 待登记 | WU0 全量测试通过；不足以替代逐项映射 | 待审计 |
| 端到端与 GUI 纯逻辑 | 待 WU1/WU5 登记 | 待登记 | 用户工控机确认；自动化逐项映射待审计 | 待审计 |

WU0 的 `cargo test --all-targets --all-features` 汇总为 515 passed、0 failed，覆盖 20 个测试二进制/目标；其中若干 example 测试目标为 0 tests。该汇总不等同于阶段 7 要求的逐项覆盖矩阵。

## 3. 轮廓资格

- 权威材料：
  - `docs/plan/v2/qualification/shape-qualification-report.md`
  - `docs/plan/v2/qualification/shape-samples.md`
  - `docs/plan/v2/qualification/shape-tuning-report.md`
- 历史证据保持不变：首次 held-out 分类 2/4 通过；确认采集平移错误后，唯一一次用户授权重试 4/4 通过。
- 阶段 4 参考工控机门禁由用户明确豁免；报告中的开发机性能和取消数据不是参考工控机证据。
- qualification 执行次数已消耗，`--group qualification` 入口永久关闭；阶段 7 未运行该分组。
- DF-1 修正只读报告路径后核对通过；输出确认 `qualification_images_read=false qualification_executed=false`。

## 4. 工控机确认

用户确认提交 `a970bb5` 已在工控机上运行阶段 7 所需测试，运行状态良好、未发现异常。该确认作为参考工控机端到端、单次性能、取消、GUI 手工检查和 30 分钟连续运行验收已完成的证据。

数据来源仅为用户确认。设备当前不在用户身边，原始数据未导出；因此本文不提供也不推断硬件/软件环境参数、场景逐项数据、执行时间、取消延迟、资源曲线、定期采样或操作流水。此证据不表示阶段 4 资格样本曾在工控机重新执行。

## 5. 质量门禁

| 命令 | WU0 结果 | 摘要 |
| --- | --- | --- |
| `git status --short --branch` | 通过 | 基线时仅有执行前已存在的未跟踪阶段 7 执行计划。 |
| `cargo fmt --check` | 通过 | 无输出。 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 | DF-1 修复三项基线静态检查问题后无告警。 |
| `cargo test --all-targets --all-features` | 通过 | 515 passed、0 failed。 |
| `cargo run --release --example shape_qualification -- --check-reports` | 通过 | 报告有效；未读取资格图像，未执行 qualification。 |
| `nix build .#true-strike` | 通过 | Nix derivation 构建成功；`result` 符号链接已移除。 |
| `git diff --check` | 通过 | 无输出。 |

结论：DF-1 完整复验通过，WU0 基础门禁解除；本次未进入 WU1，当前文档仍不得据此声明阶段 7 或 v2 发布验收完成。

## 6. P2 状态

| P2 项 | 状态 | 对 P0/P1 的依赖 |
| --- | --- | --- |
| P2-1 单实例 | 未实施（阶段 8） | 待 WU1 审计 |
| P2-2 启动期摄像头部署配置 | 未实施（阶段 8） | 待 WU1 审计 |
| P2-3 持久预览纹理 | 未实施（阶段 9） | 待 WU1 审计 |

P2 未实施按范围本身不阻塞 v2；但 P0/P1 不存在隐式依赖仍需 WU1 形成可追溯证据。

## 7. 已知问题

### 阻塞

- WU0 的 Clippy 与报告路径阻塞已由 DF-1 关闭；当前无已知 WU0 阻塞。

### 非阻塞

- 尚未审计；待后续 WU 登记。

### 范围外

- P2-1～P2-3 未实施，计划归属阶段 8、9。

## 8. DF-1 修复证据

- 删除测试属性后的空行，不使用 Clippy allow。
- 私有 `LocalRoiSource` 四个变体仅机械重命名；匹配分支、状态转换和数据保持不变。
- 测试 `Shell` 使用结构体更新语法设置 `new_stage_editor`，断言不变。
- 三个报告常量改为权威目录 `docs/plan/v2/qualification/`，资格报告内容未修改。
- 完整验证通过：格式、Clippy、515 项全量测试、报告只读检查、Nix 构建和 diff 检查；未运行 `--group qualification`；`result` 符号链接已移除。
- 影响判断：不改变 GUI 行为、文本、布局或打包语义，不使 `a970bb5` 工控机证据失效，无需用户复测。
