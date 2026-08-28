# 阶段 5：轮廓算子与检查核心接入

## 1. 阶段目标

依据阶段 4 的正式规约实现轮廓模板匹配算子，将其接入参数校验、正式注册表、Plan 构建、Inspection Core、判定表达式和结果测量。本阶段使已有完整模板的 v2 配置可执行，不实现 GUI 模板提取和最终可视化。

## 2. 前置条件

- 阶段 2 的编辑目录和表达式候选支持多个算子；
- 阶段 4 已完成模板编码和完整算子规约；
- 算法原型已经满足参考 CPU 的资源与取消资格；
- 生产阶段投影不再假定全部阶段都是 `color_mean_match`。

## 3. 模块与类型

- [x] 新增独立 `shape_template_match` 算子模块及测试目录；
- [x] 定义类型化 ROI、预处理、搜索上限、容差和不可变模板类型；
- [x] 模板编码值只在配置边界解析，执行循环不重复 Base64 解码或完整性校验；
- [x] 构建后的 Executable 持有不可变、执行就绪的模板；
- [x] 不保留 ParameterValue、配置文件路径、GUI 状态或 Frame；
- [x] 公共算法模块不访问 AppState、Latest Frame Store 或注册表。

## 4. 参数模式与校验

- [x] 按正式规约扩展 ParameterSchema 或增加有界模板专用校验；
- [x] 按稳定顺序校验必填字段、类型、范围和跨字段关系；
- [x] 在大内存分配前检查编码长度、规范尺寸、元素计数和搜索候选上限；
- [x] 校验模板版本、完整性和坐标范围；
- [x] 搜索范围与 ROI、模板尺寸组合必须满足资源上界；
- [x] 所有具体错误使用 `operator.shape_template_match.parameter.*`；
- [x] 字段级修改和完整配置校验使用一致的参数自身规则；
- [x] 有效参数无法构建执行对象仍是内部契约破坏。

## 5. OperatorDescriptor

- [x] 注册稳定 OperatorId 和 StageOutputTypeId；
- [x] FrameAccess 设置为 Required；
- [x] 明确无前序输出，除非正式规约已经声明；
- [x] 声明完整 StageOutput 字段和 DecisionField；
- [x] 声明测量顺序和单位；
- [x] 本阶段 VisualizationDescriptor 可以保持空，阶段 6 再按规约扩展；
- [x] 声明执行错误、确定性、资源和取消契约；
- [x] 描述符初始化验证覆盖新增字段和错误码。

将算子加入 `OperatorRegistry::formal()` 前，全部描述符自检必须通过。

## 6. 执行实现

### 6.1 预处理

- [x] 严格复现规约中的 ROI 栅格化、颜色转换、平滑和边缘提取；
- [x] 任何临时图像尺寸均由已检查的 ROI 尺寸计算；
- [x] 第三方图像函数的边界模式和输出语义通过封装固定；
- [x] 无有效待测边缘按规约产生正常不匹配或声明错误，不由实现临时决定；
- [x] 在声明检查点观察同一 CancellationObserver。

### 6.2 搜索与评分

- [x] 按固定顺序遍历旋转和平移候选；
- [x] 保持原型确定的粗到细策略和并列裁决；
- [x] 所有累计和索引运算检查溢出；
- [x] 输出只使用有限 Float64；
- [x] 超过搜索范围不得继续扩大搜索；
- [x] 取消时释放未提交临时产物并返回 Cancelled；
- [x] 不匹配和破损返回 Completed，且提交完整输出与测量。

## 7. Inspection Core 集成

- [x] Core 能累积颜色和轮廓阶段的不同名义 StageOutput；
- [x] 输出契约检查覆盖轮廓字段类型和顺序；
- [x] DecisionRule 可以读取轮廓算子的公开 DecisionField；
- [x] 多阶段测量按执行阶段和算子声明顺序稳定合并；
- [x] 一个轮廓阶段失败或取消时，后续阶段和 DecisionRule 不执行；
- [x] 本阶段继续输出 `Visualization::None`，不得构造临时 GUI 图元；
- [x] 空方案、纯颜色方案和混合方案行为均保持正确。

## 8. 配置、Plan 与快照

- [x] v2 codec 能按模板参数模式确定性写出并重新读取轮廓阶段；
- [x] Scheme Manager 能校验并构建轮廓 Executable Stage；
- [x] 保存草稿继续以完整 Plan 构建成功为前提；
- [x] ProductionStagePreview 使用封闭预览类型表达颜色 ROI 和轮廓 search ROI；
- [x] GUI 阶段列表可以识别轮廓算子，即使本阶段参数编辑只读；
- [x] OperatorEditorCatalog 自动包含轮廓 DecisionField；
- [x] 表达式下拉可建立对轮廓 `matched` 和其他公开字段的引用。

## 9. 测试要求

### 9.1 参数与模板

- [x] 每个字段缺失、未知、类型错误和边界错误；
- [x] 模板版本、编码、长度、完整性、计数和坐标错误；
- [x] 最大合法模板和超限模板；
- [x] 搜索组合工作量上限；
- [x] 参数编码、解码、校验和构建往返。

### 9.2 执行

- [x] 标准匹配；
- [x] 有限平移和旋转匹配；
- [x] 超限位姿、破损、干扰和错误图案不匹配；
- [x] 全部输出范围、单位和字段顺序；
- [x] 每个取消检查点；
- [x] 最大检查点间工作量资格；
- [x] 相同输入重复执行结果完全一致。

### 9.3 组合

- [x] 纯轮廓方案；
- [x] 颜色后轮廓、轮廓后颜色；
- [x] DecisionRule 引用轮廓 Bool 和 Float64 字段；
- [x] 禁用轮廓阶段不执行且不得被引用；
- [x] 轮廓失败和取消短路后续阶段；
- [x] 保存、重新加载和生产构建保持模板及结果一致。

## 10. 交付物

- 正式轮廓算子实现和类型化模板；
- 参数校验、错误码和完整 OperatorDescriptor；
- 正式注册表与 Plan/Core 集成；
- 多算子生产阶段投影和编辑目录；
- 参数、算法、取消、组合和配置回归测试。

## 11. 完成标准

- 含完整轮廓模板的 v2 配置可以加载、校验、保存和执行；
- 轮廓结果可以参与 DecisionRule；
- 不匹配与执行错误边界符合正式规约；
- 最大输入的资源和取消保证符合阶段 4 资格值；
- 颜色算子和既有 Core 行为无回归；
- 全部质量门禁通过。

## 12. 非目标

- 不提供从 Frame 提取模板的 GUI；
- 不允许插入缺少模板的无效轮廓阶段；
- 不实现轮廓结果图元；
- 不修改摄像头或预览渲染；
- 不根据样本自动调整容差。

## 13. 主要参考

- `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `src/scheme/registry.rs`
- `src/scheme/plan.rs`
- `src/inspection/operator.rs`
- `src/inspection/core.rs`
- `src/app_controller/snapshot.rs`
