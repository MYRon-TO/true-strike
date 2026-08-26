# 阶段 3：颜色鲁棒性与 HSV 提取

## 1. 阶段目标

修正 `color_mean_match` 对黑色、白色和灰色目标的 Hue 判定，并完成从当前阶段 ROI 提取目标 HSV、预览候选和确认提交的编辑闭环。容差只提供推荐初始值，不自动计算。

## 2. 前置条件

- 阶段 1 的格式 v2 和阶段模型稳定；
- 阶段 2 的名称展示、编辑目录和草稿协调稳定；
- Latest Frame Store、ROI 几何和颜色算子现有算法可用；
- 提取行为的命令、错误和候选所有权尚未实现，必须先写入正式规约。

## 3. 规约与公共颜色计算

### 3.1 Hue 忽略语义

- [x] 在颜色算子规约中固定 `BLACK_V_THRESHOLD` 和 `ACHROMATIC_S_THRESHOLD` 的数值；
- [x] 阈值必须基于代表性黑、白、灰和彩色样本确定并记录依据；
- [x] `ignore_h` 只按目标颜色计算；
- [x] 忽略 Hue 时仍计算并输出 `mean_h_deg` 和 `delta_h_deg`，只跳过 H 匹配条件；
- [x] S 和 V 始终参与匹配；
- [x] 阈值不加入用户参数，不改变容差表单结构；
- [x] 更新算子的确定性、输出语义和测试说明。

### 3.2 共享纯函数

从现有算子执行中提取可复用的纯颜色计算：

```text
measure_roi_color(frame, roi, cancellation?)
    -> RgbMean + HsvMean + pixel_count
```

- [x] ROI 栅格化规则只有一份实现；
- [x] RGB 累加顺序和 RGB→HSV 分支只有一份实现；
- [x] 正式算子和提取功能调用同一公共逻辑；
- [x] 公共逻辑不读取 AppState、Latest Frame Store、GUI 或配置文件；
- [x] 提取和检查对相同 Frame、ROI 必须得到完全相同的 HSV；
- [x] 检查执行继续使用既有取消检查点和资源上界。

## 4. 提取命令契约

为编辑辅助定义类型化命令和可靠响应。命名可由正式消息规约确定，但逻辑输入至少包含：

```text
ExtractColorTarget
├── expected_draft_version
└── stage_id
```

成功候选至少包含：

```text
ColorTargetCandidate
├── mode_session_id
├── source_draft_version
├── source_frame_id
├── source_frame: Shared<Frame>
├── stage_id
├── mean_r
├── mean_g
├── mean_b
├── target_h_deg
├── target_s
├── target_v
└── pixel_count
```

- [x] 只允许在 EditMode 处理；
- [x] 先检查模式，再检查 draft_version 和阶段；
- [x] 目标阶段必须是 `color_mean_match`；
- [x] 使用当前权威草稿中已经提交的 ROI；
- [x] 固定命令处理时 Latest Frame Store 的最新完整 Frame；
- [x] 无帧返回结构化 `NoFrame`；
- [x] 版本冲突、阶段不存在、算子不匹配和提取失败可明确区分；
- [x] 成功响应不修改草稿、`draft_version`、配置文件或 Presentation；
- [x] 提取不联系 Inspection Actor，也不生成 InspectionMetadata。

## 5. 执行边界

- [x] App Controller 负责校验模式、版本、阶段并固定 Frame 和 ROI；
- [x] 像素遍历通过独立阻塞执行环境完成，不在 Actor 处理线程直接运行；
- [x] v2 为简单性不新增长期持有状态的 Authoring Actor；
- [x] 计算完成后由 App Controller 重新确认命令所属生命周期和模式会话；
- [x] 命令保持既有前台命令串行语义，期间不处理后续应用命令；
- [x] 关机请求按现有命令顺序排队，不强行终止已开始且有界的颜色提取；
- [x] 阻塞任务 panic 视为内部实现错误，不转换为颜色不匹配。

若实测无法给出短且有界的执行时间，应停止并重新设计提取 Worker，不得把计算移回 GUI。

## 6. GUI 候选与确认

定义 GUI 本地状态：

```text
Idle
Extracting(stage_id, source_draft_version)
Candidate(ColorTargetCandidate)
Applying(candidate)
```

- [x] 当前阶段为颜色算子且有 Frame 时显示“提取目标颜色”；
- [x] 提取在途时禁止重复提取、ROI 修改和其他草稿修改；
- [x] 候选界面显示来源 ROI、RGB 均值、HSV 和 Frame 标识的次级信息；
- [x] 用户确认时以当前权威参数为基础，只替换 target；
- [x] ROI 和 tolerance 原样保留；
- [x] 确认使用一次 `ReplaceStageParameters`；
- [x] 应用候选时使用当前 `draft_version`，源版本已过期则拒绝并要求重新提取；
- [x] 用户取消只清除本地候选；
- [x] 修改成功后按既有响应和快照协议完成，并标记未保存；
- [x] 模式、阶段、Frame 来源会话或关机变化时清除候选。

推荐 tolerance 只用于新增颜色阶段的初始表单或明确的“恢复推荐值”操作，不由提取候选覆盖用户现有值。

## 7. GUI 文本与结果说明

- [x] 对无彩色目标显示“色相不参与匹配，仍比较饱和度和明度”；
- [x] 不把 `ignore_h` 展示为算子参数；
- [x] 提取候选明确标记“尚未应用”；
- [x] 应用后但未保存时继续使用既有未保存提示；
- [x] 无帧、版本过期、阶段已删除和阶段类型变化使用不同提示；
- [x] 不将提取候选加入最近一次检查结果。

## 8. 测试要求

### 8.1 颜色算法

- [x] 目标 V 等于、低于和高于黑色阈值；
- [x] 目标 S 等于、低于和高于无彩色阈值；
- [x] 忽略 Hue 时 H 差异超限但 S/V 合格仍匹配；
- [x] 忽略 Hue 时 S 或 V 超限仍不匹配；
- [x] 彩色目标继续使用圆周 Hue 最短距离；
- [x] 相同输入的算子执行和提取候选 HSV 完全一致；
- [x] 原有取消、栅格化和输出范围测试继续通过。

### 8.2 命令与资源

- [x] InvalidMode、DraftVersionConflict、StageNotFound、OperatorMismatch 和 NoFrame；
- [x] 命令固定 Frame 后的新帧不影响候选；
- [x] 候选不修改草稿和 Presentation；
- [x] 阻塞计算不在 GUI 或 App Controller Actor 线程执行；
- [x] 候选持有用于准确预览的固定 Frame 共享引用，并在取消、应用完成、模式变化或关机时释放。

### 8.3 GUI

- [x] 提取按钮只在适用状态启用；
- [x] 取消候选发送零个 ModifyDraft；
- [x] 确认候选发送一个 ReplaceStageParameters；
- [x] 只改变 target，ROI 和 tolerance 不变；
- [x] 候选过期不自动重试；
- [x] 模式切换和关机清理本地状态。

## 9. 交付物

- 更新后的颜色算子正式规约；
- 共享 ROI 颜色测量纯逻辑；
- 类型化颜色提取命令和候选响应；
- GUI 候选、确认和单修改提交闭环；
- 算法、命令、资源和 GUI 测试。

## 10. 完成标准

- 黑、白、灰目标按固定规则忽略 Hue，S/V 仍受控；
- 提取与正式检查使用完全一致的颜色算法；
- 提取不自动修改任何 tolerance；
- 候选只有确认后才进入草稿，保存后才进入文件；
- [ ] 全部质量门禁通过（最终全量测试存在用户选择 C 接受并推迟到下阶段处理的两项已知时序波动；第一轮最终 Reviewer 发现的生产 GUI P1 已按用户选择 B 修复并提交为 `9cf9e99`，第二轮最终 Reviewer 已确认修复完整、无新增 P0/P1，允许带已接受风险收尾）。

## 11. 非目标

- 不根据单帧或历史样本计算容差；
- 不采集多帧颜色统计；
- 不增加白平衡、颜色标定或图像增强；
- 不实现轮廓提取；
- 不新增长期运行的编辑 Actor。

## 12. 主要参考

- `docs/core/Scope/v2.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `src/scheme/operators/color_mean_match.rs`
- `src/app_controller/message.rs`
- `src/app_controller/actor.rs`
- `src/gui/form.rs`
- `src/gui/interaction.rs`
