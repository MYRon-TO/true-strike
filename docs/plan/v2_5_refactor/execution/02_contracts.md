# 阶段 2：通用领域类型与执行契约

## 1. 阶段目标

建立不依赖配置域、Inspection Actor/Worker/Core、GUI 或设备适配的稳定低层边界，为后续切断 `shape ↔ scheme ↔ inspection` 循环提供唯一类型来源。

## 2. 已批准架构决策

### D2.1 应用限制采用固定限制模型

采用固定限制模型，不采用运行时注入模型。原因：

1. 当前生产仅使用 `AppConfig::fixed()`，正式行为固定为 `1280 × 720`；
2. `Rgb8Image`、Shape ROI 合法性、Netpbm 容量和取消资源证明均依赖同一固定上界；
3. 注入模型会改变 Frame 构造签名和“Frame 构造后即有效”的语义，超出行为保持型重构的必要范围。

实施要求：

- Frame 固定上限及派生容量由 `domain` 中的单一来源定义；
- 删除 `AppConfig.max_frame_width`、`AppConfig.max_frame_height` 两个伪可配置字段；
- `Rgb8Image`、camera conversion、Shape ROI 栅格化和 Netpbm 共同读取该来源；
- `AppConfig` 继续持有运行时 deadline；其验证和错误分类保持不变；
- 模块迁移阶段继续使用顶层 `config`；workspace 阶段将 `AppConfig`、deadline 验证和兼容 `ConfigError` 迁入 `true-strike-application::config`，由 bootstrap 构造并向下传递已验证 policy；
- Frame 固定限制、`ValidatedFrameLimits` 及其算术校验归 `domain::limits`；`AppConfig::validate` 组合该固定验证结果，但不再拥有第二组宽高值；
- 不新增可修改 Frame 上限或环境变量入口。

### D2.2 契约归属

计划新增逻辑模块 `execution_contracts`，拥有：

- 取消 trigger/observer 与声明式取消契约；
- `ExecutableOperator`、执行上下文和执行结果；
- `FiniteF64`、Stage 输出类型和值、测量、缺陷和可视化值；
- 派生产物 descriptor、typed key 和 provider 接口；
- 输入、输出、执行和描述符所需的中性契约。

`scheme_config` 只消费这些类型；`inspection_runtime` 只执行这些契约。迁移期间允许旧路径 `pub use`，阶段 7 收敛公开 API 后删除临时路径。

### D2.3 ROI 兼容策略

`NormalizedRoi` 迁至 `domain::geometry`。首轮保持公开字段、裸 `f64`、现有验证位置和首错顺序，不顺带改为 `FiniteF64` 或私有字段。

## 3. 工作单元

### WU2.1 建立 geometry 与固定 Frame 限制

**执行顺序：** 阶段 1/CP1 通过后首先执行。

**目标/结果：** `domain` 成为 ROI 与 Frame 固定上限的唯一来源，不再依赖顶层 `config`。

**范围：**

- 新增 `domain::geometry`，迁移 `NormalizedRoi`；
- 在 `domain` 中建立唯一固定 Frame limits 类型/常量及安全派生容量；
- 让 `src/domain/frame.rs`、`src/camera/adapter.rs`、`src/shape/netpbm.rs` 和 Shape ROI 验证消费同一来源；
- 从 `AppConfig` 删除重复宽高字段，保留并调整固定配置验证；
- 临时保留旧路径 re-export，避免一次性扩大调用方改动。

**相关文件/符号：**

- `src/domain/mod.rs`、计划新增的 `src/domain/geometry.rs`、`src/domain/limits.rs`；
- `src/domain/frame.rs::Rgb8Image::try_from_packed_bytes`；
- `src/config.rs::{AppConfig, ValidatedFrameLimits, ConfigError}`；
- `src/camera/adapter.rs`；
- `src/shape/netpbm.rs`；
- `src/scheme/operators/color_mean_match.rs::NormalizedRoi`；
- `src/scheme/operators/shape_template_match/mod.rs` 的 ROI 关系验证。

**排除：**

- 不改变 `1280 × 720`；
- 不改变 Frame 错误优先级、长度检查或平台索引检查；
- 不改变 ROI 字段、验证规则或配置 JSON；
- 不迁移 GUI 表单。

**依赖：** CP1。

**验证命令：**

```bash
cargo test --lib domain::frame
cargo test --lib shape::netpbm
cargo test --lib color_measurement
cargo test --test config_domain --test config_codec
cargo test --test production_workflow
```

**验收条件：**

- `domain` 不再导入 `crate::config`；
- 固定 Frame 上限在生产代码中只有一个权威定义；
- `AppConfig` 不再暴露伪可配置宽高字段；
- Frame、camera、Shape、Netpbm 边界值及配置 canonical 编码保持不变；
- ROI 旧调用路径在迁移期仍可编译。

### WU2.2 提取有限数值、输出和描述值

**执行顺序：** WU2.1 后执行。

**目标/结果：** 配置与运行时共享值不再由 `scheme` 或 `inspection` 单方拥有。

**范围：**

- 迁移 `FiniteF64`、`StageOutputType`；
- 迁移 `StageOutputValue`、`StageOutputField`、`StageOutput`、`OrderedStageOutput`；
- 迁移 measurement、defect 和 visualization 的中性值类型；
- 保持配置 codec 仍显式控制整数/Float64 分类，不给 `FiniteF64` 随意增加 serde wire 表示；
- 保留旧路径 re-export，逐调用方迁移。

**相关文件/符号：**

- `src/scheme/model.rs::FiniteF64`；
- `src/scheme/registry.rs::StageOutputType`；
- `src/inspection/result.rs`；
- `src/scheme/codec.rs` 的浮点编码/解码；
- `src/inspection/artifact.rs` 的 `to_bits()` 缓存键；
- `src/inspection/operator.rs` 的输出/可视化契约断言。

**约束：**

- 保持 `-0.0` 位语义、NaN/Infinity 拒绝、指数语法和 canonical JSON；
- 不改变 measurement、defect、visualization 的归属校验；
- 不改变公开错误类型和错误码。

**依赖：** WU2.1。

**验证命令：**

```bash
cargo test --test config_codec --test config_domain
cargo test --lib inspection::operator
cargo test --lib inspection::artifact::tests
cargo test --test inspection_core
cargo test --test production_workflow
```

**验收条件：**

- `inspection::result` 不再依赖 `scheme::{FiniteF64, StageOutputType}`；
- 配置 golden、数值类别和 `-0.0` 相关测试保持一致；
- 输出和可视化契约断言保持原有失败分类。

### WU2.3 提取取消与算子执行契约

**执行顺序：** WU2.2 后执行。

**目标/结果：** Shape、内置算子和 Inspection Runtime 只依赖中性取消与执行接口。

**范围：**

- 迁移 `CancellationTrigger`、`CancellationObserver`；
- 分开保留任务级取消能力与声明式 `CancellationContract`，但归入同一低层逻辑边界；
- 迁移 `OperatorExecutionError`、`OperatorOutcome`、`BoundPriorOutput`、`ArtifactProvider`、`OperatorExecutionContext`、`ExecutableOperator`；
- 迁移 input/output/execution/cancellation contract 和断言所需中性结构；
- 保持 Actor 为 cancellation trigger 的唯一写端。

**相关文件/符号：**

- `src/inspection/cancellation.rs`；
- `src/inspection/operator.rs`；
- `src/scheme/registry.rs::{InputContract, OutputContract, ExecutionContract, CancellationContract, CancellationObservationMode}`；
- `src/inspection/core.rs`；
- `src/inspection/{actor.rs,worker.rs,message.rs}`；
- 两个正式内置算子 executable。

**排除：**

- 不移动具体算子实现；
- 不改变取消检查点、Acquire/Release 内存顺序、最大延迟或 grace period；
- 不改变 Core 短路顺序。

**依赖：** WU2.2。

**验证命令：**

```bash
cargo test --lib inspection::cancellation
cargo test --lib inspection::core::tests
cargo test --lib inspection::worker::tests
cargo test --lib inspection::actor::tests::cancellation
cargo test --test inspection_core --test inspection_actor
```

**验收条件：**

- 算子接口不再定义于 Actor/Worker/Core 所在运行时模块；
- Shape 可引用取消 observer 而不依赖 inspection runtime；
- Actor、Worker、Core、算子和 artifact 的取消行为与最大延迟契约不变。

### WU2.4 提取派生产物契约

**执行顺序：** WU2.3 后执行。

**目标/结果：** 派生产物描述、绑定和 provider 接口位于稳定边界，缓存实现仍留在适当运行时层。

**范围：**

- 迁移 artifact type、descriptor、bound key、请求/provider 契约；
- 保持 artifact 缓存键、类型擦除、并发共享和取消传播；
- 将缓存执行实现与描述/请求契约分离；
- 迁移 Registry 和 Plan 的 artifact 引用到新契约。

**相关文件/符号：**

- `src/inspection/artifact.rs`；
- `src/inspection/artifact_tests.rs`；
- `src/scheme/registry.rs::{OperatorRegistry::new_with_artifacts, artifact_descriptor}`；
- `src/scheme/plan.rs` 的 artifact 静态绑定。

**排除：**

- 不改变 artifact key 位表示、缓存命中规则和错误传播；
- 不移动 Plan builder；
- 不扩大公开内部实现。

**依赖：** WU2.3。

**验证命令：**

```bash
cargo test --lib inspection::artifact::tests
cargo test --lib scheme::registry::tests
cargo test --lib scheme::plan::tests
cargo test --test inspection_core
```

**验收条件：**

- `scheme::registry` 不再反向导入 `inspection::{artifact,result,operator}` 的契约定义；
- artifact 缓存、取消和静态绑定测试保持通过；
- 新边界不依赖配置、GUI、Actor、Worker 或 Core。

## 4. 阶段门禁

按 `01_baseline.md` 的 GUI 测试边界执行格式化、Clippy、构建、非 GUI 回归和验收索引；全量 GUI 相关测试由用户执行。

静态要求：

```text
domain               -/-> config, scheme, inspection, gui
execution_contracts  -/-> scheme, inspection_runtime, application, gui
```

## 5. Reviewer 检查点 CP2

**时机：** WU2.4 后、阶段 3 前。

**审查接口：** geometry/limits、数值 wire 语义、输出值、取消、operator 和 artifact 边界。

**主要风险：** 临时 re-export 形成第二权威、配置数值编码变化、取消时序变化、artifact key 位语义变化、固定 Frame 上限仍存在重复来源。

**通过条件：** 四个 WU 的验收条件全部满足；新低层模块无逆向依赖；未改变稳定行为。
