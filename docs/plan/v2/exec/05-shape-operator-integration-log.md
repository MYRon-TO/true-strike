# 阶段 5 执行日志：轮廓算子与检查核心接入

## 基线

- 执行计划：`docs/plan/v2/exec/05-shape-operator-integration.md`。
- 阶段起点提交：`7137a38a76d459de30709e9f05b9183caf0d768c`。
- 分支：`v2`。
- 开始时已有未跟踪文件：`docs/plan/v2/exec/05-shape-operator-integration.md`；该文件由用户提供，实施期间不得误改。
- 阶段 4 日志已将步骤 1～8 标记完成；qualification 执行入口已永久关闭。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `cargo run --release --example shape_qualification -- --check-reports`：通过；未读取 qualification 图像，未执行 qualification。
- 修复验证：`cargo test --test shutdown_workflow` 2 项通过；目标测试顺序重复 50 次全部通过；`cargo test --all-targets --all-features` 全部通过；`cargo fmt --check` 和 `git diff --check` 通过。
- 基线门禁现已通过；

## WU 状态

| WU | 状态 | 提交号 | 验证汇总 |
| --- | --- | --- | --- |
| WU1 | 完成 | `e2c1bf6` | 已澄清七字段 StageOutput/六项数值测量；schema mapper 机制、自检与回归测试通过。 |
| WU2 | 完成 | `9433bd2` | 参数 schema、稳定错误映射、类型化参数壳和生产硬上限复用测试通过；未解码模板或正式注册。 |
| WU3 | 完成 | `4d119b1` | 固定顺序关系校验、结构化模板解码、不可变构建及 mutation 同路径测试通过。 |
| WU4 | 完成 | `0b1fbe3` | Executable、完整 descriptor、实际适配器执行和错误/取消/资源契约测试通过；尚未正式注册。 |
| WU5 | 完成 | `0824d51` | 正式注册、配置往返、Plan 构建、DecisionRule 和编辑目录测试通过。 |
| WU6 | 完成 | `78e34bf` | 纯轮廓 Core 执行、Bool/Float 判定、六测量聚合、确定性及失败/取消短路测试通过。 |
| WU7 | 完成 | `b1102b7` | 混合算子顺序/测量/判定、双向短路及实际保存重载测试/生产工作流回归通过。 |
| WU8 | 完成 | `8e5c45b` | 自动化门禁及用户 GUI 手工测试通过；生产 search ROI 正确显示，编辑参数保持只读。 |
| WU9 | 完成 | `5871b2e`, `c0974d1`, `4ecae18`, `16e55a6` | 全量门禁、阶段 4 报告检查、清单核对及最终 Reviewer 通过。 |

### WU1 验证

- `cargo test scheme::registry`：16 项通过。
- `cargo test scheme::validation`：6 项通过。
- `cargo test color_mean_match`：16 项通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 聚焦返工修正了 mapper 函数身份比较，并将描述符初始化自检扩展到实际 schema 的嵌套路径和错误类别。

### WU2 验证

- `cargo test shape_template_match::tests::schema`：6 项通过。
- `cargo test scheme::registry`：16 项通过；正式注册表仍仅包含颜色算子。
- `cargo test shape::matching`：13 项通过，确认硬上限常量提取无算法回归。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。

### WU3 验证

- `cargo test shape_template_match::tests`：14 项通过，覆盖 schema 与 relations。
- `cargo test shape::codec`：6 项通过。
- `cargo test scheme::mutation`：6 项通过。
- `cargo test scheme::validation`：6 项通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 聚焦返工移除了 Builder 内重复完整校验和模板解码；Builder 仅执行一次严格解析，无效输入按内部契约破坏 panic。

### WU4 验证

- `cargo test shape_template_match::tests::execution`：4 项通过，实际覆盖匹配、平移、不匹配、确定性、取消、Frame 尺寸错误及错误映射。
- `cargo test shape_template_match::tests::descriptor`：1 项通过，完整 descriptor 自检通过且正式注册表仍仅包含颜色算子。
- `cargo test shape::matching`：13 项通过。
- `cargo test inspection::operator`：2 项通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 聚焦返工补充了真实 Executable 调用测试，避免仅验证结果辅助函数。

### WU5 验证

- `cargo test scheme::registry`：16 项通过，正式注册顺序为颜色后轮廓。
- `cargo test scheme::plan`：7 项通过。
- `cargo test scheme::codec`：6 项通过。
- `cargo test scheme::editor_catalog`：4 项通过。
- `cargo test --test config_codec`：10 项通过。
- `cargo test --test config_domain`：5 项通过。
- `cargo test shape_template_match::tests`：全部通过，已同步正式注册阶段的 descriptor 断言。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 聚焦返工修复了阶段过渡测试，并确保包含非法模板的 JSON 先由外围 codec 成功解码，再以稳定 `ConfigInvalid` 失败。

### WU6 验证

- `cargo test inspection::core`：通过。
- `cargo test --test inspection_core`：8 项通过。
- `cargo test shape_template_match::tests::execution`：4 项通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- Core 无 OperatorId 特判；成功路径经通用输出契约检查，失败/取消路径使用必须读取轮廓输出的 DecisionRule 证明短路。

### WU7 验证

- `cargo test --test inspection_core`：11 项通过。
- `cargo test --test production_workflow`：通过。
- `cargo test --test edit_workflow`：3 项通过，含实际轮廓 SaveDraft、文件重载、测试检查和生产检查。
- `cargo test --test config_domain`：通过。
- `cargo test inspection::worker`：通过。
- `cargo test inspection::actor`：通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 独立组合模块覆盖颜色→轮廓、轮廓→颜色、测量顺序、跨算子判定、禁用引用和双向失败/取消短路；实际工作流证明保存门禁不替换已提交配置。

### WU8 自动化验证

- `cargo test app_controller::snapshot`：12 项通过。
- `cargo test gui::roi`：通过。
- `cargo test gui::stage_selection`：6 项通过。
- `cargo test gui_tests`：通过。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。
- 快照只读取轮廓 `search_roi`，测试使用不可解码模板证明 GUI 边界未触碰模板；检查结果仍为 `Visualization::None`。

### WU9 最终验证

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `cargo test --all-targets --all-features`：最终通过，含 410 项库测试及全部集成/example 测试。
- `cargo run --release --example shape_qualification -- --check-reports`：通过；输出明确 `qualification_images_read=false`、`qualification_executed=false`。
- `git diff --check`：通过。
- `git status --short`：最终代码门禁时为空。
- 首轮全量门禁发现启动目录测试仍断言一个算子，`5871b2e` 修复为稳定核对颜色与轮廓两个正式条目。
- Reviewer 初审无总体阻塞，但指出待测边缘 `1..31` 未按规约固定为不匹配；`c0974d1` 增加最小边缘早退，`4ecae18` 补齐极端合法容差下强制 `matched=false`，且保持输出构造前取消观察。
- 修复后最终只读 Reviewer 结论：无阻塞问题，合入通过。

## GUI 手工测试

- 用户使用有效模板配置完成 6 项确认并回传通过：生产模式轮廓 `search_roi` 矩形正确；测试/生产检查响应、文字测量、无结果图元及颜色阶段回归均通过。
- 用户观察到编辑模式相机预览不显示轮廓矩形；该行为符合 WU8 范围，编辑模式仅要求参数只读，轮廓 ROI 预览仅要求用于生产实时预览。

## 批准偏差与遗留问题

- WU1 无批准偏差。
- WU2 批准最小范围偏差：修改 `src/shape/matching.rs`，将既有硬编码上限提取为生产权威常量并原位复用；数值、校验顺序和算法行为不变。
- WU3 无产品偏差；为适配新增 relation rule，最小更新了 WU2 schema 测试的有效模板基线及过时的“语义无效模板可通过完整校验”断言。
- WU4 无批准偏差。
- WU5 无批准偏差；首次返工因外部证书错误中断，fallback Worker 完成验证，无遗留影响。
- WU6 无批准偏差。
- WU7 无产品偏差；首次执行因外部证书错误中断，恢复同一 Worker 后完成。
- WU8 无批准偏差；用户 GUI 手工测试通过。编辑模式不显示轮廓预览矩形符合计划边界，不列为遗留问题。
- WU9 无批准产品偏差；最终审查发现并修复两项局部缺陷：启动正式目录测试过时，以及边缘不足在极端合法容差下可能被通用公式判为匹配。最终无遗留阻塞问题。
- 基线时序竞争已由提交 `f2e1cd9` 修复，无遗留基线失败。
