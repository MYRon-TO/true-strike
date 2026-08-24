# 阶段 1：规约、配置与阶段模型基础

## 1. 阶段目标

建立 v2 的稳定配置和阶段模型，使程序只接受 `format_version = 2`，并为每个阶段增加独立的 `display_name`。本阶段先完成领域、编解码、校验、草稿修改和快照闭环，不实现颜色提取或轮廓算子。

## 2. 前置条件

- v1.5 实现和现有自动化测试可运行；
- [v2 范围](../../core/Scope/v2.md)已经确认；
- v1 配置无需兼容或迁移；
- `stage_id` 继续作为引用和执行身份。

## 3. 规约工作

- [ ] 新增 v2 配置文件格式规约，固定顶层结构、StageConfigV2、数值表示、字段顺序和错误边界；
- [ ] 明确读取器只接受 JSON 整数 `2`，其他版本统一在 Decode 阶段失败；
- [ ] 更新配置、方案与算子规约，为 StageConfig 增加 `display_name`；
- [ ] 定义 `display_name` 的长度、字符和非空约束，以及稳定错误码和 ConfigLocation；
- [ ] 在 DraftMutation 中增加 `SetStageDisplayName`；
- [ ] 更新消息、用例、状态投影、资源和系统不变量中的完整草稿定义；
- [ ] 更新架构文档中的 StageConfig 和生产阶段展示值；
- [ ] 不修改历史 v1、v1.5 范围文件的版本事实。

正式规约必须先确定 `display_name` 的最大长度和错误码，代码不得自行选择临时值。

## 4. 配置与领域模型

### 4.1 StageConfig

- [ ] 在 `src/scheme/model.rs` 的 StageConfig 增加 `display_name`；
- [ ] 保证克隆、比较、草稿快照和 Plan 构建保留该值；
- [ ] Plan 必须保留每个可执行阶段的 `display_name`，用于构造与固定 Plan 一致的结果展示身份；执行和引用仍只按 StageId 裁决；
- [ ] 显示名称重复不得造成配置无效；
- [ ] 移动、启停、替换算子和修改参数不得隐式改变显示名称。

### 4.2 DraftMutation

- [ ] 增加 `SetStageDisplayName { stage_id, display_name }`；
- [ ] 字段级校验先定位阶段，再校验新名称；
- [ ] 成功时只改变指定阶段名称并递增一次 `draft_version`；
- [ ] 失败时不得改变草稿、版本或快照；
- [ ] 修改名称不得重写 DecisionRule 或任何 StageOutputReference。

### 4.3 错误位置

- [ ] 在 StageLocation 增加能够定位显示名称的稳定变体；
- [ ] 增加空名称、过长和非法字符错误码；
- [ ] GUI 行为不得依赖 diagnostic 文本；
- [ ] 重复显示名称不得产生错误。

## 5. 严格格式 v2

### 5.1 解码

- [ ] 将 codec 顶层格式改为 `format_version = 2`；
- [ ] StageWire 要求 `display_name` 必填；
- [ ] 拒绝缺失、重复和未知外围字段；
- [ ] 拒绝 `format_version = 1` 和其他版本，不尝试补名称或迁移；
- [ ] 解码只形成内存模型，领域约束继续由完整配置校验负责；
- [ ] 错误诊断明确指出只支持版本 2。

### 5.2 编码

- [ ] 编码器固定写出 `format_version = 2`；
- [ ] Stage 字段顺序包含 `stage_id`、`display_name`、`operator_id`、`enabled`、`parameters`；
- [ ] 保存前继续执行完整校验和 Plan 构建；
- [ ] 保持临时文件写入和原子替换语义；
- [ ] 不提供 v1 编码入口或格式参数开关。

### 5.3 测试资料

- [ ] 新建 v2 规范配置 fixture；
- [ ] 将运行期和 GUI 测试使用的配置 fixture 更新为 v2；
- [ ] 保留最少的 v1 fixture，只用于断言版本不匹配；
- [ ] 更新示例配置和文档示例；
- [ ] 不在测试辅助代码中偷偷接受缺失 `display_name`。

## 6. 快照与展示投影

- [ ] DraftConfigSnapshot 的完整 StageConfig 自动携带显示名称；
- [ ] ProductionStagePreview 增加显示名称，并继续只携带 GUI 所需只读值；
- [ ] 快照构造不得读取文件、Latest Frame Store 或可执行 Plan；
- [ ] GUI 持有旧快照不延长旧草稿的逻辑有效期；
- [ ] 阶段列表暂时可以只读显示新名称，本阶段不要求提供编辑控件；
- [ ] 修正生产阶段投影中只允许 `color_mean_match` 的硬断言，为后续多算子预留封闭的预览类型或可选 ROI 表示。

生产预览泛化不得暴露任意 ParameterValue 给视图临时解析，也不得把 OperatorDescriptor 的可执行部分放入快照。

## 7. 测试要求

### 7.1 编解码

- [ ] v2 规范文件解码、校验、编码后与规范输出一致；
- [ ] v1、未知版本、缺失版本和非整数版本均在 Decode 阶段失败；
- [ ] 缺失、重复和未知 `display_name` 字段按格式边界失败；
- [ ] 非法显示名称解码成功后由 ConfigInvalid 分类；
- [ ] v2 保存后重新加载保持显示名称和阶段顺序。

### 7.2 草稿修改

- [ ] 只修改显示名称；
- [ ] StageId 和全部引用保持不变；
- [ ] 目标阶段不存在时返回结构化错误；
- [ ] 无效名称不提交；
- [ ] 成功响应与快照乱序继续符合 `draft_version` 观察协议。

### 7.3 回归

- [ ] 进入编辑、进入生产、校验、测试和保存继续工作；
- [ ] 禁用、移动、删除和替换阶段不改变其他阶段名称；
- [ ] 空阶段方案仍可读写和执行；
- [ ] 既有取消、返回主页和关机测试通过。

## 8. 交付物

- v2 配置文件格式正式规约；
- 含 `display_name` 的领域模型、校验、错误位置和 DraftMutation；
- 严格 v2 codec 和 fixture；
- 完整编辑及生产快照投影；
- 编解码、草稿和应用用例回归测试。

## 9. 完成标准

- 应用只接受和保存 `format_version = 2`；
- 所有 StageConfig 均具有合法显示名称；
- 显示名称修改不会改变 StageId 或引用；
- App Controller 仍是草稿和版本的唯一提交者；
- 全部质量门禁通过。

## 10. 非目标

- 不提供 GUI 名称编辑控件；
- 不实现表达式引用下拉菜单；
- 不修改颜色算子语义；
- 不加入轮廓算子或模板字段；
- 不兼容、迁移或降级 v1 配置。

## 11. 主要参考

- `docs/core/Scope/v2.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/Messages.md`
- `src/scheme/model.rs`
- `src/scheme/codec.rs`
- `src/scheme/mutation.rs`
- `src/app_controller/snapshot.rs`
