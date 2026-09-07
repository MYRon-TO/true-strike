# 项目文档

## 通用约定

### 术语

- **命令**：GUI 或应用运行环境向 App Controller 发出的操作请求；
- **申请**：App Controller 向 Actor 发出的、可能被业务状态拒绝的操作请求；
- **控制请求**：应用生命周期协调方要求组件停止或关闭的请求；
- **任务**：Actor 向 Worker 提交的工作；
- **输出**：Worker 返回 Actor 的任务终止结果；
- **事件**：Actor 向 App Controller 发送的异步领域事实；
- **投影**：组件发布的可替换最新状态。

### 规范用语

- **必须、不得**：强制约束；
- **应当**：无特殊理由时必须遵守；
- **可以**：允许但不要求；
- **待定义**：仅为预留项，不构成有效约定。

### 资源与所有权术语

- **资源**：具有明确创建、持有、转移或共享以及释放边界的值、对象或外部能力；
- **持有**：组件对资源的生命周期负有释放责任，并可以在规约允许的范围内使用该资源；
- **唯一持有**：同一逻辑资源在同一时刻只有一个持有者；
- **共享持有**：多个持有者通过彼此独立的不可变共享引用使用同一对象；
- **临时持有**：资源只在一次命令、消息处理或同步调用期间存在，尚未进入已提交状态；
- **借用**：在限定调用或处理边界内临时访问资源，不取得释放责任，也不得使引用越过该边界；
- **转移**：释放责任从发送方移交给接收方；转移完成后，发送方不得再访问该值；
- **复制共享引用**：产生一个新的独立持有者，不转移或复制底层不可变对象；
- **释放引用**：当前持有者放弃自己的共享引用，不保证底层对象立即销毁；
- **销毁对象**：最后一个持有者释放后结束底层对象的物理存活期；
- **逻辑有效期**：资源可以作为当前领域状态或操作依据的期间；
- **物理存活期**：底层对象因仍被持有而实际存在的期间，可以长于逻辑有效期。

### 默认行为

除非文档另有说明：

- 未明确允许的状态转换均非法；
- 操作失败不改变状态或已提交资源；
- 系统不进行隐式重试；
- 状态和资源变化必须显式定义；
- 实现不得自行扩展未定义行为。

## 文档索引

- [系统范围（v1）](./core/Scope/v1.md)：v1 目标、功能范围和版本边界；
- [系统范围（v1.5）](./core/Scope/v1_5.md)：v1.5 GUI、阶段选择、ROI 交互和预览稳定性范围；
- [系统范围（v2）](./core/Scope/v2.md)：v2 颜色与轮廓检测能力、编辑辅助、优先级和验收边界；
- [v2 开发总计划](./plan/v2/README.md)：v2 实施阶段、依赖、质量门禁和发布边界；
- [系统架构](./core/Architecture.md)：组件、状态所有权、依赖方向和执行边界；
- [行为规约](./core/Contract.md)：行为规约索引、基础约束和系统级不变量；
  - [用例与命令](./core/Contract/UseCases.md)：端到端用例、命令边界和错误顺序，包括颜色目标提取及 GUI 单次确认协议；
  - [状态机](./core/Contract/StateMachines.md)：应用生命周期、应用模式和 Actor 状态转换；
  - [消息规约](./core/Contract/Messages.md)：异步消息、请求响应、领域事件、投影、只读目录注入和组件控制消息；
  - [资源生命周期](./core/Contract/Resources.md)：运行期资源的创建、持有、共享、转移和释放边界，包括颜色候选固定 Frame；
  - [执行、并发与取消](./core/Contract/ExecutionAndCancellation.md)：执行边界、时间语义、协作式取消、颜色提取阻塞边界和竞争裁决；
  - [配置、方案与算子](./core/Contract/SchemeAndOperators.md)：方案构建边界、所有权和算子规约；
  - [配置文件格式](./core/Contract/ConfigFileFormat.md)：当前 v2 配置文件的 JSON 表示、AST 与引用编码、读写错误边界和格式演进；
  - [判定表达式](./core/Contract/DecisionExpression.md)：判定表达式的封闭 AST、值类型、操作符、静态类型规则和结构限制；
  - [算子编辑目录与引用候选](./core/Contract/OperatorEditorCatalog.md)：只读目录、引用候选、局部类型过滤、本地表单和失效状态；
  - [算子描述符](./core/Contract/OperatorDescriptor.md)：具体算子的参数、输入输出、构建、执行、错误、取消、派生产物与编辑目录元数据契约；
  - [规范 Frame](./core/Contract/FrameFormat.md)：v1 图像类型、内存布局、构造和采集边界转换；
  - [系统级不变量](./core/Contract/SystemInvariants.md)：按正确性性质分类的跨组件核心不变量；
  - [系统级不变量整理与维护指南](./core/Contract/SystemInvariantsGuide.md)：双轴检查框架、覆盖矩阵和维护方法。
- 现有算子：文档统一位于 `./core/operators/` 目录；
  - [ROI 颜色均值匹配算子](./core/Operators/ColorMeanMatch.md)：`color_mean_match` 的 v2 阈值、共享颜色测量和完整具体算子规约；
  - [轮廓模板匹配算子](./core/Operators/ShapeTemplateMatch.md)：`shape_template_match` 的模板编码、固定预处理、搜索评分、输出、取消、资源与所有权正式规约（代码注册留待后续阶段）；


## v2.5 重构前基线（WU1.1）

记录日期：2026-06-29；分支：`refactor`。

### 公开模块与生产依赖

`src/lib.rs` 当前公开 `app_controller`、`camera`、`config`、`domain`、`frame_store`、`gui`、`inspection`、`lifecycle`、`logging`、`runtime`、`scheme`、`shape`。根 `Cargo.toml` 的 `[dependencies]` 基线为：`arc-swap =1.7.1`、`iced 0.14.0`、`rfd =0.15.4`、`v4l =0.14.0`、`image =0.25.10`、`libc =0.2.189`、`nokhwa 0.10.11`、`serde 1.0`、`serde_json 1.0`、`tokio 1.53.0`、`tracing 0.1.44`、`tracing-subscriber 0.3.23`、`base64 =0.22.1`、`crc32fast =1.5.0`、`sha2 =0.10.9`；feature 与 `default-features` 的权威细节仍以该 manifest 为准。

可复查的直接生产依赖快照命令为：

```bash
cargo tree --edges normal --locked --depth 1
```

本次解析结果的直接依赖版本为：`arc-swap 1.7.1`、`base64 0.22.1`、`crc32fast 1.5.0`、`iced 0.14.0`、`image 0.25.10`、`libc 0.2.189`、`nokhwa 0.10.11`、`rfd 0.15.4`、`serde 1.0.229`、`serde_json 1.0.151`、`sha2 0.10.9`、`tokio 1.53.1`、`tracing 0.1.44`、`tracing-subscriber 0.3.23`、`v4l 0.14.0`。

`scripts/check_architecture.py` 扫描 `src/**/*.rs` 的生产 Rust 源码引用，按阶段 7 Cargo 允许方向表映射当前模块；已存在的跨层引用按文件固定为迁移债务，任何未列入基线的新逆向引用均失败。测试源码、qualification 与设备 adapter 按其计划归属分类，不以文档字符串代替源码检查。

### 行为证据名称

以下既有稳定名称固定关键行为，不修改其输出或生产语义：

- 配置 canonical/golden：`config_codec::encode_is_canonical_validated_and_round_trips`、`config_codec::maximum_shape_template_round_trips_canonically_and_builds_a_plan`；
- Shape codec：`shape::codec::tests::golden_vector_reencoding_and_maximum_bound_are_stable`；
- descriptor：`scheme::registry_tests::descriptors::formal_color_stays_empty_and_shape_declares_four_visualizations`、`inspection_core::formal_registry_contains_the_qualified_operators_with_bounded_cancellation`；
- Inspection Plan：`scheme::plan_tests::stages_and_expression_references_are_bound_in_stable_order`、`scheme::plan_tests::builder_panic_does_not_publish_a_partial_plan`；
- 取消：`inspection_core::failed_and_cancelled_are_distinct_end_to_end_and_release_inputs`、`inspection_actor::projections_and_timeout_events_do_not_extend_frame_lifetime`；
- 应用状态：`application_workflow::home_edit_unsaved_test_production_disk_save_reload_isolated_lifecycle`；
- 关机：`shutdown_workflow::formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`、`shutdown_workflow::camera_close_failure_panics_and_never_completes_shutdown`。

### 执行环境与 WU1.1 门禁

环境：Linux `7.2.3-zen1-2-zen` x86_64，`rustc 1.96.1 (31fca3adb 2026-06-26)`，`cargo 1.96.2 (356927216 2026-06-26)`，Python `3.14.7`。实施者仅执行阶段 1 第 5 节允许的非 GUI 检查；未启动 GUI、文件选择器或真实摄像头。

WU1.1 记录：`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo build --all-targets --all-features`、`python3 scripts/check_architecture.py`、隔离临时目录中的人工逆向依赖负向样例及 `git diff --check` 均通过（负向样例按预期返回非零）；关键非 GUI 窄测试按上述名称执行通过。

### WU1.4 门禁证据

实施者自动门禁记录：两轮非 GUI 回归结果一致，每轮共 `14 targets / 410 tests`；Camera 目标测试连续运行 100 次，每次均实际执行 `1 test` 并通过。`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo build --all-targets --all-features`、`python3 scripts/check_architecture.py`、验收索引正向校验及 `--self-test`、`git diff --check` 均通过。

用户已连续两轮执行无排除的 `cargo test --all-targets --all-features`，均正常退出且全部测试通过；执行期间未打开窗口、文件选择器或真实摄像头。

### 阶段 2 自动门禁证据

实施者自动门禁通过：格式、Clippy、全 targets/features 构建、阶段 2 全部窄测试及 `git diff --check` 均通过；架构检查与 `--self-test`、验收索引（17 项）与 `--self-test` 均通过。非 GUI 回归连续两轮结果一致，每轮 `14 targets / 412 tests`，未运行 GUI、窗口、文件选择器或真实摄像头相关测试。

首次第二轮回归暴露 `starting_then_running_home_without_waiting_for_a_frame` 的测试调度竞争：multi-thread Tokio runtime 可在构造返回后抢先发布 `Running`。仅将该测试改为 current-thread Tokio test，保留 `Starting`/`Unavailable` 与 `Running`/`Home` 断言；目标测试确认实际执行 `1 test`，随后连续 `100/100` 次通过，重跑第二轮完整非 GUI 回归亦通过，未改生产行为。

用户已基于提交 `fc854f0` 连续两轮执行无排除的 `cargo test --all-targets --all-features`，两轮全部通过；执行期间未打开窗口、文件选择器或真实摄像头。


### 阶段 3 自动门禁证据

基于 `9478e17` 的实施者自动门禁通过：`cargo fmt --check`、全 targets/features 的 Clippy 与构建、架构检查及 `--self-test`、验收索引正向校验（17 项）及 `--self-test` 全部通过；阶段 3 全部窄测试实际执行 `93 tests` 并通过，两个 qualification example 均检查通过。静态依赖核验通过：Shape 核心 codec/template/preprocess/matching/distance/netpbm 及其单元测试无 scheme/inspection 引用，qualification 无 scheme/inspection/application/gui 路径，qualification examples 无旧 scheme ROI 路径，WU3.1 的七字段配置转换仍集中在 Shape 算子 adapter。

非 GUI 回归连续两轮结果一致：每轮 `14 targets / 411 tests`（lib 排除 `gui::` 的 154 项后执行 363 项，13 个顶层非 GUI integration targets 执行 48 项）。未运行 GUI、窗口、文件选择器或真实摄像头。用户随后基于提交 `06312e2` 连续两轮执行无排除的 `cargo test --all-targets --all-features`，两轮全部通过；执行期间未打开窗口、文件选择器或真实摄像头。


### 阶段 4 自动门禁证据

基于 `4c65532` 的实施者自动门禁通过：`cargo fmt --check`、全 targets/features 的 Clippy 与构建、架构检查及 `--self-test`、验收索引正向校验（17 项）及 `--self-test` 全部通过；阶段 4 的 19 条窄测试命令均实际执行非零测试，累计 `186 tests` 并通过。

静态边界核验通过：`scheme_config` 无内置算子、Shape、Inspection、executable/build contract、正式 registry 或 config deadline 依赖，catalog API 不返回 builder/runtime，配置类型与参数 schema 均为单一权威定义；`builtin_operators` 无 Inspection/Application/GUI/Lifecycle 依赖，`formal(Duration)` 不读取 config、无无参 formal，正式 registry 严格按 `color_mean_match`、`shape_template_match` 顺序注册两项，两个生产 `OPERATOR_ID` 各唯一。`InspectionPlan` 定义唯一且 Plan 构建逻辑只在 `inspection_plan`，`SchemeManager` 生产代码持有 `InspectionPlanBuilder` 且无 builtin/`OperatorRegistry`，validation 与 build 共享同一 catalog/registry；Inspection 生产代码无 `scheme_config`、`builtin_operators`、Shape、config 依赖，Core 无 scheme 路径，Actor 无 `INSPECTION_*` 常量。Lifecycle 从同一份已验证 `AppConfig` 注入 registry grace 与 Inspection 的 execution/grace duration；architecture baseline exceptions 不含阶段 2～4 已偿还边界，旧 scheme 路径均为 re-export 而非第二实现，17 项验收索引及固定 Actor/Shape/Plan 测试名均存在。

非 GUI 回归连续两轮结果一致：每轮 `14 targets / 412 tests`（lib 以阶段 3 已验证方式排除 `gui::` 的 154 项后执行 364 项，Cargo metadata 列出的 13 个顶层非 GUI integration targets 执行 48 项）。未运行 GUI test target、窗口、文件选择器或真实摄像头，也未运行无排除全目标测试。用户随后基于提交 `a3caf02` 连续两轮执行无排除的 `cargo test --all-targets --all-features`，两轮全部通过；执行期间未打开窗口、文件选择器或真实摄像头。Reviewer 检查点 CP3 仍待。