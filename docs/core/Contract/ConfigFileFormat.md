# 配置文件格式规约

产品方案和现场绑定独立保存。阶段有效性与方案构建见[配置、方案与算子](./SchemeAndOperators.md)，表达式类型见[判定表达式](./DecisionExpression.md)。

## 现场设备绑定

现场维护一份当前绑定表，供所有产品共用。以下设备标识仅为示例。

```json
{
  "bindings": [
    { "channel_id": "left", "device_id": "camera_001" },
    { "channel_id": "right", "device_id": "camera_002" }
  ]
}
```

- 每项将一个逻辑位置绑定到一个物理设备。`channel_id` 和 `device_id` 各自唯一。交换两路设备时，按修改后的整张表校验和提交。
- `device_id` 是摄像头后端用于枚举和打开同一设备的稳定标识。显示名称和枚举序号不参与匹配。标识缺失或有歧义时报告对应通道，不能按枚举顺序补位。
- 维护人员在 Home 更新绑定。保存失败保留原表。进入工作模式时固定当前绑定，退出后释放。设备是否在线由打开操作确认。
- 绑定表可以覆盖多种产品所需的通道。未被当前方案使用的设备离线不影响该方案。现场只保留一种当前映射，不管理多套工位布局。

## 1. 产品方案格式边界

v3 配置文件使用严格 JSON，必须满足：

- 文件编码为 UTF-8，不得包含字节顺序标记；
- 顶层值必须是 Object；
- `format_version` 只接受 JSON 整数 `3`。字段缺失、类型错误或版本不符时，读取在 Decode 阶段失败；
- Object 中不得出现重复字段；
- 除算子 `parameters` 中由 ParameterSchema 解释的字段外，各结构不得出现未声明字段；
- 读取不得依赖 Object 字段顺序；
- 配置不得包含注释、尾随逗号、`NaN`、正无穷或负无穷；
- JSON 字符串按 Unicode 标量值解释，不执行裁剪、大小写折叠或 Unicode 规范化。

`format_version` 是磁盘格式版本；`revision` 是方案内容修订号。二者不得互相替代，也不得联动递增。

## 2. 顶层结构

一个产品对应一份方案。所有字段均为必填。`revision` 使用无小数部分、无指数部分的非负 JSON 整数，必须能精确表示为 `u64`，领域有效范围从 `1` 开始。

示例：两端各有独立的颜色检测阶段，两路均完成后，任一标记匹配即可通过。

```json
{
  "format_version": 3,
  "scheme_id": "marked_part",
  "revision": 1,
  "name": "端部标记检查",
  "channels": [
    {
      "channel_id": "left",
      "display_name": "左端",
      "stages": [{
        "stage_id": "left_mark",
        "display_name": "标记",
        "operator_id": "color_mean_match",
        "enabled": true,
        "parameters": {
          "roi": { "x": 0.1, "y": 0.2, "width": 0.3, "height": 0.4 },
          "target": { "h_deg": 120.0, "s": 0.5, "v": 0.5 },
          "tolerance": { "h_deg": 10.0, "s": 0.1, "v": 0.1 }
        }
      }]
    },
    {
      "channel_id": "right",
      "display_name": "右端",
      "stages": [{
        "stage_id": "right_mark",
        "display_name": "标记",
        "operator_id": "color_mean_match",
        "enabled": true,
        "parameters": {
          "roi": { "x": 0.6, "y": 0.2, "width": 0.3, "height": 0.4 },
          "target": { "h_deg": 125.0, "s": 0.5, "v": 0.5 },
          "tolerance": { "h_deg": 10.0, "s": 0.1, "v": 0.1 }
        }
      }]
    }
  ],
  "decision_rule": {
    "kind": "expression",
    "expression": {
      "kind": "or",
      "operands": [
        { "kind": "stage_output_ref", "stage_id": "left_mark", "field_id": "matched" },
        { "kind": "stage_output_ref", "stage_id": "right_mark", "field_id": "matched" }
      ]
    }
  }
}
```

`channels` 是非空数组。读取和保存保持通道顺序及各通道内的 `stages` 顺序。

通道和阶段均以 `display_name` 展示，名称可以重复。阶段身份由整份方案内唯一的 `stage_id` 确定。命名约束、错误位置和引用范围见[配置、方案与算子规约](./SchemeAndOperators.md#1-配置模型与术语)。

## 3. 参数值表示

`parameters` 保留 JSON 的 Bool、Number、String、Object、Array 和 Null 结构，随后由对应算子的 ParameterSchema 解释和校验。外围 JSON 解码不得根据 `operator_id` 修改、补全或丢弃参数值。

参数数值使用以下类型规则：

- 没有小数部分和指数部分的 JSON Number 是整数值；
- 带小数部分或指数部分的 JSON Number 是浮点值；
- Int64 参数只接受能够精确表示为 `i64` 的整数值；
- Float64 参数只接受能够表示为有限 `f64` 的浮点值；
- 整数值与浮点值之间不得隐式转换；Float64 的整数数值必须写为 `0.0`、`1.0` 或其他带小数部分或指数部分的形式；
- 当前 ParameterSchema 不接受 Null；参数中出现 Null 时，JSON 解码仍然成功，后续参数校验返回 `ConfigInvalid`。

Object 未声明字段、缺失字段、值类型错误、数值范围错误及跨字段关系错误均由算子参数契约分类为 `ConfigInvalid`，不得在外围 JSON 解码阶段改写为 `ConfigLoadFailed`。

## 4. StageOutputReference 表示

ParameterSchema 声明为 StageOutputReference 的参数值必须使用以下精确结构：

```json
{
  "stage_id": "source_stage",
  "field_id": "output_field"
}
```

该 Object 只允许 `stage_id` 和 `field_id` 两个必填字段。它不携带 `kind`；所在参数位置的 ParameterSchema 已确定其类型。`stage_id` 标识被引用的阶段，`field_id` 标识该阶段 StageOutput 的公开顶层字段。目标阶段、字段、执行顺序、启用状态、StageOutput 类型和字段类型由完整配置校验检查。

普通 Object 参数即使具有同名字段，也只按其所在位置的 ParameterSchema 解释，不得由字段名称推断为 StageOutputReference。

## 5. DecisionRule 表示

DecisionRule 使用带 `kind` 字段的封闭 Object 表示。读取器不得根据其他字段组合猜测变体。

### 5.1 AlwaysPass

```json
{
  "kind": "always_pass"
}
```

### 5.2 AlwaysFail

```json
{
  "kind": "always_fail"
}
```

### 5.3 Expression

```json
{
  "kind": "expression",
  "expression": {
    "kind": "literal",
    "type": "bool",
    "value": true
  }
}
```

`always_pass` 和 `always_fail` 只允许 `kind` 字段；`expression` 只允许 `kind` 和 `expression` 字段。

## 6. Expression AST 表示

Expression 的每个节点均使用带 `kind` 字段的封闭 Object 表示。字段名称、节点种类和操作符名称区分大小写，并固定使用本文规定的小写 snake_case 值。

### 6.1 Literal

字面量必须显式声明类型：

```json
{ "kind": "literal", "type": "bool", "value": true }
```

```json
{ "kind": "literal", "type": "int64", "value": 42 }
```

```json
{ "kind": "literal", "type": "float64", "value": 42.0 }
```

```json
{ "kind": "literal", "type": "string", "value": "ok" }
```

允许的 `type` 只有 `bool`、`int64`、`float64` 和 `string`。`value` 的 JSON 类型和数值词法必须与声明类型一致：Int64 使用整数词法，Float64 使用带小数部分或指数部分的浮点词法。显式类型不得省略，也不得执行隐式类型转换。

### 6.2 StageOutputRef

```json
{
  "kind": "stage_output_ref",
  "stage_id": "color_check",
  "field_id": "matched"
}
```

### 6.3 Not

```json
{
  "kind": "not",
  "operand": {
    "kind": "literal",
    "type": "bool",
    "value": false
  }
}
```

### 6.4 And 与 Or

```json
{
  "kind": "and",
  "operands": [
    { "kind": "literal", "type": "bool", "value": true },
    { "kind": "literal", "type": "bool", "value": false }
  ]
}
```

```json
{
  "kind": "or",
  "operands": [
    { "kind": "literal", "type": "bool", "value": true },
    { "kind": "literal", "type": "bool", "value": false }
  ]
}
```

`operands` 的配置顺序就是求值顺序，读取器和保存器不得重排。

### 6.5 Compare

```json
{
  "kind": "compare",
  "operator": "eq",
  "left": {
    "kind": "stage_output_ref",
    "stage_id": "color_check",
    "field_id": "matched"
  },
  "right": {
    "kind": "literal",
    "type": "bool",
    "value": true
  }
}
```

`operator` 只允许：

```text
eq | ne | lt | le | gt | ge
```

节点字段集合固定如下：

| `kind` | 必填字段 | 允许字段 |
| --- | --- | --- |
| `literal` | `kind`、`type`、`value` | 同必填字段 |
| `stage_output_ref` | `kind`、`stage_id`、`field_id` | 同必填字段 |
| `not` | `kind`、`operand` | 同必填字段 |
| `and` | `kind`、`operands` | 同必填字段 |
| `or` | `kind`、`operands` | 同必填字段 |
| `compare` | `kind`、`operator`、`left`、`right` | 同必填字段 |

节点深度、节点总数、And/Or 操作数数量、字面量长度、静态类型和引用有效性属于完整配置校验，不属于 JSON 外围结构解码。

## 7. 读取和错误边界

Scheme Manager 按以下阶段读取配置：

```text
Open
  → Read
  → Decode UTF-8 and JSON
  → Materialize InspectionSchemeConfig
  → Validate InspectionSchemeConfig
```

`ConfigLoadFailed.phase` 是封闭枚举：

```text
ConfigLoadPhase
├── Open
├── Read
└── Decode
```

`ConfigLoadPhase` 的变体名称和语义是稳定接口。

错误分类如下：

| 情况 | 结果 |
| --- | --- |
| 文件打开失败 | `ConfigLoadFailed(..., Open, ...)` |
| 文件读取失败 | `ConfigLoadFailed(..., Read, ...)` |
| UTF-8 无效、存在 BOM 或 JSON 语法无效 | `ConfigLoadFailed(..., Decode, ...)` |
| 重复字段、外围未知字段、外围必填字段缺失或类型错误 | `ConfigLoadFailed(..., Decode, ...)` |
| `format_version` 缺失、非 JSON 整数或不是 `3` | `ConfigLoadFailed(..., Decode, ...)` |
| 未知 DecisionRule、Expression 节点或比较操作符 | `ConfigLoadFailed(..., Decode, ...)` |
| `revision` 或显式字面量数值无法表示为声明的基础数值类型 | `ConfigLoadFailed(..., Decode, ...)` |
| SchemeId、StageId 或 OperatorId 词法无效 | `ConfigInvalid` |
| `revision = 0`、名称无效或 StageId 重复 | `ConfigInvalid` |
| OperatorId 未注册 | `ConfigInvalid` |
| 参数不符合对应 ParameterSchema 或参数校验规则 | `ConfigInvalid` |
| Expression 结构上限、操作数数量、字面量约束或静态类型无效 | `ConfigInvalid` |
| 阶段引用或判定字段引用无效 | `ConfigInvalid` |

分类原则为：无法按本文封闭表示形成完整的内存 `InspectionSchemeConfig` 时返回 `ConfigLoadFailed`；已经形成完整内存配置但违反标识、领域、算子、表达式或跨字段约束时返回 `ConfigInvalid`。

磁盘配置产生的每个 `ConfigInvalid` 必须携带[配置、方案与算子规约](./SchemeAndOperators.md#13-字段级校验)定义的 `ConfigLocation`；GUI 不得使用 JSON 行列号或诊断字符串代替结构化位置。

`diagnostic` 可以包含底层 I/O 原因、JSON 行列或结构位置，但不得作为程序分支依据。读取失败不得发布部分配置，也不得以默认值补全缺失内容。

## 8. 保存格式

保存失败阶段使用封闭枚举：

```text
ConfigSavePhase
├── Serialize
├── WriteTemporaryFile
└── ReplaceOriginal
```

`Serialize` 表示无法按本文格式生成完整待写入字节；`WriteTemporaryFile` 包括临时文件创建、打开、写入和关闭失败；`ReplaceOriginal` 表示临时文件无法原子替换原文件。`ConfigSavePhase` 的变体名称和语义是稳定接口。保存失败必须返回 `ConfigSaveFailed(config_path, phase: ConfigSavePhase, diagnostic)`，且不得改变原文件或内存草稿已经提交的 `revision` 和 `draft_version`。

保存器必须只序列化已经通过完整配置校验并按保存用例取得新 `revision` 的配置。v3 输出必须满足：

- 写出 `format_version = 3`；
- 顶层字段依次为 `format_version`、`scheme_id`、`revision`、`name`、`channels`、`decision_rule`；
- 每个通道依次写出 `channel_id`、`display_name`、`stages`；
- Stage 字段依次为 `stage_id`、`display_name`、`operator_id`、`enabled`、`parameters`；
- DecisionRule 和 Expression 节点以本规约各示例及字段表的顺序写出字段；
- 参数 Object 按对应 ParameterSchema 的字段声明顺序写出，数组保持配置顺序；
- 使用两个空格缩进、LF 换行和一个末尾换行；
- 除 JSON 必须转义的字符外，Unicode 字符直接以 UTF-8 写出；
- Int64 和 `revision` 使用十进制整数词法；
- Float64 使用能够往返恢复同一有限 `f64` 值的最短十进制表示，并且必须包含小数部分或指数部分；整数数值至少写出 `.0`。

固定输出形式用于保证保存结果稳定且便于审查；读取器仍不得依赖 Object 字段顺序或空白形式。临时文件写入和原子替换语义由保存配置草稿用例规定。

## 9. 格式演进

当前格式演进遵循：

- 当前读取器只接受 JSON 整数 `format_version = 3`；
- 其他格式版本返回 `ConfigLoadFailed(..., Decode, ...)`，不得尝试猜测解析；
- 当前格式不保留未知字段；
- 改变字段名称、字段类型、嵌套结构、DecisionRule 表示、Expression AST 表示、StageOutputReference 表示或数值编码时，必须使用新的 `format_version`；
- 保存器只写出当前实现支持的唯一格式版本；
- 算子参数模式的业务演进由算子身份和算子规约管理，不得通过改变同一 `format_version` 的外围 JSON 解释绕过算子兼容性要求。

## 10. v3 格式不变量

1. 一份配置文件只表示一份 InspectionSchemeConfig。
2. `format_version` 与方案 `revision` 相互独立。
3. DecisionRule、Expression 和 StageOutputReference 均具有唯一、封闭的 JSON 表示。
4. Int64 和 Float64 在磁盘上可区分，且不执行隐式数值转换。
5. 外围结构解码失败与完整配置校验失败分别归入 `ConfigLoadFailed` 和 `ConfigInvalid`。
6. 保存器不得补默认值、重排阶段或表达式操作数，读取器不得接受未声明的外围扩展。
7. v3 不保留未知格式版本或未知字段。


## 11. 轮廓模板参数编码

`shape_template_match` 的模板是 `parameters.template` 内的七字段 Object；字段顺序、版本 1、u16/u32 little-endian、标准填充 Base64、CRC 覆盖和 32768/43692/43884 字节上限以[轮廓模板匹配算子规约](../Operators/ShapeTemplateMatch.md#2-模板逻辑值与单文件编码)为准。外围 JSON 解码不得按 OperatorId 解释其内容：只有无法形成 ParameterValue 的 JSON/外围错误属于 `ConfigLoadFailed(Decode)`；模板类型、版本、长度、Base64、CRC、点顺序、坐标或退化错误均由参数校验返回 `ConfigInvalid`。解码必须先做文本与计数界限检查、后分配，且 CRC 检查先于点语义检查。
