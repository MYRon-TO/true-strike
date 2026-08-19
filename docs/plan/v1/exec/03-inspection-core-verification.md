# 阶段 3 验证记录

## 1. 验证范围

本记录对应 `docs/plan/v1/03-inspection-core.md` 与执行计划步骤 9。验收仅使用内存配置字节和固定 RGB8 Frame；未运行 GUI，未访问摄像头、配置文件、Latest Frame Store、AppState、系统时间或应用消息。

## 2. 步骤 5 取消资格数据

- 状态：已在当前目标开发环境实际完成。
- 环境：`MYRonTO-SFC`，Linux `7.1.8-zen1-3-zen` x86_64，Rust `1.96.1`（LLVM `21.1.8`），host `x86_64-unknown-linux-gnu`。
- 构建：Cargo release/optimized。
- 输入：规范 RGB8 `1280 × 720`（`MAX_FRAME_WIDTH × MAX_FRAME_HEIGHT`），整图 ROI，固定像素值 127；不访问摄像头或 GUI。
- 方法：每个注入点 100 个样本。资格钩子在生产算法的确定位置设置同一任务取消信号并开始计时；算子仍只在正式取消检查点观察信号。记录从设置至 `OperatorOutcome::Cancelled` 返回的持续时间。

| 取消注入位置 | 最大观测值 |
| --- | ---: |
| 首像素前 | 76 ns |
| 首行处理中（首像素后） | 6,626 ns |
| 最大一行检查点间窗口（末行首像素后） | 2,709 ns |
| RGB 均值后 | 104 ns |
| StageOutput 前 | 72 ns |
| 全部样本最大值 | 6,626 ns |

正式描述符声明 `max_cancel_latency = 50 ms`。依据是固定最大检查点间工作量不超过 `MAX_FRAME_WIDTH = 1280` 个 RGB8 像素及固定标量工作，且本环境最大实测值为 6,626 ns；声明值比实测最大值多 49,993,374 ns，作为调度抖动和目标环境波动的保守余量。关系为 `50 ms + 200 ms = 250 ms < 10 s`，满足严格小于约束。步骤 5 实际命令为：

```text
cargo build --release --example color_mean_match_qualification  # 通过
cargo run --release --example color_mean_match_qualification    # 通过，产生上述数据
```

普通 debug 测试未被当作取消资格数据。

## 3. 阶段集成验收矩阵

| 要求 | 自动化证据 | 结果 |
| --- | --- | --- |
| 文档示例严格解码、完整校验、Plan 构建、固定 Frame 执行与确定性 | `tests/inspection_core.rs::documented_example_strictly_decodes_builds_and_passes_deterministically` | 通过 |
| Pass、业务 Fail、执行 Failed、Cancelled 四类语义 | 上述 Pass 测试；`business_fail_is_completed_and_not_execution_failed`；`failed_and_cancelled_are_distinct_end_to_end_and_release_inputs` | 通过 |
| 空执行方案 AlwaysPass/AlwaysFail、禁用阶段、Expression、多阶段顺序 | `empty_disabled_expression_and_multistage_order_are_end_to_end` 及文档 Expression 样例 | 通过 |
| 测量字段与单位稳定顺序 | 文档样例集成测试断言 10 项顺序、Degrees 与 Pixels；多阶段断言 20 项按 StageId 分组 | 通过 |
| 正式注册表唯一算子及取消余量 | `formal_registry_contains_only_the_qualified_operator` | 通过 |
| Core 返回后不保留输入借用 | `failed_and_cancelled_are_distinct_end_to_end_and_release_inputs` 在返回后释放 Frame 与 Plan，返回值继续独立使用；`inspection::artifact::tests::provider_drop_releases_frame_borrow_and_cache` 覆盖 Provider 缓存释放 | 通过 |
| 参数稳定错误码与 ROI/HSV 边界 | `scheme::operators::color_mean_match::parameters::*`、`scheme::operators::color_mean_match::execution::*` | 通过 |
| 失败/取消短路、Core 与算子取消检查点 | `inspection::core::tests::{failed_stage_is_wrapped_and_short_circuits_later_stage_and_decision,cancelled_stage_short_circuits_later_stage_and_decision,every_core_cancellation_boundary_short_circuits}`；颜色执行取消测试 | 通过 |
| Plan 全有或全无及禁用阶段 | `scheme::plan::tests::{builder_panic_does_not_publish_a_partial_plan,empty_and_disabled_schemes_build_without_publishing_stages}` | 通过 |
| 派生产物成功缓存、失败/取消不缓存、权限隔离 | `inspection::artifact::tests::{success_is_shared_once_and_parameters_distinguish_keys,failure_and_cancellation_are_not_cached,stage_views_share_task_cache_and_isolate_permissions}` | 通过 |
| Expression 左后右、短路、精确类型和值 | `inspection::core::tests::{boolean_short_circuit_and_compare_order_are_observable,expression_comparison_and_boolean_short_circuit_follow_ast_order}` 与 `scheme::expression::tests::*` | 通过 |
| 副作用和能力隔离 | 执行接口类型仅提供显式 Frame、静态前序输出、受限 Provider 和只读取消观察端；项目级测试未使用 GUI、摄像头、Store、AppState、文件或消息能力 | 通过（类型边界与代码审查） |

Failed 样例使用不进入正式注册表的确定性合成算子；正式注册表仍只有 `color_mean_match`。业务 Fail 由正式颜色算子正常 Completed 产生。

## 4. 对阶段计划的逐项对应

- 实施范围 3.1～3.10：结果、描述符、颜色参数与算法、取消、Plan、累计上下文、Provider、DecisionRule 和 Core 边界均由矩阵所列集成/单元测试编译执行。
- 测试要求 4.1：颜色、Hue 环绕、低饱和度、包含边界、ROI 栅格化、稳定错误码、输出范围与顺序由颜色算子测试覆盖。
- 测试要求 4.2：空执行方案、禁用阶段、多阶段、失败/取消短路、Expression 和确定性由 Core 单元测试及阶段集成测试覆盖。
- 测试要求 4.3：部分输出短路、Artifact 缓存和调用后借用释放由 Core、Artifact 及阶段集成测试覆盖。
- 交付物与完成标准：正式注册表、颜色算子、不可变 Plan、可执行 DecisionRule、同步 Core 和取消测试均参与全目标构建与测试；正式注册表唯一算子断言通过。

## 5. 项目级质量门禁（实际执行）

| 命令 | 结果 | 摘要 |
| --- | --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过 | 无格式差异 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过 | 无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过 | lib 96、config_codec 7、config_domain 5、inspection_core 5、support_tools 2；其余目标 0；全部通过 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过 | 全目标构建成功 |
| `git diff --check` | 通过 | 无空白错误 |

附加定向验证：`cargo test --test inspection_core` 通过，5/5。

## 6. 偏差、阻塞与残余风险

- 偏差：无范围偏差；未修改核心规约、阶段计划原文或阶段 2 验证记录。Nix 可执行，因此未使用直接 Cargo 替代项目级门禁。
- 阻塞：无。阶段 3 不需要 GUI 验证，未运行 GUI。
- 残余风险：集成 Failed 使用规约允许的测试合成算子，因为 v1 唯一正式算子对有效显式输入为全函数；更细参数、ROI/HSV、Artifact 和取消注入排列由对应模块单元测试提供，而非在集成测试中重复。
