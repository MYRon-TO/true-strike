# 轮廓模板匹配算子规约

`shape_template_match` 在生产检查、编辑提取、ROI 预览和结果可视化中共用以下规则。

## 1. 身份、输入与参数

- `operator_id = shape_template_match`，输入为规范不可变 RGB8 Frame；不读取前序输出或外部模板路径。
- 参数 Object 字段顺序固定为 `search_roi`、`template`、`low_threshold`、`high_threshold`、`maximum_translation_x_px`、`maximum_translation_y_px`、`maximum_rotation_deg`、`maximum_match_distance`、`minimum_edge_coverage`、`maximum_missing_ratio`。
- `search_roi` 复用规范归一化矩形 ROI：`x,y,width,height` 均为有限 Float64，左上 `floor`、右下 `ceil`、半开区间。
- `low_threshold`、`high_threshold` 为 Int64 梯度单位，范围 `0..=2040`，关系为 `0 < low_threshold <= high_threshold`；推荐 `112/224`。
- X/Y 最大平移为 Int64 `0..=16 px`，推荐均为 `15 px`；最大旋转为有限 Float64 `0.0..=8.0°`，推荐 `5.0°`。
- 最大匹配距离为有限 Float64 `0.0..=8.0 px`，推荐 `3.0 px`；最小覆盖率和最大缺失率均为有限 Float64 `0.0..=1.0`，推荐 `0.77`、`0.23`。额外边缘系数固定为 `2.0`，不是参数。
- 搜索 ROI 栅格宽高必须分别等于模板规范宽高。

参数首错顺序固定为：按上述字段顺序执行 Object/类型/单字段范围检查；随后依次检查 `low_threshold > 0`、`low_threshold <= high_threshold`、ROI 栅格非空且在 Frame/模板上限内、ROI 与模板尺寸相等、模板完整解码。稳定错误码依次使用：

```text
operator.shape_template_match.parameter.invalid_low_threshold
operator.shape_template_match.parameter.threshold_order
operator.shape_template_match.parameter.invalid_search_roi
operator.shape_template_match.parameter.dimension_mismatch
operator.shape_template_match.parameter.invalid_template
```

单字段模式错误使用 `operator.shape_template_match.parameter.invalid_<field_id>`；模板内部首错作为 `invalid_template` 的结构化原因保留，不把诊断文本当作分支依据。

## 2. 模板逻辑值与单文件编码

`ShapeTemplate` 在构造完成后不可变：版本 `1`（u16）、规范宽高 u16、坐标系 `roi_pixel_top_left_v1`、按 `(y,x)` 严格递增且无重复的 `(x:u16,y:u16)` 点、元素计数 u32 和 CRC-32/ISO-HDLC。宽度 `1..=1280`、高度 `1..=720`、像素数不超过 `921600`，点数 `32..=8192`，每点必须在规范尺寸内。

ParameterValue/JSON Object 字段顺序固定为：

```text
template_format_version
canonical_width
canonical_height
coordinate_system
element_count
point_data_base64
integrity_crc32
```

版本、宽、高、计数使用 Int64；点数据逐点按 `x u16 little-endian`、`y u16 little-endian`；文本为 RFC 4648 标准 Base64，必须 `=` 填充、不得有空白；CRC 文本为 8 个小写十六进制字符。CRC 输入精确为 `TSST`、`template_format_version u16 LE`、宽 u16 LE、高 u16 LE、坐标系 UTF-8 字节、计数 u32 LE、未封装点数据。最大原始点数据 32768 字节，最大 Base64 43692 字符，完整紧凑模板参数最大 43884 字节。

解码必须先检查 Object/字段布局、字段类型、版本、坐标系、尺寸、计数、计数上限、Base64 文本上限，之后才分配和 Base64 解码；再依次检查 Base64、解码长度、CRC 文本、CRC，最后检查点数下限、严格顺序/重复、坐标和模板退化语义。CRC 必须先于点语义校验。稳定内部首错名称沿用冻结枚举：`NotObject`、`WrongFieldLayout`、`WrongFieldType`、`UnknownVersion`、`UnknownCoordinateSystem`、`InvalidDimension`、`InvalidElementCount`、`ElementCountExceeded`、`Base64TextTooLong`、`InvalidBase64`、`PointDataLengthMismatch`、`InvalidCrcText`、`IntegrityMismatch`、`InvalidTemplate`。

外围 JSON 只形成 ParameterValue：JSON 语法/外围结构错误是 `ConfigLoadFailed(..., Decode, ...)`；模板字段、Base64、CRC 或点语义错误均在算子参数校验中成为 `ConfigInvalid`。不得按 OperatorId 在外围解码器中解释模板。

## 3. 固定预处理与模板构造

ROI 原点在左上，X 向右、Y 向下。唯一管线为：规范 RGB8 → 整数 BT.601 `gray=(77R+150G+29B+128)>>8` → 横向及纵向各一次 `[1,4,6,4,1]/16` 5×5 二项式平滑 → clamp-to-edge → Sobel `abs(gx)+abs(gy)` → 四方向 NMS → 双阈值、固定邻接顺序的 8 邻域滞后 → 清除距 ROI 任一边界小于 4 px 的边缘 → 行优先点枚举。不得自动阈值、抽样、容量截断、随机化、只保留最大轮廓或形态学补偿。模板提取和匹配必须使用相同的过滤后有效边缘栅格。

轮廓接触或穿过 ROI 不构成提取失败。无有效边缘、有效边缘少于 32、有效边缘超过 8192 分别为 `NoEdges`、`TooFewEdges`、`TooManyEdges`。有效边缘数在 4 px 边界保护带过滤后计算；原始边缘超过 8192 但有效边缘未超过上限时允许提取。未来轮廓提取候选必须复用本节预处理和第 2 节模板构造/验证，不得另建语义。

## 4. 搜索、评分与确定性

待测 ROI 使用同一预处理和 4 px 边界保护带。距离图采用轴向 3、对角 4 的有界 Chamfer，固定正向、反向各一次扫描。模板点绕像素中心质心旋转再平移；固定 f64 运算顺序，最终 round-half-away-from-zero 到整数像素。粗搜平移步长 2 px、旋转步长 1°；按稳定候选顺序取 Top 8，再在各自邻域以 1 px、0.25°细化并去重，且不得越过配置上限。变换后越出 ROI 的模板点按最大距离和缺失处理，不得从候选评分分母中动态删除。

候选顺序：零变换优先；随后依次按旋转绝对值、旋转值、Y 平移绝对值、Y 值、X 平移绝对值、X 值递增。前向均值按单点 8 px 截断；`edge_coverage` 是前向距离不大于 2 px 等价距离的模板点比例，`missing_ratio=1-edge_coverage`。仅对最终 8 候选计算反向覆盖；变换模板包围盒外扩 2 px 之外的待测边缘不参与，得到 `extra_edge_ratio`。

`score=min(8.0, forward_mean_px + 2.0*extra_edge_ratio)`；`matched = score <= maximum_match_distance && edge_coverage >= minimum_edge_coverage && missing_ratio <= maximum_missing_ratio`。并列依次选择较低 score、较高 coverage、较低 missing、较低 extra、较早候选。不得由哈希迭代、非稳定排序、并行归并或近似计算改变结果。

待测无边缘或边缘不足是正常 `Completed` 不匹配：`score=8.0`、coverage `0.0`、missing `1.0`、零变换。偏移/旋转超限、破损、额外边缘及普通不匹配均不是执行错误。有效显式输入仍无法完成算法时仅使用稳定执行错误 `operator.shape_template_match.execution.preprocessing_failed` 或 `operator.shape_template_match.execution.internal_capacity_exceeded`；配置关系错误不得延迟成执行错误。

## 5. 输出契约

StageOutput 名义类型 `shape_template_match_output_v1`，七个必填字段的稳定顺序为：

```text
matched: Bool
score: Float64
translation_x: Float64
translation_y: Float64
rotation_deg: Float64
edge_coverage: Float64
missing_ratio: Float64
```

数值测量数组只包含六项，并按 `score`、`translation_x`、`translation_y`、`rotation_deg`、`edge_coverage`、`missing_ratio` 的顺序产生。`matched: Bool` 只属于 StageOutput 和 DecisionField，不进入数值测量数组，也不得编码为数值测量。

DecisionField 为 `matched` Bool，以及 `score`、`edge_coverage`、`missing_ratio` Float64；平移和旋转只在上述六项数值测量中公开。平移单位 ROI 像素，正 X 向右、正 Y 向下；旋转单位度，绕模板质心，图像坐标中正值顺时针。score 范围 `[0,8]`，coverage/missing `[0,1]`，平移分别在配置的正负 X/Y 上限内，旋转在配置的正负角度上限内。不匹配始终输出完整最佳候选 StageOutput 和六项数值测量。缺陷数组为空。可视化按稳定顺序恰好贡献 `SearchRegion`、`ExpectedTemplate`、`BestMatch`、`MissingTemplate` 四项：SearchRegion 为 Frame 像素坐标 PixelRect；其余为最多 8192 点的 PixelPointSet。ExpectedTemplate 是 search ROI 原点加模板原始点；BestMatch 使用最终最佳平移/旋转及本规约量化；MissingTemplate 是最终候选中未满足覆盖距离阈值的变换模板点，允许稳定空集合但不得省略该图元。图元均携带来源 StageId。

## 6. 取消、资源与所有权

取消模式为 Cooperative，至少在 ROI 每 32 行；横/纵平滑、Sobel/NMS 每 32 行；滞后每 1024 队列元素；距离变换每 32 行；搜索每 8 候选；每个最终反向候选；输出构造前观察同一信号。观察后释放未提交缓冲区并返回 `Cancelled`，不得发布部分输出。声明 `max_cancel_latency = 250 ms`，与 Core 余量之和必须小于 10 s。

设 `P` 为 ROI 像素数，`N` 为模板点数。临时内存上界为 `P + 2P + 5P + P*(1+sizeof(usize)) + P + 16384*64 + (P+8N)` 字节。在 `usize` 为 8 字节、ROI 为 1280×720、模板为 8192 点、搜索范围为 ±16 px 和 ±8° 时，上界为 18,624,512 字节。

解码后的模板不可变且不保留原文本、Frame、GUI 对象或路径。Scheme Manager 构建的不可变 Plan 持有模板；任务只经固定 Plan 共享引用读取，任务结束释放 Worker/Actor 的 Plan 引用，最后一个 Plan 引用释放时模板销毁。临时图像、距离、候选和反向标记仅属于当前调用，不跨任务缓存。

最终匹配结果必须向 Core 暴露生成上述图元所需的最小、确定、有界生产数据；GUI 不执行旋转、量化、距离判断或缺失判定。图元属于单次调用，不跨任务缓存。取消或执行失败不得返回部分点集。模板提取成功摘要包含过滤后 `edge_count`、`edge_density = edge_count / rasterized_roi_pixel_count`、`raw_edge_count`、`border_filtered_edge_count` 和 `border_filtered_edge_ratio`；过滤比例只用于展示和验证，不作为失败门限。NoEdges、TooFewEdges、TooManyEdges、ROI/阈值无效和资源边界保持结构化提取失败。

## 7. 生产预览、提取与范围边界

生产 composition 为 `shape_template_match` 登记 presentation projector，只从已验证参数投影 `ShapeSearchRoi`。GUI 在固定最新 Frame 上绘制该 ROI；它不解析模板或任意 `ParameterValue`。检查完成后的四类图元由算子/Core 生成并绑定 Presentation 固定 Frame，GUI 只进行坐标投影和绘制。

编辑提取由 App Controller 固定会话、草稿版本、显式 ROI/阈值和 Frame，经 application/inspection 的有界 authoring facade 在独立阻塞环境执行；候选确认最终只形成一次草稿 mutation，不建立 Authoring Actor。本实现不支持尺度、透视、非刚性形变、GPU 或外部模板文件。

**注意事项**：执行截止为 30 s，算子声明的取消延迟上界为 250 ms，取消宽限期为 10 s。三者的起算点和用途见[执行、并发与取消规约](../Contract/ExecutionAndCancellation.md)。

**免责声明**：参考工控机测试的豁免不代表设备验收通过。开发机 release 实测的最大工作量耗时为 271.690 ms，最大取消观察延迟为 0.180 ms。这些数据仅适用于该测试环境。
