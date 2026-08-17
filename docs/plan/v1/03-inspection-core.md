# 阶段 3：算子、方案与 Inspection Core

## 1. 阶段目标

实现固定算子注册表、`color_mean_match`、不可变 Inspection Plan 和同步 Inspection Core，使固定 Frame 与有效配置可以在无 Actor、无 GUI、无真实摄像头条件下完成确定性检查。

## 2. 前置条件

- 阶段 2 已交付规范 Frame、配置模型、Expression AST 和校验框架；
- 应用级最大图像尺寸和取消宽限期已有可验证配置；
- 已阅读通用算子描述符、具体颜色算子及执行取消规约。

## 3. 实施范围

### 3.1 结果与执行错误类型

- [ ] 实现 `InspectionCoreOutcome`：Completed、Failed、Cancelled。
- [ ] 实现 `InspectionCoreOutput`、InspectionResult 所需的判定、测量、缺陷和可视化纯值类型。
- [ ] 实现 `InspectionError`：OperatorExecutionFailed 和 DecisionEvaluationFailed。
- [ ] 保持业务 Fail、执行 Failed 和 Cancelled 三者严格区分。
- [ ] 测量、缺陷和可视化数据均能关联来源 StageId，并保持阶段稳定顺序。

### 3.2 OperatorDescriptor 和注册表

- [ ] 实现完整描述符结构：参数、输入、输出、构建、执行和取消契约。
- [ ] 实现封闭 ParameterSchema，禁止隐式类型转换、未知字段和默认补全。
- [ ] 实现 OutputContract、StageOutput 名义类型和 DecisionField 映射。
- [ ] 实现参数与执行错误码命名空间校验。
- [ ] 实现前序输出和派生产物需求的静态声明类型。
- [ ] 注册表初始化时验证 ID 唯一、字段唯一、类型映射、错误码和取消上界。
- [ ] 注册表发布后不可变。
- [ ] v1 正式注册表只注册 `color_mean_match`。

测试可定义不进入正式注册表的合成算子，用于验证失败、取消和前序输出组合。

### 3.3 `color_mean_match` 参数与构建

- [ ] 实现类型化参数：ROI、目标 HSV 和容差。
- [ ] 严格检查全部必填字段、未知字段、Float64 类型和有限值。
- [ ] 按规约声明顺序执行范围与跨字段校验，返回具体稳定错误码。
- [ ] 不裁剪、不修正无效 ROI。
- [ ] 完整校验后构建不依赖注册表后续变化的不可变执行对象。
- [ ] 有效参数在构建期失败时进入致命错误路径，而不是 ConfigInvalid。

### 3.4 `color_mean_match` 算法

- [ ] 使用 floor/ceil 规则把归一化 ROI 映射为半开像素区域。
- [ ] 对尺寸、像素数量和累加执行溢出检查。
- [ ] 按 y、x 稳定顺序使用整数累加 R、G、B。
- [ ] 先求 RGB 算术均值，再按规约明确公式转换 HSV。
- [ ] Hue 分支顺序和圆周最短距离严格符合规约。
- [ ] 使用包含边界的 H、S、V 独立容差判断。
- [ ] 输出全部规定字段、稳定顺序的测量、空缺陷和无可视化表示。
- [ ] 不使用会改变分支、颜色语义或数值顺序的图像库默认实现。
- [ ] 不执行 Gamma、白平衡、颜色标定或隐式增强。

### 3.5 算子取消

- [ ] 接收单任务 CancellationSignal 的只读观察端。
- [ ] 在首像素前、每行后、RGB 均值后和 StageOutput 构造前检查取消。
- [ ] 观察到取消时释放未提交临时值并返回 Cancelled。
- [ ] 不设置、复位或替换取消信号。
- [ ] 在目标部署环境测量最大输入下的最坏取消响应时间。
- [ ] 将资格验证结果写入正式描述符，并验证小于取消宽限期扣除 Core 余量后的上限。

### 3.6 Inspection Plan 构建

- [ ] 从完整有效配置按配置顺序解析启用阶段参数。
- [ ] 禁用阶段完成完整校验，但不构建为 Executable Stage。
- [ ] 静态绑定前序阶段输出、判定字段和派生产物键。
- [ ] 构建 ExecutableDecisionRule，并保留可检查的原始结构和引用信息。
- [ ] 构建包含 scheme_id、revision、可执行阶段和判定规则的不可变 Plan。
- [ ] 保证构建全有或全无，部分阶段不得发布。
- [ ] 完整校验成功后构建失败直接进入致命错误路径。
- [ ] 支持空执行方案，但必须保留显式 DecisionRule。

### 3.7 阶段累计上下文

- [ ] Inspection Core 按 Plan 线性顺序执行可执行阶段。
- [ ] 每个成功阶段恰好提交一个不可变 StageOutput。
- [ ] 已提交输出不得修改或覆盖。
- [ ] Failed 和 Cancelled 立即短路，不执行后续阶段和判定。
- [ ] 失败或取消不得提交本阶段部分输出、测量或可视化数据。
- [ ] 实现按构建期绑定访问前序输出，算子不得任意查询其他 StageId。

### 3.8 派生产物 Provider

- [ ] 建立单次 Inspection Core 调用范围内的类型化 Provider 和缓存。
- [ ] 使用包含全部结果参数的 ArtifactKey。
- [ ] 首次请求时惰性计算，同键成功结果至多计算一次。
- [ ] 成功产物不可变并通过共享引用复用。
- [ ] 失败或取消不发布部分产物，也不缓存失败项。
- [ ] Core 返回后释放缓存，不跨任务或 Frame 共享。

`color_mean_match` 不请求派生产物；该基础设施应通过合成生产者测试，不得为了“用上它”改变正式算子。

### 3.9 DecisionRule 执行

- [ ] `AlwaysPass` 和 `AlwaysFail` 直接产生对应正常判定。
- [ ] Expression 只读取构建期已绑定的公开判定字段。
- [ ] Compare 按左后右求值；And/Or 按配置顺序短路。
- [ ] 使用规约定义的精确值比较和字符串语义。
- [ ] 运行期缺少已绑定字段或类型不符视为内部不变量破坏。
- [ ] 空执行方案仍执行显式规则，不采用默认 Pass。

### 3.10 Core 取消边界

- [ ] 在首阶段前、阶段之间、最终判定前和构造 Completed 前观察取消。
- [ ] 任一边界观察到取消后立即短路并释放中间资源。
- [ ] Core 不读取时间、不决定取消原因、不管理截止时间。
- [ ] Core 不访问 AppState、Latest Frame Store、文件系统、GUI 或摄像头。

## 4. 测试要求

### 4.1 颜色算子表格测试

- [ ] 单像素黑、白、红、绿、蓝和灰色；
- [ ] Hue 0/360 环绕距离；
- [ ] 低饱和度仍比较 Hue；
- [ ] 容差边界恰好相等；
- [ ] ROI 位于四边、覆盖整图和最小有效区域；
- [ ] 非整数 ROI 的 floor/ceil 栅格化；
- [ ] 参数每个稳定错误码；
- [ ] 输出范围、字段类型和测量顺序。

### 4.2 Plan 与 Core 测试

- [ ] 空阶段 + AlwaysPass/AlwaysFail；
- [ ] 禁用阶段不执行、不输出且不得被引用；
- [ ] 多阶段稳定顺序和累计输出；
- [ ] 算子 Failed 后不执行后续阶段；
- [ ] 算子 Cancelled 和 Core 边界取消；
- [ ] Expression 引用、精确比较和短路顺序；
- [ ] 同一输入和取消观察序列得到相同结果。

### 4.3 资源与副作用测试

- [ ] 失败和取消不留下部分 StageOutput；
- [ ] 派生产物同键只成功计算一次；
- [ ] Core 调用结束后不保留 Frame 或执行上下文借用；
- [ ] 测试算子无法从执行接口取得文件、GUI、摄像头或 AppState 能力。

## 5. 交付物

- 固定 Operator Registry 与完整描述符验证；
- `color_mean_match` 类型化参数、构建器和执行器；
- 不可变 Inspection Plan 及构建流程；
- DecisionRule 可执行表示；
- 同步 Inspection Core、结果和错误类型；
- 取消与确定性测试套件。

## 6. 完成标准

- 使用文档示例配置和固定 RGB 图像可以构建 Plan 并完成检查；
- Pass、Fail、Failed、Cancelled 的语义没有混用；
- `color_mean_match` 的边界和稳定错误码均有测试；
- 空执行方案、禁用阶段、表达式和短路行为符合规约；
- Core 无外部业务副作用，且不依赖 Actor、GUI 或真实摄像头；
- 正式注册表只包含规约允许的唯一算子。

## 7. 非目标

- 不启动独立 Worker 线程；
- 不实现 Inspection Actor、超时或取消原因裁决；
- 不生成 InspectionMetadata 或 InspectionEvent；
- 不访问配置文件、摄像头或 GUI；
- 不增加其他正式检查算子。

## 8. 主要参考规约

- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
