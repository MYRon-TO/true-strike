# 阶段 4 执行日志：轮廓算法与模板契约

## 基线

- 执行计划：`docs/plan/v2/exec/04-shape-algorithm-template.md`。
- 阶段 4 起点提交：`39c4a903a85198251ce4dbcc8750764f6644355f`。
- 分支：`v2`。
- 开始时已有未跟踪文件：`docs/plan/v2/exec/04-shape-algorithm-template.md`；该文件由用户提供，不作为既有代码改动处理，后续不得误改。
- 阶段 3 日志标记步骤 1～9 完成，两项时序波动已关闭。
- 基线验证：`cargo test --all-targets --all-features`、`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings` 全部通过；库单元测试 326 项通过，全部集成测试和 examples 通过。

## 步骤状态和提交号

| 步骤 | 状态 | 提交号 | 验证汇总 |
| --- | --- | --- | --- |
| 1 | 已完成 | `e876a3c`（样本修复 `7642ad2`） | 资格清单、依赖审查和工具骨架完成。原 16×16 合成样本在步骤 5 暴露分类不可分离，用户批准扩大后重建为 96×96、dense 为 128×128；14 个样本均通过生产算法分类与 SHA-256 校验。 |
| 2 | 已完成 | `faf51bd` | 模板模型、严格有界 Base64/CRC 编码和 ParameterValue 往返完成；CRC 中模板格式版本使用 u16 little-endian。模板测试 3 项、编码测试 6 项、Scheme 编码测试 6 项通过；格式、Clippy 和 diff 检查通过。监督复核发现测试覆盖与 CRC 首错顺序问题，经返工及用户授权修复后关闭。 |
| 3 | 已完成 | `422d183` | 确定性 ROI 栅格化、灰度、平滑、Sobel/NMS、滞后连接和模板提取完成；预处理测试 10 项、模板测试 3 项、格式、Clippy 和 diff 检查通过。用户明确触边规则为任意有效边缘触及 ROI 边界即返回 `EdgesTouchRoiBoundary`，对应首错和取消测试通过。 |
| 4 | 已完成 | `ee068e4` | 3-4 距离变换、确定性粗细搜索、双向评分和稳定并列裁决完成；距离测试 4 项、匹配测试 11 项、格式、Clippy 和 diff 检查通过。监督复核发现反向评分最大复杂度及测试覆盖不足，返工为有界反向标记缓冲并补齐手算评分、取消和真实细化候选测试后关闭。 |
| 5 | 已完成 | `bf90e5b` | 仅使用 synthetic 与 tuning 冻结阈值 112/224、匹配距离 3.0、覆盖率 0.77、缺失率 0.23，额外边缘系数保持 2.0；统一真实 ROI 为 `(4,4,567,567)`。两组分类、shape 测试 47 项、格式、Clippy 和 diff 检查通过；qualification 内容未读取或运行。 |
| 6 | 已完成（参考设备门禁由用户明确豁免） | `6453d15` | 首次 qualification 结果保留为 2/4；确认拍摄平移偏差后，用户授权将默认 X/Y 平移从 8 调整为 15（硬上限 16，旋转推荐/上限保持 5°/8°），synthetic 与 tuning 回归通过，同一四样本唯一重试 4/4 通过。当前开发机最大工作量 271.690 ms、最大取消延迟 0.180 ms、资源峰值公式 18,624,512 bytes；用户批准以该开发机 release 结果作为阶段 4 资格依据。 |
| 7 | 已完成 | `3b677b6` | 新增 `ShapeTemplateMatch` 正式算子规约并同步配置格式、描述符、Scheme、取消、资源、不变量、范围和索引；模板 CRC 的版本字段明确为 u16 little-endian，最终推荐值、输出、错误、所有权和资格豁免描述一致；代码注册表未变化。 |
| 8 | 已完成 | `d8d63fa` | 新增只读 `--check-reports`，永久关闭已消耗的 qualification 执行入口，核对阶段清单并完成全量门禁。最终 Reviewer 审查阶段起点至当前差异无阻塞发现；唯一返工加固类型化常量和执行防护后，复核结论为“无阻塞或应修复项”。 |

提交链：步骤 1 `e876a3c`（样本修复 `7642ad2`）；步骤 2 `faf51bd`；步骤 3 `422d183`；步骤 4 `ee068e4`；步骤 5 `bf90e5b`；步骤 6 `6453d15`（记录提交 `3699c03`、设备豁免记录 `c8bccbf`）；步骤 7 `3b677b6`（记录提交 `252fd69`）；步骤 8 `d8d63fa`。

## 样本门禁

- 用户已允许 8 张真实图片用于本地调试与资格测试，原图和派生 PPM 不提交 Git；tuning 与 qualification 分组、标签、哈希和统一 ROI 已冻结。采集设备和模式记录为 `unknown`，光照基本一致。参考工控机环境仍空缺。

## 参考设备资格

- 参考工控机未执行；用户已明确豁免该设备门禁。当前开发机 release 分类、最大工作量、取消和资源结果作为阶段 4 资格依据，不得表述为参考工控机实测。
- 用户批准的 translation 偏差仅为默认 X/Y `8 → 15 px`，硬上限仍为 16 px，旋转推荐/硬上限仍为 5°/8°；首次 2/4 失败与同一身份、标签、ROI 的唯一授权 4/4 重试均保留，重试额度已消耗。

## 步骤 8 验证与边界核对

- `cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets --all-features`、release `--check-reports`、`git diff --check` 均通过；未再次运行 qualification。
- `--check-reports` 只读取两个 manifest 和已提交报告文本，核对 manifest SHA-256、冻结默认值、分组/reference、首次失败与唯一重试、设备豁免、性能/取消/资源数字和禁止再次 qualification；不打开 qualification 图像，不执行提取、匹配或资格内容。本地 ignored manifest 缺失时返回稳定的路径明确错误。
- 生产实现检索确认预处理仅在 `src/shape/preprocess.rs`，模板构造/校验仅在 `src/shape/template.rs`，资格 CLI 复用这些 API；`OperatorRegistry::formal()` 仍仅构造 `color_mean_match::descriptor()`。
- 检索未发现 shape GUI/App Controller 命令、正式 Scheme 构建或 descriptor、结果可视化、尺度/透视/GPU 搜索、外部模板资产实现。文档中的 v2 标准算子契约集合是未来正式契约，不代表代码已经注册。
- 资格报告中的本地 manifest 哈希原有一字符录入错误，已按当前 ignored manifest、tuning 报告和样本报告共同记录的 SHA-256 修正；未读取图像。
- 最终 Reviewer 对阶段起点至步骤 8 完整差异给出无阻塞结论；其两个立即加固项已在唯一返工中关闭，返工后只读复核结论为“无阻塞或应修复项”。

## 遗留问题

- 本地唯一授权 qualification 重试已消耗，不得再次运行或调参。
- 步骤 8 唯一返工已将 CLI `--group qualification` 入口永久关闭；该入口在读取 manifest/图像前稳定返回 `qualification executions consumed; do not rerun`。历史内部分类实现与两次报告证据继续保留。
- 检查器改为类型化核对冻结推荐值、X/Y 两轴、硬上限、额外边缘生产常量、资源峰值和模板参数紧凑编码上限 `43_884`；正式文档中的 43884 按精确公式保持不变。
- 参考设备实测仍不存在，但用户已明确给予仅限阶段 4 的设备门禁豁免；清单中的“参考设备亮度变化”“参考工控机/参考 CPU 实测”保持未勾选。
- 剩余风险仅为用户已批准的参考设备门禁豁免和同一 qualification 集合唯一授权重试的方法学偏差；两者均已显式记录，不阻塞阶段 4 完成。
