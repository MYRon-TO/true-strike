# v2.5 重构执行计划总览

## 1. 状态

- 计划状态：已审查，可执行
- 实施状态：阶段 1～5、CP1～CP4 已完成；阶段 6 待执行
- 独立审查：CP4 修复提交 `c609091` 获 OK with notes，主执行者复验自动门禁通过；用户 GUI 回执已记录，修复后 GUI 回归纳入 WU8.3
- 目标依据：[`../README.md`](../README.md)
- 正式行为依据：`docs/core/Architecture.md`、`docs/core/Contract.md`、`docs/core/Contract/SystemInvariants.md`
- 本目录只定义实施工作，不包含代码实现。
- 已接受延期项：架构门禁统一文档接入归 WU8.4。erased artifact seam 的跨 crate 可见性必须在阶段 7 前确定，并由 CP5 检查应用端口/组合根边界、CP6 检查 Cargo 公开 API 与依赖边界；CP4 修复不扩大可见性。CP3 的报告性备注（同组纯层序约束、`#[cfg(test)]` 扫描精度、测试内兼容路径）不阻塞，分别由阶段 7 crate 边界或后续清理处理。

## 2. 已确认约束

1. v2.5 是行为保持型架构重构，不新增业务能力。
2. 配置格式、算子语义、应用状态机、消息顺序、资源所有权和取消语义保持不变。
3. 先消除模块循环，再建立 workspace crate 边界。
4. 每个可交付工作单元必须通过对应自动化门禁。
5. GUI 外观、交互和真实设备相关测试不由自动化过程擅自执行，统一列入用户人工验收清单。
6. 本轮只编写计划，不修改生产代码、测试代码或正式规约。

## 3. 计划文件

| 文件 | 内容 | 状态 |
| --- | --- | --- |
| `00_overview.md` | 范围、决策、依赖、工作单元和检查点总览 | 已审查 |
| `01_baseline.md` | 基线固定、依赖检查、竞争测试和验收索引 | 已编制 |
| `02_contracts.md` | 通用领域类型和执行契约提取 | 已编制 |
| `03_shape.md` | Shape 算法解耦 | 已编制 |
| `04_scheme_plan.md` | 配置域、内置算子和 Inspection Plan 拆分 | 已编制 |
| `05_application.md` | Authoring、应用协议、算子身份和预览投影 | 已编制 |
| `06_gui_bootstrap.md` | GUI、生命周期和生产组合根解耦 | 已编制 |
| `07_workspace_tools.md` | Workspace crate、适配器、探针和依赖隔离 | 已编制 |
| `08_validation_docs.md` | 集成回归、人工验收和文档同步 | 已编制 |
| `09_manual_gui_checklist.md` | 交由用户执行的 GUI 与真实设备人工测试 | 已编制 |

## 4. 阶段主依赖

```text
阶段 1 → 阶段 2 → 阶段 3 → 阶段 4 → 阶段 5 → 阶段 6 → 阶段 7 → 阶段 8
```

阶段 6 中不依赖阶段 5 最终投影实现的局部准备，可在阶段 4 完成后并行；合并前必须确认 GUI 只依赖最终应用端口。

## 5. 已批准的关键决策

1. 应用限制采用固定限制模型：Frame 上限由 `domain` 单一来源定义，删除 `AppConfig` 中重复宽高字段。
2. `NormalizedRoi` 归 `domain::geometry`；执行、取消、输出和 artifact 契约归 `execution_contracts`。
3. 配置验证只消费声明式 descriptor catalog；具体 executable registry 归 `builtin_operators`。
4. `inspection_plan` 是 validated config、descriptor、artifact 与 executable 的唯一汇合点。
5. 内置算子 ID 只在 `builtin_operators` 定义；应用通过注入的 catalog/projector 向 GUI 提供能力和展示 DTO。
6. `application::authoring` 拥有用例 DTO 与服务端口；具体算法桥接由 bootstrap 组合层注入。
7. GUI 只依赖 `ApplicationPort` 与只读 DTO；bootstrap 是唯一生产组合根。
8. 最终采用七个生产 crate 加一个 tools crate；合并 crate 内的逻辑方向继续由模块依赖检查约束。
9. 验收索引采用机器清单与真实测试枚举校验，拒绝零测试和仅字符串断言。
10. 所有 GUI test target、GUI 交互和真实设备测试均先联系用户，由用户执行并回传结果。

## 6. 执行管理规则

1. 每个工作单元开始前确认依赖、修改范围、验收条件和命令。
2. Worker 不得自行改变架构、产品行为或工作单元范围。
3. 工作单元完成后先核对计划和验证结果，再决定接受、返工或重规划。
4. 每个阶段形成一致、可验证状态后提交；不提交已知失败或不完整状态。
5. 在契约提取、应用边界收敛、workspace 拆分和最终集成处设置 Reviewer 检查点。
6. Reviewer 发现的问题由主执行者核实后裁决，不直接扩大范围。
7. 遇到必须改变稳定行为、正式规约或非目标范围的情况时停止并联系用户。

## 7. 工作单元依赖与并行性

| 阶段 | 工作单元 | 依赖 | 并行性 |
| --- | --- | --- | --- |
| 1 | WU1.1 基线 | 无 | 首先执行 |
| 1 | WU1.2 Camera 竞争修复 | WU1.1 | 可与 WU1.3 并行，文件不得重叠 |
| 1 | WU1.3 验收索引 | WU1.1 | 可与 WU1.2 并行 |
| 1 | WU1.4 基线门禁 | WU1.2、WU1.3 | 顺序 |
| 2 | WU2.1～WU2.4 契约提取 | CP1 | 顺序，避免共享类型迁移冲突 |
| 3 | WU3.1～WU3.3 Shape 解耦 | CP2 | 顺序 |
| 4 | WU4.1～WU4.4 配置/算子/Plan/Runtime | 阶段 3 | 顺序，高耦合边界 |
| 5 | WU5.1～WU5.4 Application/GUI 投影 | CP3 | 顺序 |
| 6 | WU6.1～WU6.4 Port/Bootstrap/GUI | CP4 | 顺序 |
| 7 | WU7.1～WU7.5 Workspace/Tools | CP5 | 顺序，共享 manifests |
| 8 | WU8.1 集成门禁 | CP6 | 首先执行 |
| 8 | WU8.2 行为审计、WU8.3 用户验收、WU8.4 文档 | WU8.1 | 可并行；各自文件和权限边界独立 |

## 8. Reviewer 检查点

| 检查点 | 边界 | 重点 |
| --- | --- | --- |
| CP1 | 阶段 1 后 | 测试真实性、Camera happens-before、依赖基线 |
| CP2 | 阶段 2 后 | 低层契约、wire/bit 语义、取消和 artifact |
| CP3 | 阶段 4 后 | 配置/算子/Plan/Runtime 单向依赖 |
| CP4 | 阶段 5 后 | 已通过；authoring、身份权威、预览投影与 GUI 消费；非阻塞项见阶段 5 审查记录 |
| CP5 | 阶段 6 后 | ApplicationPort、唯一 bootstrap、关机所有权 |
| CP6 | 阶段 7 后 | Cargo 边界、公开 API、依赖和工具隔离 |
| Final | 阶段 8 后 | 全目标、行为等价、用户回执和文档 |

## 9. Worker 会话与提交策略

1. 默认每个独立 WU 使用 fresh Worker；紧邻且高度耦合的后续 WU，仅在前一 WU 已接受且上下文仍有效时复用。
2. WU1.2/WU1.3 可并行；阶段 8 的审计、用户验收和文档可并行。其余 WU 默认顺序执行。
3. Worker 不提交。主执行者在每个已验证 WU 或小型耦合批次后创建一个提交。
4. workspace 阶段共享根 manifest，始终保持一个 writer，禁止并行修改 manifests。
5. GUI 测试回执是阶段 5、6、7、8 的验收证据，不是可跳过的附注。

## 10. 总体验收命令

自动命令以各阶段文件为准。workspace 建立后的通用构建门禁为：

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --workspace --all-targets --all-features
git diff --check
```

测试门禁按权限拆分：实施者运行非 GUI crate/target；用户运行 GUI target 与两轮 `cargo test --workspace --all-targets --all-features`。
