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
| 1 | 已完成 | `e876a3c` | 资格清单测试 3 项、14 个合成样本清单与 SHA-256 校验通过；资格 CLI、`cargo tree`、格式、Clippy、diff 检查通过。首次监督复核发现提取失败标签和旋转超限样本缺失，fallback 修正后复核通过。 |
| 2 | 已完成 | `faf51bd` | 模板模型、严格有界 Base64/CRC 编码和 ParameterValue 往返完成；CRC 中模板格式版本使用 u16 little-endian。模板测试 3 项、编码测试 6 项、Scheme 编码测试 6 项通过；格式、Clippy 和 diff 检查通过。监督复核发现测试覆盖与 CRC 首错顺序问题，经返工及用户授权修复后关闭。 |
| 3 | 已完成 | `422d183` | 确定性 ROI 栅格化、灰度、平滑、Sobel/NMS、滞后连接和模板提取完成；预处理测试 10 项、模板测试 3 项、格式、Clippy 和 diff 检查通过。用户明确触边规则为任意有效边缘触及 ROI 边界即返回 `EdgesTouchRoiBoundary`，对应首错和取消测试通过。 |
| 4 | 已完成 | `ee068e4` | 3-4 距离变换、确定性粗细搜索、双向评分和稳定并列裁决完成；距离测试 4 项、匹配测试 11 项、格式、Clippy 和 diff 检查通过。监督复核发现反向评分最大复杂度及测试覆盖不足，返工为有界反向标记缓冲并补齐手算评分、取消和真实细化候选测试后关闭。 |
| 5 | 未开始 | — | — |
| 6 | 未开始 | — | — |
| 7 | 未开始 | — | — |
| 8 | 未开始 | — | — |

## 样本门禁

- 真实 tuning 和 qualification 样本、许可及参考设备状态：尚未确认；步骤 5 前必须执行门禁。

## 参考设备资格

- 尚未执行。

## 遗留问题

- 无。
