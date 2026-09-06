# 允许 ROI 主动截断轮廓的改进方案

## 1. 结论

模板提取应允许工件轮廓接触 ROI，但不得直接把 ROI 边缘附近的不稳定点作为匹配特征。

统一采用以下规则：

1. 取消 `EdgesTouchRoiBoundary` 硬失败。
2. 在滞后边缘检测完成后，对模板提取和运行时匹配统一应用 4 px 边界保护带。
3. 保护带内的边缘不进入模板、距离图、覆盖率、缺失率和额外边缘评分。
4. 模板候选返回边界过滤统计，只用于展示和验证，不阻止候选生成。
5. 越出 ROI 的变换后模板点继续按缺失处理，不采用“只对当前可见点评分”的方式。

该方案支持从大型工件中截取局部区域检查零部件，同时降低裁剪端点、边界填充和轻微位姿变化造成的误判。

## 2. 背景

当前模板提取在任意有效边缘点位于 ROI 四周时返回 `ExtractionError::EdgesTouchRoiBoundary`。检查阶段并不要求待测边缘远离 ROI 边界，`ShapeTemplate` 也允许边缘点位于规范尺寸边界，因此该限制主要是模板制作阶段的质量门禁，不是模板格式或匹配算法的必要条件。

目标场景是：大型工件无法或无需完整进入 ROI，用户主动截取局部区域，以判断局部零部件是否缺失、错装或偏移。

## 3. 目标与非目标

### 3.1 目标

- 允许大型工件轮廓穿过 ROI。
- 保留 ROI 内部稳定且具有区分度的局部轮廓。
- 模板提取与运行时匹配使用相同的有效边缘定义。
- 保持现有确定性、资源上限、取消边界和有界搜索。
- 降低正确安装时因裁剪位置轻微变化产生的错误拒绝。
- 避免通过忽略越界模板点提高候选得分而产生错误定位。

### 3.2 非目标

- 不恢复 ROI 外的完整轮廓。
- 不自动扩大或移动 ROI。
- 不支持尺度、透视或非刚性变换。
- 不自动识别哪些边缘属于工件、零部件或背景。
- 不以单一边界比例直接判定模板质量合格或不合格。

## 4. 准确率约束

当前默认匹配条件为：

- `maximum_match_distance = 3.0 px`
- `minimum_edge_coverage = 0.77`
- `maximum_missing_ratio = 0.23`

若比例为 `f` 的模板点因截断变化而越界或无法匹配，则在其他点完全匹配的理想情况下：

- `edge_coverage <= 1 - f`
- `missing_ratio >= f`
- 越界点对前向平均距离的贡献约为 `8f`

当 `f > 0.23` 时，默认覆盖率或缺失率条件必然失败。

同一约束也适用于零部件缺失。如果零部件相关边缘占有效模板边缘的比例不超过 23%，零部件完全缺失后仍可能满足覆盖率条件。因此，ROI 选择和验收必须重点控制错误放行率，不能只验证正确样本是否匹配。

## 5. 详细设计

### 5.1 固定边界保护带

新增固定常量：

```rust
pub const EDGE_GUARD_PX: usize = 4;
```

边缘点仅在满足以下条件时有效：

```text
x >= 4
x < width - 4
y >= 4
y < height - 4
```

4 px 来自现有预处理的边界影响范围：5×5 平滑半径 2 px、Sobel 半径 1 px、NMS 邻点比较半径 1 px。保护带不是可配置匹配参数，避免模板制作与运行时配置不一致。

当 ROI 宽或高不大于 8 px 时，不存在有效内部区域；后续按有效边缘数量返回 `NoEdges` 或 `TooFewEdges`，不增加新的业务错误类型。

### 5.2 统一有效边缘语义

在 `hysteresis` 完成后、边缘被模板构造或距离变换使用前，执行统一过滤：

```text
原始滞后边缘
  -> 统计原始边缘数和保护带边缘数
  -> 清除保护带内边缘
  -> 形成有效边缘栅格
```

模板提取和运行时匹配必须复用该步骤。禁止只在模板提取时过滤，否则运行时边界边缘仍可能影响距离图和额外边缘评分。

过滤后的有效边缘用于：

- 模板边缘点枚举；
- `edge_count`；
- `edge_density`；
- 运行时最少边缘数判断；
- Chamfer 距离图；
- 前向距离、覆盖率和缺失率；
- 反向额外边缘比例。

`edge_density` 保持以完整栅格化 ROI 像素数为分母，以有效边缘数为分子。

### 5.3 提取错误顺序

模板提取按有效边缘数执行以下检查：

1. `0`：`NoEdges`；
2. `> MAX_EDGE_POINTS`：`TooManyEdges`；
3. `< MIN_EDGE_POINTS`：`TooFewEdges`；
4. 其余情况构造模板。

删除边界接触检查及 `EdgesTouchRoiBoundary` 返回路径。原始边缘数超过 8192、但过滤后有效边缘数未超过上限时允许提取，因为模板和匹配不会保存或使用被过滤的点。

### 5.4 变换越界处理

保持当前行为：模板点经候选平移或旋转后越出 ROI，距离按最大值处理，并计入缺失率。

不得按候选动态移除越界点。动态改变评分分母会使搜索候选通过把难匹配点移出 ROI 获得更好分数，可能造成定位偏移和错误放行。

### 5.5 候选统计

`ShapeTemplateCandidate` 增加：

```text
raw_edge_count: Int64
border_filtered_edge_count: Int64
border_filtered_edge_ratio: Float64
```

定义：

```text
border_filtered_edge_ratio = border_filtered_edge_count / raw_edge_count
```

当 `raw_edge_count == 0` 时比例为 `0.0`。成功候选中的 `edge_count` 继续表示过滤后的有效模板点数。

GUI 在候选摘要中显示有效边缘数和边界过滤比例。初始版本不根据比例阻止确认，也不设置“合格”阈值。是否增加提示阈值应由实际样本的错误放行率和错误拒绝率决定。

## 6. 代码调整范围

### 6.1 边缘预处理

文件：`src/shape/preprocess.rs`

- 增加 `EDGE_GUARD_PX`。
- 在滞后检测后增加统一边界过滤函数。
- 为 `RasterizedEdges` 增加原始边缘和过滤边缘统计，或增加等价的内部统计结构。
- 从 `edge_points` 删除 `touches_boundary` 检查。
- 从 `ExtractionError` 删除 `EdgesTouchRoiBoundary`。
- 确保 `ShapeTemplateBounds` 基于过滤后的有效点计算。

### 6.2 匹配

文件：`src/shape/matching.rs`

- 确认距离变换输入为过滤后的有效边缘栅格。
- 确认少于 32 个待测有效边缘时仍返回固定 `Completed` 不匹配。
- 保持变换后越界点的最大距离和缺失处理。
- 不改变搜索范围、候选顺序、评分公式和默认阈值。

如果过滤在共享预处理阶段完成，前向和反向评分不应再增加独立边界判断。

### 6.3 应用消息与映射

文件：

- `src/app_controller/message.rs`
- `src/app_controller/actor/driver_responses.rs`
- `src/app_controller/actor_tests/shape_extraction/`

调整：

- 从 `ExtractShapeTemplateResponse` 删除 `EdgesTouchRoiBoundary`。
- 删除 `ExtractionError::EdgesTouchRoiBoundary` 到响应的映射。
- 在 `ShapeTemplateCandidate` 中增加边界过滤统计。
- 更新封闭错误映射和候选构造测试。

这是公共 Rust 枚举和消息结构的破坏性变更，必须与调用方在同一次提交中更新。

### 6.4 GUI

文件：

- `src/gui/texts.rs`
- `src/gui/shape_authoring_view.rs`
- `src/gui/roi_previews.rs`
- 相关 GUI 测试

调整：

- 删除“轮廓接触搜索区域边界，请扩大或移动搜索区域”失败文案。
- 从结构化失败文案完整性测试中删除对应响应。
- 在候选摘要中显示有效边缘数和边界过滤比例。
- 预览只绘制进入模板的有效边缘点，不绘制被过滤点；若需要展示过滤区域，应使用单独的非算法图层，不能混入模板点集。

### 6.5 资格样本与示例

文件：

- `src/shape/preprocess_tests.rs`
- `src/shape/matching_tests.rs`
- `src/shape/qualification.rs`
- `examples/shape_qualification.rs`
- `tests/fixtures/shape/manifest.json`
- `docs/plan/v2/qualification/shape-samples.md`

调整：

- 当前样本不再使用 `ExtractionTouchesRoiBorder` 分类；解析层保留该枚举值，仅用于读取冻结的历史 manifest 和验收记录，生产提取不再产生该分类。
- 将 `touching-border.pgm` 从预期提取失败改为成功提取测试；如果过滤后少于 32 个有效点，应补充更符合目标场景的合成样本，而不是降低最少点数。
- 增加“轮廓横穿 ROI，但内部仍有足够有效边缘”的固定样本。
- 增加边界保护带内边缘不会进入模板和距离图的断言。
- 更新 manifest 内容哈希及对应文档记录。
- 原有资格执行记录属于历史证据，不覆盖或伪装为新算法结果；新算法建立独立的样本版本和验收记录。

### 6.6 规范文档

至少更新：

- `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Contract/UseCases.md`
- 当前仍作为有效范围说明的 shape 文档

规范应明确：

- 提取和匹配统一忽略 4 px 保护带；
- 轮廓接触 ROI 不再是错误；
- `NoEdges`、`TooFewEdges` 和 `TooManyEdges` 基于有效边缘；
- 候选边界统计的字段和语义；
- 变换后越界点仍按缺失处理。

历史执行日志不做追溯修改，应通过本方案和后续执行记录说明契约变更。

## 7. 测试计划

### 7.1 单元测试

必须覆盖：

1. ROI 四边及四角的边缘被过滤。
2. 距边界恰好 3 px 的点被过滤，恰好 4 px 的点保留。
3. 横穿 ROI 的轮廓在删除两端后仍可生成模板。
4. 过滤后无有效边缘返回 `NoEdges`。
5. 过滤后为 1～31 个有效点返回 `TooFewEdges`。
6. 过滤后超过 8192 个有效点返回 `TooManyEdges`。
7. 原始边缘超过 8192、过滤后不超过上限时可以生成模板。
8. `ShapeTemplateBounds`、`edge_count`、`edge_density` 和边界统计准确。
9. 运行时距离图不包含保护带边缘。
10. 模板点经变换越界后仍降低覆盖率并增加缺失率。
11. 重复运行结果逐字段一致。

### 7.2 场景测试

建立以下图像组合：

- 正确安装，工件轮廓穿过 ROI；
- 零部件缺失；
- 零部件错位；
- 零部件方向错误；
- 工件沿 X/Y 正负方向轻微移动；
- 工件发生允许范围内的小角度旋转；
- 正常照明变化；
- ROI 内存在重复孔位或相似零部件；
- 仅保护带内存在强边缘；
- 新边缘从 ROI 外进入保护带。

每组同时记录：

- `matched`；
- `score`；
- `edge_coverage`；
- `missing_ratio`；
- `extra_edge_ratio`；
- `raw_edge_count`；
- `border_filtered_edge_count`；
- `border_filtered_edge_ratio`。

### 7.3 对照实验

对同一批样本比较：

1. 当前要求轮廓不接触 ROI；
2. 允许接触并保留全部边界点；
3. 允许接触并应用 4 px 保护带。

主要指标按优先级排序：

1. 错误放行率：缺失或错装却判定匹配；
2. 错误拒绝率：正确安装却判定不匹配；
3. 位姿扰动下结果稳定性；
4. 执行时间、内存和取消延迟。

## 8. 验收标准

功能验收：

- 轮廓穿过 ROI 时可以成功生成模板。
- 模板中不存在保护带内的点。
- 模板提取和运行时匹配使用相同有效边缘栅格。
- GUI 不再显示触边失败，并能显示边界过滤统计。
- 旧的触边错误和响应不存在残留分支。

准确率验收：

- 正确安装样本在允许位姿和照明范围内满足项目规定的错误拒绝率。
- 缺失、错装和方向错误样本满足项目规定的错误放行率。
- 必须单独报告零部件有效边缘占比不足 23% 的样本，不得仅以总体准确率掩盖该风险。
- 方案 3 的错误放行率不得高于方案 2，错误拒绝率应低于或等于方案 2。

工程验收：

- 全量单元测试、集成测试、格式检查和静态检查通过。
- 最大尺寸和最大边缘数下不突破现有资源上限。
- 不改变既有取消检查点和确定性要求。
- 更新所有当前有效的契约文档和固定样本元数据。

## 9. 实施顺序

1. 增加共享边界过滤和单元测试。
2. 让模板提取与匹配共同使用过滤后的边缘。
3. 删除触边错误及完整响应链路。
4. 增加候选统计和 GUI 展示。
5. 更新合成样本、manifest 和规范文档。
6. 执行三方案对照实验。
7. 根据错误放行率和错误拒绝率决定是否调整 ROI、匹配阈值或边界保护宽度。

不应在缺少对照数据时直接放宽 `minimum_edge_coverage` 或 `maximum_missing_ratio`。这会同时降低零部件缺失检测能力。优先调整 ROI，使零部件关键边缘完整位于有效区域，并减少无关工件边缘。