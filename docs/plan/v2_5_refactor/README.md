# v2.5 架构重构实施目标

## 1. 目的

v2.5 是行为保持型架构重构版本，目标是消除模块循环依赖，明确配置、算法、执行、应用、基础设施和 GUI 的边界，并通过 Rust 模块或 crate 依赖约束这些边界。

本版本不新增检测业务能力，不改变配置文件格式、算子业务语义、应用状态机、消息交付语义和资源生命周期。正式行为仍以[系统架构](../../core/Architecture.md)、[行为规约](../../core/Contract.md)和[系统级不变量](../../core/Contract/SystemInvariants.md)为准；本文定义 v2.5 的实施范围、顺序和验收标准。

## 2. 当前基线

当前代码主要分为以下区域：

| 区域 | 现有模块 | 当前职责 |
| --- | --- | --- |
| 基础类型 | `domain`、`config` | Frame、标识、时间和应用限制 |
| 基础设施 | `frame_store`、`camera` | 最新帧、Camera Actor 和 V4L 适配 |
| 图像算法 | `shape` | 轮廓预处理、模板、匹配和编码 |
| 配置与算子 | `scheme` | 配置模型、编解码、验证、注册表、执行计划和具体算子 |
| 检查运行时 | `inspection` | 执行契约、Core、Worker、Actor、取消和结果 |
| 应用层 | `app_controller`、`lifecycle` | 用例编排、状态所有权、启动和关闭 |
| 展示层 | `gui` | iced 界面、表单、交互和展示 |
| 资格验证 | `runtime`、`shape::qualification`、`examples` | 技术探针和验收工具 |

现有主要依赖问题为：

```text
scheme ↔ inspection
scheme ↔ shape
shape → inspection
gui ↔ lifecycle
```

此外还存在以下边界问题：

1. `scheme` 同时承担配置域、执行协议、执行计划和具体算子实现；
2. `NormalizedRoi` 属于具体颜色算子，但被轮廓算法和应用协议复用；
3. App Controller 公共消息直接暴露具体颜色和轮廓算法类型；
4. 算子目录是数据驱动的，但 GUI 和快照投影仍按算子 ID 硬编码；
5. 所有模块位于同一个 crate，Cargo 无法阻止逆向依赖；
6. `nokhwa`、资格验证代码和技术探针进入正式库依赖或公开 API；
7. Frame 限制同时存在于常量和 `AppConfig` 字段中，验证结果未注入使用方；
8. 验收索引只检查测试名称字符串，不能证明对应测试存在；
9. Camera Actor 的双设备停止测试存在调度竞争，全量测试曾失败而单独重跑通过；
10. README 和架构文档与当前 v2 实现存在版本漂移。

## 3. 实施原则

1. 先固定依赖方向和稳定契约，再移动实现；
2. 重构期间保持现有业务行为、错误分类、状态转换和消息顺序；
3. 先在模块层消除循环，再拆分 crate，禁止通过跨 crate 复制类型规避依赖问题；
4. 基础模块不得依赖应用、GUI、具体设备适配或具体算子；
5. 图像算法只接收显式输入，不读取配置、AppState、GUI 状态或全局业务状态；
6. GUI 只依赖应用端口和只读展示 DTO，不创建生产组件图；
7. 资格验证和探针不得扩大生产依赖或正式公共 API；
8. 每个迁移阶段必须保持格式化、Clippy、编译和测试门禁通过；
9. 不以一次性大规模改名替代边界调整，避免无效变更扩大审查范围。

## 4. 目标依赖结构

### 4.1 逻辑模块

目标结构如下，名称可在实施时微调，但职责和依赖方向不得改变：

```text
domain
├── identifiers
├── time
├── frame
└── geometry

execution_contracts
├── cancellation
├── operator
├── output
├── artifact
└── descriptor

vision_shape
├── preprocess
├── matching
├── distance
├── template
└── codec

scheme_config
├── model
├── codec
├── validation
├── mutation
└── storage

builtin_operators
├── registry
├── color_mean_match
├── color_measurement
└── shape_template_match

inspection_plan
└── builder

inspection_runtime
├── core
├── worker
└── actor

application
├── commands
├── state
├── snapshot
├── authoring
└── controller

runtime_components
├── camera_contracts
├── camera_actor
├── frame_store
└── scheme_manager

adapters
└── camera_v4l

gui_iced
bootstrap
```

### 4.2 允许的依赖方向

`A → B` 表示 A 可以依赖 B：

```text
vision_shape       → domain + execution_contracts
scheme_config      → domain + execution_contracts
builtin_operators  → domain + execution_contracts + vision_shape + scheme_config
inspection_plan    → execution_contracts + scheme_config + builtin_operators
inspection_runtime → domain + execution_contracts + inspection_plan
runtime_components → domain + execution_contracts + scheme_config
                     + inspection_plan + inspection_runtime
application        → domain + execution_contracts + scheme_config
                     + inspection_plan + inspection_runtime + runtime_components
adapters           → domain + runtime_components::camera_contracts
gui_iced           → domain + application
bootstrap          → application + runtime_components + adapters
                     + builtin_operators + gui_iced
```

禁止以下依赖：

- `domain` 依赖其他业务层；
- `vision_shape` 依赖 `scheme_config`、具体算子或 Inspection Actor/Worker/Core；
- `scheme_config` 依赖具体算子和 Inspection Actor/Worker/Core；
- `inspection_runtime` 依赖 GUI、设备适配和 App Controller；
- `application` 依赖 GUI；
- `application` 依赖具体设备适配；
- `gui_iced` 依赖 `bootstrap` 或生产组件装配实现；
- `bootstrap` 被任何下层模块反向依赖。

## 5. 必须完成的重构目标

### 5.1 提取通用领域和执行契约

1. 将 `NormalizedRoi` 移至 `domain::geometry` 或等价的中立模块；
2. 将取消观察、算子执行接口、执行上下文、输出值、可视化值和派生产物契约从 Inspection 运行时中提取；
3. 将 `FiniteF64`、`StageOutputType` 等跨配置和执行边界共享的类型放入稳定的低层契约；
4. 保持现有类型约束、构造校验、错误码和序列化表示不变；
5. `shape` 中不得再出现对 `scheme` 或 Inspection Actor/Worker/Core 的依赖。

### 5.2 拆分配置域、算子实现和执行计划

1. `scheme_config` 只负责配置模型、编解码、验证、草稿修改和存储；
2. 将 `color_mean_match`、`color_measurement` 和 `shape_template_match` 移至 `builtin_operators`；
3. 将可执行算子注册和正式内置算子装配移出配置域；
4. 将 `InspectionPlan` 和构建逻辑移至独立计划边界；
5. 配置验证只能依赖声明式算子描述，不得依赖 Actor、Worker 或 Core；
6. 禁止 `scheme_config ↔ inspection_runtime` 和 `scheme_config ↔ vision_shape` 循环。

### 5.3 收敛算子身份和展示扩展点

1. 每个内置算子 ID 只能有一个权威定义；
2. GUI 不得重复定义内置算子 ID 字符串；
3. 保留 `OperatorEditorCatalog` 的只读目录语义；
4. 为已知算子保留专用表单，为未知表单项保持可见但禁用；
5. App Controller 快照投影不得通过散落的字符串匹配解析具体算子参数；
6. 将算子预览投影集中到注册的展示适配器或类型化投影边界；
7. 新增算子时，不得要求修改无关算法、Inspection Core 或生命周期模块。

### 5.4 建立独立的编辑辅助边界

1. 将颜色目标提取和轮廓模板提取的请求、候选、失败类型和服务接口集中到 `authoring` 边界；
2. App Controller 命令协议依赖用例 DTO，不直接依赖具体算子内部类型；
3. 保持候选固定 Frame、ROI、草稿版本和会话身份的现有规则；
4. 保持候选只在用户确认后通过单次 `DraftMutation` 提交；
5. 图像计算继续在独立阻塞执行环境运行，不得进入 GUI 或 Actor 处理线程。

### 5.5 修复启动和 GUI 组合方向

1. `main.rs` 或新的 `bootstrap` 模块成为唯一生产组合根；
2. 删除 `lifecycle → gui → lifecycle` 循环；
3. GUI 通过注入的应用启动工厂或应用端口取得运行能力；
4. GUI 不直接构造 Camera、Inspection、Scheme Manager 或正式算子注册表；
5. 生命周期和关机所有权继续满足现有状态机及资源释放顺序；
6. 测试能够在不加载真实 V4L 适配器的情况下启动 GUI 应用边界。

### 5.6 统一应用限制来源

实施时必须明确选择以下一种模型：

- **固定限制模型**：删除 `AppConfig` 中与类型级常量重复的可修改字段；或
- **注入限制模型**：将 `ValidatedFrameLimits` 注入 Frame 构造、摄像头转换和相关算法边界。

禁止继续保留“配置可修改但使用方读取另一组常量”的双重来源。

### 5.7 清理生产依赖和开发工具

1. 将生产摄像头类型改名为 `V4lCameraFactory`；确需兼容时使用明确的弃用别名；
2. `nokhwa` 不得继续作为正式生产依赖，仅由独立探针或开发工具使用；
3. 将 `runtime` 技术探针移出正式库 API；
4. 将 shape qualification 和报告检查代码移至测试支持模块、工具 crate 或明确的非默认 feature；
5. 生产依赖树不得因探针启用无关图像格式、平台摄像头绑定或资格验证散列能力；
6. 保留正式 V4L、JPEG 解码、iced 和运行时所需的最小特性集合。

### 5.8 用 Cargo 强制边界

在模块依赖单向化后，将项目拆分为少量 workspace crate。建议边界为：

```text
true-strike-domain
true-strike-vision
true-strike-inspection
true-strike-application
true-strike-adapters
true-strike-gui
true-strike-bin
```

可以根据迁移结果合并相邻 crate，但必须满足：

1. Cargo 依赖图无循环；
2. GUI 和 V4L 依赖不进入 domain、vision 和纯检查核心；
3. 纯配置及算法测试不需要链接 iced、wgpu、rfd 或 V4L；
4. 内部模块默认私有，只公开跨 crate 必需的稳定边界；
5. examples 和 qualification 工具使用正式公开边界，不通过扩大内部 API 获取实现细节。

## 6. 测试和文档目标

### 6.1 测试可靠性

1. 修复双设备停止测试的调度竞争；
2. 测试必须等待 Stop 已进入权威 Actor 裁决边界后再释放采集阻塞点；
3. 对相关并发测试执行重复运行，确认结果不依赖 Tokio 或操作系统调度；
4. 不得通过增加任意 sleep 掩盖竞争；
5. 重构前后的状态、资源、取消和可靠响应测试必须保持等价覆盖。

### 6.2 验收索引

`tests/v1_acceptance.rs` 不得继续只验证测试名称字符串非空。应选择以下方式之一：

1. 将共享验收场景提取为可直接调用的测试函数；
2. 生成并校验测试目标清单；
3. 将纯文字覆盖矩阵移至文档，并由实际测试目标提供可执行证明。

删除或改名测试后，验收索引必须能够失败或在同一变更中更新。

### 6.3 文档同步

至少更新：

- 根目录 `README.md` 的当前版本和已实现能力；
- `docs/core/Architecture.md` 的模块、组件和依赖方向；
- 算子、Inspection Plan、编辑辅助和启动组合相关规约；
- 当前生产阶段预览中的 Shape 可视化类型；
- 资格验证工具的位置和执行方式；
- workspace 和各 crate 的职责说明。

文档不得继续把已实现的 v2 能力描述为阶段 1 探针。

## 7. 实施阶段与依赖

| 阶段 | 名称 | 主要结果 | 发布属性 | 依赖 |
| --- | --- | --- | --- | --- |
| 1 | 基线固定与竞争修复 | 全量测试稳定、依赖规则和行为基线明确 | 必须 | 当前 v2.x 基线 |
| 2 | 通用类型与执行契约 | 中立 ROI、取消、输出、算子和产物契约 | 必须 | 阶段 1 |
| 3 | Shape 算法解耦 | `shape` 不再依赖 `scheme` 和检查运行时 | 必须 | 阶段 2 |
| 4 | 配置、算子和 Plan 拆分 | 配置域纯化，具体算子与计划构建独立 | 必须 | 阶段 2～3 |
| 5 | 应用协议和投影收敛 | Authoring 边界、单一算子身份、集中预览投影 | 必须 | 阶段 4 |
| 6 | 启动组合解耦 | 唯一 bootstrap，GUI 与 lifecycle 无循环 | 必须 | 阶段 5 |
| 7 | Cargo 与工具隔离 | workspace 边界、最小生产依赖、探针隔离 | 必须 | 阶段 3～6 |
| 8 | 回归和文档验收 | 全量回归、重复并发测试、文档同步 | 必须 | 阶段 1～7 |

主线依赖：

```text
1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → v2.5
```

阶段 6 可以在阶段 4 完成后与阶段 5 的局部工作并行，但合并前必须确认 GUI 只依赖最终应用端口。

## 8. 行为保持要求

重构不得改变以下外部行为：

1. 配置继续只使用当前 `format_version = 2`；
2. SchemeId、StageId、OperatorId、错误码和配置字段含义保持不变；
3. App Controller 继续唯一持有 `ApplicationLifecycle` 和 `AppState`；
4. Camera Actor、Inspection Actor 和 Latest Frame Store 的权威所有权保持不变；
5. 检查申请继续固定 Frame、Plan、会话和方案版本；
6. 测试检查、生产检查、颜色提取和轮廓提取保持现有业务结果；
7. `ReturnHome`、Shutdown、取消和超时的裁决顺序保持不变；
8. GUI 不取得可执行算子、可变草稿、真实摄像头或设备控制能力；
9. 不以重构为由修改颜色或轮廓算法参数、阈值、确定性和资源上界；
10. 不改变配置文件的规范编码结果。

确需改变稳定行为时，必须先修订正式规约，并从 v2.5 重构变更中单独列出。

## 9. 质量门禁

每个阶段至少执行：

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-targets --all-features
cargo build --workspace --all-targets --all-features
git diff --check
```

在 workspace 建立前，使用对应的单 crate 命令。

另需满足：

1. 增加自动依赖边界检查，禁止本计划列出的逆向依赖；
2. 全量测试至少连续执行两次且结果一致；
3. Camera Actor 相关竞争测试重复执行不少于 100 次；
4. 纯 domain、vision、scheme-config 和 inspection-core 测试可独立运行；
5. `cargo tree` 证明生产目标不依赖 `nokhwa` 和资格验证专用依赖；
6. 重构前已有配置 golden tests、算法资格验证和端到端工作流测试全部通过；
7. 真实摄像头验收继续使用现有人工步骤，不由自动化测试擅自打开设备。

## 10. v2.5 完成标准

只有同时满足以下条件，才可标记 v2.5 完成：

1. `scheme`、`inspection` 和 `shape` 之间不存在循环依赖；
2. GUI 和生命周期之间不存在循环依赖；
3. 配置域不包含具体算子执行实现；
4. Shape 算法不依赖配置域或检查运行时；
5. 生产组合只有一个明确的 bootstrap；
6. App Controller 公共协议不泄漏具体算子内部类型；
7. 算子 ID 和预览投影不存在散落的重复权威；
8. 应用限制只有一个权威来源；
9. Cargo 能够阻止主要逆向依赖；
10. 生产依赖和资格验证依赖已经隔离；
11. 并发测试稳定，验收索引能够关联真实测试；
12. 全量质量门禁、业务回归和文档同步全部完成。

## 11. 非目标

v2.5 不包含：

- 新增检测算子；
- 修改颜色或轮廓算法；
- 配置格式升级或旧格式迁移；
- 通用插件系统或运行期动态加载；
- 通用 GUI 表单生成器；
- 多摄像头同时采集；
- 数据库、配置热重载或分布式执行；
- 以性能优化为名改变现有确定性和取消语义。

实施中若发现必须改变上述范围，应停止对应工作，先修订版本范围和正式规约。