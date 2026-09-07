# 阶段 4：配置域、内置算子与 Inspection Plan 拆分

## 1. 阶段目标

把现有 `scheme` 拆为声明式配置域、内置算子实现和执行计划边界，并让 Inspection Runtime 只依赖最终 Plan 与低层执行契约。

## 2. 已批准架构决策

1. `scheme_config` 拥有 model、codec、validation、mutation、storage，不拥有 executable、运行时 builder 或正式算子装配。
2. 中性的参数 schema、输入/输出/执行/取消描述类型位于 `execution_contracts::descriptor`；`scheme_config::validation` 通过只读 descriptor catalog 接口验证。
3. `builtin_operators` 是内置算子 ID、descriptor、配置适配、executable builder 和正式注册装配的唯一权威。
4. `OperatorRegistry::formal()` 迁出配置域；阶段 4 由现有 composition boundary 注入已验证 deadline/policy，阶段 6 再将该装配原样迁入唯一 bootstrap。
5. `inspection_plan` 是配置与 executable 的唯一汇合点，保持 immutable registry、静态绑定和一次性发布语义。
6. `inspection_runtime` 不读取 `scheme_config`，只消费构建完成的 Plan 和执行契约。
7. 正式注册算子仍只有 `color_mean_match`、`shape_template_match`；`color_measurement` 是共享实现，不新增第三个注册算子。

## 3. 工作单元

### WU4.1 纯化配置域与声明式 descriptor catalog

**执行顺序：** 阶段 3 通过后首先执行。

**目标/结果：** 配置解析、校验和修改不依赖具体算子 executable、Shape 算法或 Inspection Runtime。

**范围：**

- 建立 `scheme_config` 逻辑模块；
- 迁移 model、codec、error、expression、validation、mutation、storage；
- 将 registry 中中性 schema/contract/descriptor 类型迁至低层 descriptor 模块；
- 定义只读 `OperatorDescriptorCatalog`/等价接口供 validation 与编辑目录消费；
- 移除 validation 对 runtime builder 的访问；
- 保持配置 `format_version = 2`、字段、错误码、首错顺序和 canonical encoding。

**相关文件/符号：**

- `src/scheme/{model.rs,codec.rs,error.rs,expression.rs,validation.rs,mutation.rs,storage.rs}`；
- `src/scheme/registry.rs` 中 schema、contract、`OperatorDescriptor`；
- `src/scheme/registry/validation.rs`；
- `src/scheme/{codec_tests.rs,validation_tests.rs,mutation_tests.rs}`；
- `tests/{config_codec.rs,config_domain.rs}`。

**排除：**

- 不移动具体算子 executable；
- 不改变配置格式；
- 不让配置域直接依赖 `vision_shape`；
- 不在本 WU 处理 GUI catalog。

**依赖：** 阶段 3。

**验证命令：**

```bash
cargo test --lib scheme::codec
cargo test --lib scheme::validation
cargo test --lib scheme::mutation
cargo test --test config_codec --test config_domain
```

**验收条件：**

- 配置域无具体算子、Shape 和 Inspection Actor/Worker/Core 依赖；
- descriptor catalog 不暴露 runtime builder；
- 配置 golden、错误码、validation 与 mutation 测试保持通过。

### WU4.2 拆出内置算子与正式 registry

**执行顺序：** WU4.1 后执行。

**目标/结果：** 具体算法、配置适配和 executable factory 由 `builtin_operators` 拥有，配置域只看声明式 descriptor。

**范围：**

- 迁移 `color_mean_match`、`shape_template_match` 和共享 `color_measurement`；
- 建立内置 registry，组合 descriptor、runtime builder 和 artifact descriptor；
- 确保每个内置算子 ID 只有一个权威定义；
- 将 `OperatorRegistry::formal()` 的装配职责迁出配置域；
- 让 cancellation grace/policy 由现有 composition boundary 提供的已验证配置传入；阶段 6 只迁移装配位置，不在 registry 内重新读取另一套常量；
- 保持两个正式算子的 descriptor、顺序、schema 和构建行为。

**相关文件/符号：**

- `src/scheme/operators/`；
- `src/scheme/registry.rs::{OperatorBuilder, OperatorRegistry, formal, new_with_artifacts}`；
- `src/scheme/registry_tests/`；
- `src/scheme/operators/*_tests*`；
- `src/config.rs` 的运行时 deadline；
- `src/lifecycle.rs` 的 registry 装配调用。

**排除：**

- 不新增插件系统或动态注册；
- 不改变算法参数、阈值、输出、取消点；
- 不将 GUI editor factory 放入 executable registry。

**依赖：** WU4.1。

**验证命令：**

```bash
cargo test --lib scheme::registry::tests
cargo test --lib scheme::operators::color_mean_match
cargo test --lib scheme::operators::color_measurement
cargo test --lib scheme::operators::shape_template_match
cargo test --test color_extraction_workflow
cargo test --test production_workflow
```

**验收条件：**

- 配置域不包含 executable 或正式注册装配；
- 正式 registry 恰好注册两个算子且 ID 无重复定义；
- descriptor 完整性、算法结果和 cancellation contract 不变；
- 新增算子不需要修改配置 codec、Inspection Core 或生命周期实现。

### WU4.3 提取 Inspection Plan 边界

**执行顺序：** WU4.2 后执行。

**目标/结果：** Plan 构建成为配置、descriptor、artifact 和 executable 的显式单向汇合点。

**范围：**

- 迁移 `InspectionPlan`、`ExecutableStage`、`FrameAccess` 和 `build_inspection_plan`；
- builder 输入为 validated config、immutable descriptor/runtime registry 和所需 policy；
- 保持 enabled stage 过滤、prior output/artifact 静态绑定、decision expression 绑定、artifact descriptor 快照；
- 保持 builder panic/失败时不发布部分 Plan；
- `scheme_manager` 只在 validated boundary 构建并原子发布 Plan。

**相关文件/符号：**

- `src/scheme/plan.rs`、`src/scheme/plan_tests.rs`；
- `src/scheme/manager.rs`；
- `src/inspection/{message.rs,actor.rs,actor/actor_state.rs,core.rs}`；
- `build_inspection_plan`；
- `prior_output_and_artifact_parameters_are_statically_bound`；
- `builder_panic_does_not_publish_a_partial_plan`。

**排除：**

- 不改变 stage 顺序、disabled stage 校验或发布规则；
- 不使 Plan builder 可变更 registry；
- 不修改 Scheme Manager 的所有权语义。

**依赖：** WU4.2。

**验证命令：**

```bash
cargo test --lib scheme::plan::tests
cargo test --lib scheme::manager
cargo test --test inspection_core
cargo test --test production_workflow
cargo test --test edit_workflow
```

**验收条件：**

- Plan 不再属于配置域；
- validation 与 Plan builder 使用同一不可变 descriptor 来源；
- enabled/disabled、静态绑定、快照和原子发布测试保持通过。

### WU4.4 收敛 Inspection Runtime 依赖

**执行顺序：** WU4.3 后执行。

**目标/结果：** Core、Worker 和 Actor 不再回引配置域或具体算子。

**范围：**

- 将 `inspection::{core,worker,actor,message}` 的输入切换到 `inspection_plan` 和 `execution_contracts`；
- 将 expression 执行所需的已绑定形式放入 Plan，避免 Core 读取原始 scheme config；
- 保持任务固定 Frame、Plan、session、scheme version；
- 保持 Core 输出归属检查、短路、取消、超时和 Actor 裁决顺序。

**相关文件/符号：**

- `src/inspection/{core.rs,worker.rs,actor.rs,message.rs,result.rs,presentation.rs}`；
- `src/inspection/actor/actor_state.rs`；
- `src/inspection/core_tests/`、`actor_tests/`、`worker_tests.rs`；
- `tests/{inspection_core.rs,inspection_actor.rs}`。

**排除：**

- 不修改状态机或 mailbox 语义；
- 不调整超时和取消宽限；
- 不直接依赖 `builtin_operators`。

**依赖：** WU4.3。

**验证命令：**

```bash
cargo test --lib inspection::core::tests
cargo test --lib inspection::worker::tests
cargo test --lib inspection::actor::tests
cargo test --test inspection_core --test inspection_actor
cargo test --test production_workflow --test shutdown_workflow
```

**验收条件：**

- Inspection Runtime 生产代码无 `scheme_config`、`builtin_operators` 和 `vision_shape` 依赖；
- `scheme_config ↔ inspection_runtime`、`scheme_config ↔ vision_shape` 循环消失；
- 状态、资源、取消、结果和可靠响应覆盖与基线等价。

## 4. 阶段依赖图

```text
WU4.1 配置域与声明描述
  → WU4.2 内置算子与正式 registry
  → WU4.3 Inspection Plan
  → WU4.4 Inspection Runtime
```

本阶段高度耦合，默认顺序执行，不安排并行 writer。

本阶段不自行运行 GUI test target。若全量测试命令会包含 GUI 测试，先联系用户按 `09_manual_gui_checklist.md` 执行并回传结果。

## 5. Reviewer 检查点 CP3

**时机：** WU4.4 后。

**审查接口：** descriptor 权威、runtime builder、Plan 静态绑定、Scheme Manager 发布、Inspection Runtime 输入。

**主要风险：** descriptor 复制导致漂移、Plan 部分发布、Core 重新读取配置、具体算子泄漏到 runtime、registry policy 使用未验证常量。

**通过条件：** 三个核心循环已在模块层消除；配置和执行行为保持不变；阶段 5 可只通过应用端口消费新边界。
