# 阶段 5：应用协议、Authoring 与展示投影收敛

## 1. 阶段目标

让 App Controller 公共协议只暴露应用用例 DTO 和稳定展示投影；移除 GUI 对内置算子 ID、具体参数解析和算法内部类型的直接依赖。

## 2. 已批准架构决策

### D5.1 Authoring 边界

- `application::authoring` 拥有请求、候选、失败、关联令牌和服务端口；
- 候选 DTO 只包含 GUI 所需的中性预览和确认令牌，不暴露 `ShapeTemplate`、具体算子参数结构或算法错误类型；
- 用户确认后，由服务端通过一次 `DraftMutation` 提交；GUI 不构造可变参数或 mutation；
- 具体颜色/Shape 计算仍在内置算法和独立阻塞执行环境；
- 为避免 `application → builtin_operators`，具体桥接适配器由组合层实现并注入应用端口。

### D5.2 算子身份与展示扩展点

- 内置算子 ID 的唯一权威仍在 `builtin_operators`；
- `application` 持有只读 `OperatorEditorCatalog` 和 `OperatorPresentationRegistry`；它们由 bootstrap 使用内置 descriptor/adapter 构建后注入；
- GUI 只读取稳定的 `editor_capability`、`authoring_capability` 和展示 DTO，不比较内置 ID 字符串；
- 未知算子条目保持可见但不可编辑；
- 新增算子允许修改其实现、展示适配器注册和 bootstrap 装配，不应修改 Inspection Core、配置 codec、生命周期状态机或无关算法。

### D5.3 Preview 投影

- 具体参数解析集中在注册的 presentation adapter；
- App Controller snapshot 只暴露稳定的 ROI/几何/文本/数值展示原语；
- GUI 不读取 `ParameterValue` 生成生产预览。

## 3. 工作单元

### WU5.1 定义应用 Authoring DTO 与服务端口

**执行顺序：** CP3 后首先执行。

**目标/结果：** 公共命令协议不再泄漏具体颜色和 Shape 算法类型。

**范围：**

- 新增 `application::authoring`；
- 定义颜色目标和轮廓模板提取的请求、source、候选、失败及确认/取消 DTO；
- 用关联令牌固定 Frame、ROI、draft version、session、stage 和 operator identity；
- 定义异步/阻塞服务边界；
- 设计中性 Shape candidate preview，满足 GUI 展示但不暴露 `ShapeTemplate`；
- 在迁移期为旧 command response 提供内部适配，最终移除公共泄漏。

**相关文件/符号：**

- `src/app_controller/message.rs::{AppCommandKind, AppCommand}`；
- `ColorExtractionSource`、`ColorTargetCandidate`、`ExtractColorTargetResponse`；
- `ShapePreprocessing`、`ShapeExtractionSource`、`ShapeTemplateCandidate`、`ExtractShapeTemplateResponse`；
- `src/app_controller/actor/client.rs`；
- `src/scheme/operators/shape_template_match/authoring.rs`；
- `src/scheme/operators/color_measurement.rs`。

**排除：**

- 不引入通用插件协议；
- 不改变候选固定规则和确认语义；
- 不改变算法错误到应用错误的既有分类。

**依赖：** CP3。

**验证命令：**

```bash
cargo test --test color_extraction_workflow
cargo test --test edit_workflow_stage2
cargo test --test edit_workflow
cargo test --lib app_controller::actor::tests::color_extraction
cargo test --lib app_controller::actor::tests::shape_extraction
```

**验收条件：**

- App Controller 公共消息不出现具体算子内部参数、`ColorMeasurementError`、`ShapeTemplate` 或 `ShapeTemplateBounds`；
- 请求、候选和响应仍固定相同身份与版本；
- 只有确认路径产生一次 mutation。

### WU5.2 注入 Authoring 实现并收敛控制器流程

**执行顺序：** WU5.1 后执行。

**目标/结果：** Controller 只编排用例，不解析具体算子参数或执行具体图像算法。

**范围：**

- 以注入服务替代 controller driver 中的 `color_mean_match`/`shape_template_match` 直接解析；
- 组合层桥接 application DTO 与 builtin/vision 算法；
- `run_blocking` 或等价 blocking executor 继续承载图像计算；
- 保持 stale session、version conflict、operator mismatch、no-frame、取消和 shutdown 裁决；
- driver 只验证应用状态与关联令牌。

**相关文件/符号：**

- `src/app_controller/actor/{driver.rs,driver_responses.rs,client.rs}`；
- `src/app_controller/actor_tests/{color_extraction.rs,shape_extraction/}`；
- `src/runtime.rs::run_blocking`；
- `src/scheme/operators/{color_measurement.rs,shape_template_match/authoring.rs}`；
- 计划新增的组合层 authoring adapters。

**排除：**

- 不在 GUI 或 Actor handler 线程执行图像计算；
- 不改变 command/message 可靠交付语义；
- 不移动关机所有权。

**依赖：** WU5.1。

**验证命令：**

```bash
cargo test --lib app_controller::actor::tests::color_extraction
cargo test --lib app_controller::actor::tests::shape_extraction
cargo test --lib app_controller::actor::tests::shutdown
cargo test --test color_extraction_workflow --test edit_workflow
cargo test --test shutdown_workflow
```

**验收条件：**

- Controller 不导入具体算子 authoring/measurement 类型；
- 图像工作仍在独立阻塞执行环境；
- stale、冲突、取消、关机和单次提交结果与基线一致。

### WU5.3 建立单一算子身份、编辑目录和预览投影

**执行顺序：** WU5.2 后执行。

**目标/结果：** 应用 snapshot 和 GUI 由注入目录/适配器驱动，不再散落字符串分支。

**范围：**

- 扩展只读 `OperatorEditorCatalog`，加入稳定 editor/authoring capability key；
- 建立 `OperatorPresentationRegistry`/等价类型化投影边界；
- 将 `snapshot::production_stage_visualization` 的具体 ID 分支迁入注册 projector；
- bootstrap 从 `builtin_operators` 的唯一 ID 定义构建 catalog 和 projector；
- 保持 `ProductionStagePreview`、`ProductionStageVisualization` 的稳定几何语义；
- 未知算子返回可见但禁用的 catalog 条目，未知预览为 `None`。

**相关文件/符号：**

- `src/scheme/editor_catalog.rs`；
- `src/app_controller/snapshot.rs::{DraftConfigSnapshot, ProductionStagePreview, ProductionStageVisualization, compose_screen, production_stage_visualization}`；
- `src/app_controller/snapshot_tests.rs`；
- `src/scheme/registry_tests/`；
- 计划新增的 application presentation port 与组合层 projector adapters。

**排除：**

- 不构建通用动态表单系统；
- 不复制算子 ID 常量；
- 不让 GUI 取得 runtime builder 或可执行 registry。

**依赖：** WU5.2。

**验证命令：**

```bash
cargo test --lib app_controller::snapshot::tests
cargo test --lib scheme::editor_catalog
cargo test --lib builtin_operators::registry
cargo test --test production_workflow
```

**验收条件：**

- App snapshot 不通过散落字符串解析具体参数；
- catalog、projector 和 descriptor 使用同一权威算子身份；
- 已知算子预览与基线一致，未知算子可见但不可编辑且不崩溃。

### WU5.4 迁移 GUI 到 capability 与应用 DTO

**执行顺序：** WU5.3 后执行。

**目标/结果：** GUI 不定义内置算子 ID，不解析领域参数，不构造 mutation。

**范围：**

- 以 capability key 替代 `OperatorEditorKind::from_operator_id` 和 ID 比较；
- 移除 `form.rs`、`shape_authoring.rs` 的重复算子 ID 常量；
- 让 ROI/生产预览只消费 application presentation DTO；
- 让候选确认/取消通过 authoring token 发送应用命令；
- 保留两个专用表单与未知表单禁用行为；
- 增加静态检查，禁止 GUI 生产目录出现内置算子 ID 字面量。

**相关文件/符号：**

- `src/gui/operator_editor.rs`；
- `src/gui/{form.rs,shape_authoring.rs,edit.rs,refresh.rs,roi.rs,update.rs}`；
- `src/gui/update/{update_editing.rs,update_extraction.rs,update_flows.rs}`；
- `src/gui.rs::Shell`；
- `src/gui_tests/` 和 `src/gui/update_tests/`。

**排除：**

- 不改布局、文案或视觉样式；
- 不把生产组件装配移入 GUI；
- 不由实施者运行 GUI 测试。

**依赖：** WU5.3。

**自动验证：**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --all-targets --all-features
python3 scripts/check_architecture.py
```

**人工验证：** 按 `09_manual_gui_checklist.md` 联系用户执行 MG-01 至 MG-05，并取得回执。

**验收条件：**

- GUI 生产代码无 `color_mean_match`、`shape_template_match` ID 字面量；
- GUI 不导入具体算子参数解析、算法错误或 `ShapeTemplate`；
- 专用表单、候选确认/取消、ROI 和预览行为经用户确认无变化；
- 未知算子仍可见但禁用。

#### WU5.4 实施记录

**状态：** WU5.4 代码、自动验证及用户回执已完成；CP4 原独立审查存在阻塞项，修复完成后仍待独立复审，不提前判定 CP4 通过。

**实施结果：**

- 新增 `application::editing`：编辑值 DTO、`EditRequest`、注入适配器端口和候选登记。
- GUI 按 editor/authoring capability 分派表单与提取，只读取应用编辑投影和中性候选预览；参数编码和单次 mutation 构造移至应用适配器。
- 候选确认/取消通过令牌发送可靠命令；新增颜色保留“确认填写本地表单、明确插入才修改草稿”的两步语义。
- 令牌具有独立候选代次和不可变载荷；Controller 使用弱登记，避免延长固定 Frame 生命周期。已验证重复确认、旧令牌取消、预览副本修改和资源释放。
- 静态检查禁止 GUI 生产代码使用内置 ID 字面量、参数树、mutation 和算法内部类型；检查排除 `cfg(test)`，并有正反例自测。

**自动验证结果：**

| 验证 | 结果 |
| --- | --- |
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets --all-features -- -D warnings` | PASS |
| `cargo build --all-targets --all-features` | PASS |
| `python3 scripts/check_architecture.py` 及 `--self-test` | PASS |
| `cargo test --lib app_controller:: -- --skip gui::` | 76 PASS |
| `cargo test --lib adapters::presentation::tests -- --skip gui::` | 4 PASS |
| `cargo test --lib application::editing -- --skip gui::` | 3 PASS |
| `color_extraction_workflow`、`edit_workflow`、`edit_workflow_stage2`、`production_workflow`、`shutdown_workflow` | 共 11 PASS |
| `git diff --check` | PASS |

**执行偏差：** 一次 `cargo test --lib app_controller` 子串筛选误执行了 `gui::update_tests::app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice`，结果通过；未启动窗口或真实摄像头。后续筛选已显式排除 `gui::`。该结果不替代用户 GUI 验收。

**用户验收信息（修复前基线）：**

- 待测版本：`fallback-5.4`，基线 `c277320` 加 WU5.4 工作区变更；变更尚未提交，不应只检出基线测试。
- 环境：Linux 图形会话，Wayland、可用 GPU 驱动和文件选择 portal；MG-02～MG-05 使用用户现有测试方案与摄像头环境。
- 用户已确认 `cargo test --all-features --lib gui::` 与 MG-01～MG-05 全部通过。该结果来源于用户回执，是本轮 CP4 修复前版本的基线证据，不作为修复后重测结果。
- 失败仍须提供步骤与日志；阻塞须说明环境缺失。

## 4. Reviewer 检查点 CP4

**时机：** WU5.4 后、阶段 6 前。

**审查接口：** app commands、authoring token/DTO、blocking service、catalog、presentation projector、GUI consumption。

**主要风险：** 候选不再固定 Frame/version/session、确认产生多次 mutation、算法进入 Actor/GUI 线程、ID 权威复制、GUI 仍解析 `ParameterValue`。

**通过条件：** 自动验收通过，用户 GUI 回执完成，无具体算子内部类型泄漏到 App Controller 公共协议。


**CP4 审查记录：** 原审查阻塞项为用户 GUI 回执缺失与颜色错误分类合并。用户已补充回执，F2～F8 已修复，F9 已补充兼容协议说明。独立 Reviewer 对 `c609091` 给出 OK with notes，无阻塞发现；主执行者复验格式、Clippy、全目标构建、架构门禁及自测、379 项非 GUI 库测试、18 项 registry 测试与 11 项集成测试全部通过，裁决 CP4 通过。用户 GUI 回执对应修复前基线，不表述为修复后重测；修复后 GUI 回归纳入 WU8.3。

**后续必须裁决：** erased artifact seam 的跨 crate 公开面必须在阶段 7 前确定，并在 CP5 检查应用端口/组合根边界、在 CP6 检查 Cargo 公开 API 与依赖边界。本阶段只记录检查点，不扩大任何可见性。

**非阻塞跟踪：** Reviewer 提出颜色确认失败后 Applying 状态恢复的防御性改进（尚无可达触发证据），以及 Shape completion 测试仍依赖测试专用副本的覆盖缺口，纳入阶段 8 回归评估。本轮不扩大行为修复范围。颜色错误文本继续保留基线 Rust 变体名，不在行为保持重构中改写文案。
