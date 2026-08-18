# 阶段 2 验证记录：领域模型与配置系统

## 1. 验证范围

本记录对应 `docs/plan/v1/02-config-domain.md` 和执行计划步骤 9。验证仅使用内存字节、固定测试数据和测试注册表；未运行 GUI，未访问 `/dev/video0`，未打开真实配置文件。

## 2. 阶段集成证据

| 要求 | 自动化证据 | 结果 |
| --- | --- | --- |
| 文档示例严格解码、完整校验、稳定编码、再次解码且逻辑等价 | `tests/config_domain.rs::documented_example_validates_encodes_and_round_trips_logically`，样例 `tests/fixtures/config/core_documented_v1.json` | 通过 |
| 无配置阶段、无启用阶段、AlwaysPass、AlwaysFail、有效 Expression | `tests/config_domain.rs::complete_samples_cover_empty_disabled_and_all_decision_rule_forms` | 通过 |
| Decode 与 ConfigInvalid 分类 | `tests/config_domain.rs::decode_and_config_invalid_are_distinct_classification_matrices`、`tests/config_codec.rs::{constant_decision_rules_reject_extra_fields,strict_syntax_required_fields_and_outer_field_order_are_enforced}`；覆盖 BOM、语法/尾逗号、缺失/重复/未知字段、constant DecisionRule 多余字段、未知 kind/operator、外围字段顺序变化、revision 数值词法，以及标识、revision、名称长度/字符、重复阶段、未知算子和 Null 参数 | 通过 |
| Int64/Float64 类别和稳定序列化 | `tests/config_domain.rs::documented_numbers_keep_float_category`、`tests/config_codec.rs::encode_is_canonical_validated_and_round_trips`、`scheme::codec::decode_tests::numeric_categories_and_ranges_are_strict` | 通过 |
| Frame 布局、不变访问和 checked 运算 | `domain::frame::tests::*` 与 `config::tests::{rejects_unsafe_frame_arithmetic,rgb_length_overflow_is_checked_directly,platform_index_bound_is_checked_directly}` | 通过 |
| Expression 深度、节点数、arity、字面量、类型与确定性位置 | `scheme::expression::tests::*`，特别是 `arity_string_depth_and_node_boundaries_are_enforced`、`all_types_and_comparison_operators_are_checked_without_conversion`、`traversal_reports_the_leftmost_depth_first_error` | 通过 |
| DraftMutation 全变体、失败不改原值、身份保持和字段级边界 | `scheme::mutation::tests::*`，特别是 `all_variants_build_candidates_without_changing_identity`、`targets_anchors_duplicates_and_values_fail_structurally_and_leave_input_unchanged` | 通过 |
| 配置固定顺序首错、禁用/前向/缺失/类型引用与结构化错误 | `scheme::validation::tests::*`、`scheme::registry::tests::*`、`scheme::error::tests::*` | 通过 |
| StageOutputReference 名义输出类型不匹配的稳定错误 | `tests/config_domain.rs::reference_output_type_mismatch_has_structured_location_and_stable_code`；断言 `reference.output_type_mismatch` 及 stage index、参数字段和 `ReferenceFieldId` 结构化位置 | 通过 |
| 两空格、LF、单末尾换行、参数声明顺序、逻辑往返 | `tests/config_codec.rs::{encode_is_canonical_validated_and_round_trips,empty_stages_and_terminal_newline_are_byte_stable_for_constant_rules}` 及新增文档样例往返测试 | 通过 |

## 3. 对阶段计划的逐项对应

- 实施范围 3.1～3.9：项目级测试运行了标识/时间、Frame、模型、严格解码、Expression、错误模型、配置校验、DraftMutation 和稳定序列化的全部现有单元及集成测试，均通过。
- 测试要求 4.1：Frame 的零尺寸、超限、长度、算术、像素顺序及不可变共享由 `domain::frame::tests::*` 覆盖。
- 测试要求 4.2：文档示例、Decode 分类（含尾逗号、缺失字段、外围字段重排和 constant DecisionRule 多余字段）、Null 后置拒绝、逐字节稳定及 encode/decode 往返由 `config_domain`、`config_codec` 和 codec 单元测试共同覆盖。
- 测试要求 4.3：名称（含 `name.too_long`）、revision、StageId、重复、未知算子和引用校验由集成分类矩阵及 validation/registry 单元测试覆盖；`reference.output_type_mismatch` 同时断言结构化位置和稳定 code；Expression 上限和全部类型规则由 expression 单元测试覆盖。
- 测试要求 4.4：mutation 单元测试覆盖全部封闭变体、目标/锚点/边界失败、失败不改变输入、身份保持，以及字段级允许引用而完整校验拒绝的边界。
- 交付物 5：强类型领域基础、配置 AST、codec、结构化错误、校验和纯 mutation 均由上述测试编译并执行。
- 完成标准 6：文档示例闭环、错误分类、数值类别、Expression、Frame 和无外设测试均有自动化证据。

## 4. 非目标确认

本步骤没有新增 GUI、Actor、摄像头采集、具体算子实现、Inspection Plan、AppState、`draft_version`/`revision` 状态提交、文件打开或原子保存。测试中的 `color_mean_match` 仅是只读内存测试描述符，用于验证文档配置，不执行算子。所有 codec 输入均来自 `include_bytes!` 或内存字节。

## 5. 项目级质量门禁（实际执行）

执行日期：2026-08-18（当前工作环境）。

| 命令 | 结果 | 摘要 |
| --- | --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过 | 无格式差异 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过 | 无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过 | lib 52、config_codec 7、config_domain 5、support_tools 2；其余目标 0 测试；全部通过 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过 | 全目标构建成功 |
| `git diff --check` | 通过 | 无空白错误 |

附加定向验证：`env -u LD_LIBRARY_PATH nix develop --command cargo test --test config_domain --test config_codec` 通过，config_domain 5/5、config_codec 7/7。原步骤执行时首次组合运行曾有格式和测试预期修正；本次返工定向验证一次通过。

## 6. 偏差、阻塞与残余风险

- 偏差：无计划范围偏差；未修改核心规约或阶段计划原文，未修改阶段 2 源码。
- 阻塞：无。
- 残余风险：阶段集成分类矩阵选择代表性输入；更细的 Expression、引用和 mutation 组合依赖对应模块单元测试，而非在集成测试中重复全部排列。测试注册表仅验证阶段 2 的只读配置契约，不代表阶段 3 正式算子实现。
