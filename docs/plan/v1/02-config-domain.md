# 阶段 2：领域模型与配置系统

## 1. 阶段目标

实现不依赖 GUI、Actor 和真实摄像头的领域基础类型与 v1 配置系统，使配置能够严格解码、形成完整内存模型、执行确定性校验并稳定序列化。

本阶段交付的类型将成为后续 Scheme Manager、Inspection Plan、App Controller 和 GUI 快照的共同基础。

## 2. 前置条件

- 阶段 1 的工程结构、测试工具和固定部署配置已完成；
- 已阅读配置文件格式、判定表达式、Frame 格式及配置有效性规约；
- 已确定严格 JSON 实现方案能够检测重复字段并区分整数与浮点数值词法。

## 3. 实施范围

### 3.1 公共标识和时间类型

- [ ] 实现 `ModeSessionId`、`InspectionId`、`FrameId`、`SchemeId`、`StageId`、`OperatorId` 等强类型标识。
- [ ] 实现标识词法构造和稳定比较，不在调用点散落正则判断。
- [ ] 实现 `UtcTimestamp { unix_seconds, nanosecond }`，保证纳秒字段范围有效。
- [ ] 明确 UTC 时间只用于业务展示与关联，不提供超时排序 API。
- [ ] 为无效构造、边界值和标识唯一性辅助逻辑补测试。

### 3.2 规范 Frame 基础类型

- [ ] 实现不可变 `Rgb8Image`：非零宽高、应用级尺寸上限、紧凑 RGB8 布局。
- [ ] 对 `width × height × 3`、坐标偏移及后续累加上界执行检查运算。
- [ ] 提供只读像素访问，不暴露发布后的可变字节别名。
- [ ] 实现不可变 `Frame { frame_id, captured_at, image }`。
- [ ] 保证 Frame 不包含运行期格式标识与裸字节的可错配组合。

Camera SDK 到该类型的转换放在阶段 5；本阶段使用固定字节构造和测试。

### 3.3 配置内存模型

- [ ] 实现 `InspectionSchemeConfig`、`StageConfig` 和封闭的 `DecisionRule`。
- [ ] 实现保留 JSON 结构和数值类别的 `ParameterValue`。
- [ ] 保持阶段和数组顺序，不使用会隐式重排业务数组的容器。
- [ ] 实现 `ExpressionValue`、`Expression` 和 `ComparisonOperator` 的封闭 AST。
- [ ] 不允许脚本、函数地址、任意闭包或未声明扩展进入配置模型。

### 3.4 严格 JSON 解码

- [ ] 拒绝 BOM、无效 UTF-8 和非严格 JSON 语法。
- [ ] 拒绝顶层非 Object、重复字段、外围未知字段、缺失字段和类型错误。
- [ ] 只接受 `format_version = 1`，不猜测、迁移或降级未知版本。
- [ ] 对 DecisionRule、Expression 节点和比较操作符使用封闭判别字段。
- [ ] 保证参数 Object 中的重复字段也不会被普通映射静默覆盖。
- [ ] 区分 Int64 和 Float64 的 JSON 词法：整数不得隐式成为 Float64，浮点不得隐式成为 Int64。
- [ ] Decode 只负责形成完整内存配置；标识、领域和算子有效性留给配置校验。
- [ ] 将错误稳定分类为 `ConfigLoadFailed` 的 Open、Read、Decode 阶段所需数据。

本阶段可以先实现字节到配置的纯 codec；文件打开和异步 Scheme Manager 集成在阶段 6 完成。

### 3.5 Expression 结构与静态类型

- [ ] 实现四种值类型：Bool、Int64、Float64、String。
- [ ] 验证有限 Float64、字符串 Unicode 标量数量上限。
- [ ] 验证 AST 最大深度 64、节点总数 1024、And/Or 操作数 2～64。
- [ ] 实现 Not、And、Or、Eq、Ne、Lt、Le、Gt、Ge 的静态类型规则。
- [ ] 禁止隐式类型转换、Bool/String 顺序比较和非布尔根节点。
- [ ] 将 StageOutputRef 的类型解析抽象为显式类型环境，供阶段 3 的算子输出声明接入。
- [ ] 实现确定性的首错位置 `ExpressionPath` 和稳定错误码。

### 3.6 配置位置和错误模型

- [ ] 实现 `AppCommandError` 中配置相关错误的结构化部分。
- [ ] 实现 `ConfigLocation`、`StageLocation`、`ParameterPath`、`DecisionRuleLocation` 和 `ExpressionPath`。
- [ ] 位置类型使用封闭变体，不让 GUI 通过解析诊断字符串定位字段。
- [ ] 稳定错误码与 `diagnostic` 分离；诊断文本不得成为程序分支输入。
- [ ] 配置校验遇到首个问题停止，保证同一输入得到稳定首错。

### 3.7 配置静态校验框架

- [ ] 按规约顺序校验 scheme_id、revision、name、stages、StageId 唯一性。
- [ ] 校验 `revision >= 1`、名称长度、控制字符和首尾空白。
- [ ] 校验 StageId 词法和重复项，禁用阶段同样参与。
- [ ] 定义算子注册表查询接口，使本阶段校验框架可用测试注册表验证未知 OperatorId。
- [ ] 定义参数校验和输出类型查询接口；具体描述符和唯一正式算子在阶段 3 实现。
- [ ] 校验启用阶段引用只能指向更早启用阶段，且禁用阶段不得被引用。
- [ ] 校验 DecisionRule 引用存在、启用、字段公开且类型匹配。
- [ ] 支持无配置阶段、无启用阶段及 AlwaysPass/AlwaysFail。

### 3.8 DraftMutation 纯逻辑

- [ ] 实现封闭 `DraftMutation` 的全部变体。
- [ ] 对单个 mutation 建立候选草稿，不原地提交半成品。
- [ ] 实现字段级校验与完整配置校验的明确分界。
- [ ] 保持 `scheme_id` 和 `revision` 不可由普通 mutation 修改。
- [ ] 移动、启用、替换算子或参数时不改变 StageId。
- [ ] 允许字段级修改后暂时存在悬空、前向或禁用阶段引用，留待完整校验拒绝。
- [ ] 仅返回候选值或结构化错误；`draft_version` 的状态提交由阶段 7 的 App Controller 负责。

### 3.9 稳定序列化

- [ ] 按规约固定顶层、阶段、DecisionRule 和 Expression 字段顺序。
- [ ] 使用两个空格缩进、LF 和一个末尾换行。
- [ ] 保持阶段和表达式操作数顺序。
- [ ] 按参数模式声明顺序输出参数 Object。
- [ ] Int64 和 revision 使用整数词法；Float64 使用可往返且保留浮点类别的最短表示。
- [ ] 不补默认值、不保留未知字段、不输出 v1 以外格式。

原子临时文件替换属于阶段 7 的保存闭环，本阶段只交付确定性字节序列化能力。

## 4. 测试要求

### 4.1 Frame 测试

- [ ] 零尺寸、超上限尺寸、长度不符和乘法溢出被拒绝；
- [ ] RGB 通道和坐标偏移符合规范；
- [ ] 共享后不存在可变像素入口。

### 4.2 配置 codec 测试

- [ ] 文档示例能够成功解码；
- [ ] BOM、重复字段、未知字段、未知 kind、未知 operator 和数值词法分别进入正确错误类别；
- [ ] 参数 Null 能完成外围解码，但在参数校验阶段失败；
- [ ] 序列化结果逐字节稳定；
- [ ] `decode(encode(config))` 保持逻辑等价。

### 4.3 校验测试

- [ ] 覆盖名称、revision、StageId、重复阶段和未知算子；
- [ ] 覆盖禁用阶段、前向引用、缺失字段和输出类型不匹配；
- [ ] 覆盖 Expression 深度、节点数、arity、字面量和全部类型规则；
- [ ] 每个错误断言结构化 location 和稳定 code，不只匹配文本。

### 4.4 DraftMutation 测试

- [ ] 每个变体至少有成功、目标不存在和边界失败用例；
- [ ] 失败不改变原草稿；
- [ ] StageId 在移动和定义替换后保持不变；
- [ ] 字段级允许但完整校验拒绝的跨阶段错误具有明确测试。

## 5. 交付物

- 强类型标识、UTC 时间、Rgb8Image 和 Frame；
- 完整 v1 配置与 Expression AST；
- 严格 JSON 解码和稳定序列化；
- 结构化配置位置与错误类型；
- 配置校验框架和 DraftMutation 纯逻辑；
- 覆盖格式与校验边界的测试样例集。

## 6. 完成标准

- 文档示例配置可严格读取、完整校验并稳定写回；
- 无效 JSON 与已形成内存配置后的无效业务数据被正确区分；
- Int64/Float64 不发生隐式转换；
- Expression 类型检查和结构上限完整实现；
- Frame 类型自身保证规范 RGB8 布局；
- 所有测试无需 GUI、Actor 或真实摄像头即可运行。

## 7. 非目标

- 不构建可执行 Inspection Plan；
- 不执行 `color_mean_match`；
- 不访问真实配置文件或实施原子替换事务；
- 不提交 AppState、draft_version 或 revision 状态变化；
- 不实现摄像头采集和 GUI 表单。

## 8. 主要参考规约

- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/FrameFormat.md`
- `docs/core/Contract.md`
