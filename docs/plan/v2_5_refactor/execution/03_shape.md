# 阶段 3：Shape 算法解耦

## 1. 阶段目标

使 `vision_shape` 只依赖 `domain` 和 `execution_contracts`，不再读取配置域、具体算子、Inspection Actor/Worker/Core 或应用状态。

## 2. 已批准决策

1. Shape codec 只处理中性 bytes/string/template，不直接接收或返回 `ParameterValue`。
2. `ParameterValue ↔ ShapeTemplate` 适配归具体 Shape 算子配置适配层。
3. preprocess、matching、distance 继续显式接收 Frame、ROI、参数和取消 observer。
4. 资格验证运行时不属于算法核心；本阶段只解除其对核心模块拆分的阻塞，最终迁移在阶段 7 完成。
5. 不修改阈值、算法步骤、确定性、取消检查点和资源上界。

## 3. 工作单元

### WU3.1 切断 Shape codec 与配置值

**执行顺序：** CP2 后首先执行。

**目标/结果：** `src/shape/codec.rs` 不再依赖 `scheme::ParameterValue`，配置 wire 结果和错误顺序不变。

**范围：**

- 将 Shape codec API 收敛为 ShapeTemplate 与中性编码载荷之间的转换；
- 将 `ParameterValue` 的对象/字符串适配迁到 `shape_template_match` 配置适配代码；
- 保持 CRC、base64、header、分配前拒绝和 canonical 表示；
- 调整 golden 和边界测试的归属，不复制测试向量。

**相关文件/符号：**

- `src/shape/codec.rs`；
- `src/scheme/codec.rs`；
- `src/scheme/operators/shape_template_match/{mod.rs,authoring.rs,contracts.rs}`；
- `src/scheme/operators/shape_template_match/tests/`；
- `tests/config_codec.rs`、`tests/edit_workflow/real_shape_loop.rs`。

**排除：**

- 不改变配置字段、format version 或 canonical JSON；
- 不改变 ShapeTemplate 二进制格式；
- 不移动具体算子 executable。

**依赖：** CP2。

**验证命令：**

```bash
cargo test --lib shape::codec
cargo test --lib scheme::operators::shape_template_match
cargo test --test config_codec
cargo test --test edit_workflow real_shape_loop
```

**验收条件：**

- `src/shape/codec.rs` 无 `crate::scheme` 引用；
- 旧配置样本编码结果逐字节一致；
- 非法输入的首个错误分类和分配前拒绝行为不变。

### WU3.2 迁移 preprocess、matching、distance 的低层依赖

**执行顺序：** WU3.1 后执行。

**目标/结果：** Shape 生产算法仅消费阶段 2 提取的 ROI 与取消契约。

**范围：**

- 将 `preprocess.rs`、`matching.rs`、`distance.rs` 改为依赖 `domain::geometry::NormalizedRoi` 和 `execution_contracts::CancellationObserver`；
- 更新对应单元测试与测试辅助；
- 保持 Frame 输入显式传递；
- 删除 Shape 生产代码对旧 `scheme`、`inspection` 路径的引用。

**相关文件/符号：**

- `src/shape/{preprocess.rs,matching.rs,distance.rs}`；
- `src/shape/{preprocess_tests.rs,matching_tests.rs}`；
- `src/shape/template.rs`、`src/shape/mod.rs`；
- `src/scheme/operators/shape_template_match/mod.rs` 的调用适配。

**排除：**

- 不合并 preprocess 与 matching；
- 不调整轮廓提取、距离计算、最佳匹配或裁决规则；
- 不移动 GUI ROI 代码。

**依赖：** WU3.1。

**验证命令：**

```bash
cargo test --lib shape::preprocess
cargo test --lib shape::matching
cargo test --lib shape::distance
cargo test --lib scheme::operators::shape_template_match
cargo test --test inspection_core shape
cargo test --test production_workflow
```

**验收条件：**

- Shape 生产目录无 `crate::scheme` 和 `crate::inspection` import；
- 算法结果、确定性、取消点和资源边界测试保持通过；
- Shape 算子仅在上层适配处连接配置与执行契约。

### WU3.3 隔离 qualification 对算法核心的反向污染

**执行顺序：** WU3.2 后执行。

**目标/结果：** qualification 代码可以继续使用正式 Shape API，但不再决定生产算法模块的依赖方向。

**范围：**

- 将 `qualification_runtime` 对具体 Inspection cancellation 路径切换到 `execution_contracts`；
- 约束 `shape::qualification`、`shape::qualification_runtime` 只能依赖正式公开算法边界；
- 标记其为阶段 7 的工具迁移对象；
- 不在本阶段引入 workspace 或 feature。

**相关文件：**

- `src/shape/qualification.rs`；
- `src/shape/qualification_runtime.rs`；
- `examples/shape_qualification.rs`；
- `examples/shape_report_check.rs`。

**依赖：** WU3.2。

**验证命令：**

```bash
cargo test --lib shape::qualification
cargo test --lib shape::qualification_runtime
cargo check -p true-strike-tools --features shape-qualification --bin shape-qualification
cargo check -p true-strike-tools --features shape-qualification --bin shape-report-check
```

**验收条件：**

- qualification 不再迫使 Shape 核心依赖 scheme 或 Inspection Runtime；
- 现有报告/样本行为不变；
- `sha2` 等专用依赖的最终移除明确留给阶段 7。

## 4. 阶段门禁

除通用门禁外，执行静态依赖检查：

```text
vision_shape -> domain + execution_contracts
vision_shape -/-> scheme_config, builtin_operators, inspection_runtime, application, gui
```

GUI 测试仍由用户执行；本阶段没有 GUI 生产改动，但涉及跨层回归时仍按 `09_manual_gui_checklist.md` 请求用户验证。

## 5. 阶段验收

- Shape codec 与 `ParameterValue` 解耦；
- Shape 生产算法无 scheme/inspection runtime 引用；
- golden、关系验证、确定性、取消和资源上界保持一致；
- 阶段 4 可以在不让配置域依赖 Shape 的前提下移动具体算子。
