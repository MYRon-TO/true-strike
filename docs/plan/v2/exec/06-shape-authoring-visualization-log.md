# 阶段 6 执行日志：轮廓提取、编辑与结果展示

## 基线

- 分支：`v2`
- 阶段起点：`24baa0fca65fb9e29be07b0fe70c914471a91787`
- 执行计划：`docs/plan/v2/exec/06-shape-authoring-visualization.md`
- 用户批准决策：ExistingStage 采用 1A；边缘密度采用 2A；GUI 必须显示具体提取失败原因。

## 当前状态

| WU | 状态 | 提交 | 说明 |
| --- | --- | --- | --- |
| 基线 | 通过 | — | WU0 后完整基线全绿 |
| WU0 | 完成 | `c562b54` | stop signal 先于 Stopping 投影发布；目标测试连续 50 次通过 |
| WU1 | 完成 | `2019765` | 正式规约完成；一次聚焦返工修正 SearchRegion 和候选 bounds 坐标 |
| WU2 | 完成 | `b45186b` | 公共图元纯值、类型化 descriptor、注册表和运行期验证完成 |
| WU3 | 完成 | `c610898` | 提取摘要及最佳/缺失点生产数据完成，算法结果不变 |
| WU4 | 完成 | `98a17fe` | 生产参数 authoring seam 与纯 GUI shape form 完成 |
| WU5 | 完成 | `d859cac` | 可靠提取边界、固定 Frame、结构化失败和完成复核已通过 |
| WU6 | 完成 | `f06fdcb` | 四类 shape 图元、Core 稳定合并和有序 stage_outputs 已通过 |
| WU7 | 完成 | `9f1183b` | Presentation 固定 Plan 阶段身份及隔离/释放语义已通过 |
| WU8 | 完成 | `6078efa` | GUI 轮廓 authoring 本地状态机、世代失效、边界清理和颜色互斥已通过 |
| WU9 | 完成 | `3e72f2c`, `39825a1` | 自动化及 GUI 功能逻辑复测通过 |
| WU10 | 完成 | `7ff0939`, `39825a1` | 自动化及 GUI 功能逻辑复测通过 |
| WU11 | 完成 | `f357ba9` | 真实 shape 提取到保存重载闭环及生产结果回归通过 |
| WU12 | 完成 | `47cefd93` | 全量门禁复跑通过；最终 Reviewer PASS，无阻塞发现 |

## 基线验证记录

### 2026-08-28

执行：

```bash
git status --short --branch
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release --example shape_qualification -- --check-reports
```

结果：

- `cargo fmt --check`：通过；
- `cargo clippy --all-targets --all-features -- -D warnings`：通过；
- `cargo test --all-targets --all-features`：失败，409 通过、1 失败；
- 失败测试：`camera::actor::tests::failures::close_failure_never_publishes_stopped_or_completes_stop`；
- 初次失败路径为测试脚本先耗尽并触发 `ScriptExhausted`，随后测试在接收 stop 响应时得到 `RecvError`；
- 目标测试连续重跑三次，前两次通过，第三次以相同 `ScriptExhausted`/`RecvError` 路径失败，确认是可复现的非确定性基线缺陷；
- `cargo run --release --example shape_qualification -- --check-reports`：通过；`qualification_images_read=false`、`qualification_executed=false`。

按执行计划第 5 节停止进入 WU1。用户随后批准选项 A：先执行前置 WU0，修复并重新通过完整基线。

### WU0 修复后

- 变更：`src/camera/actor.rs` 在 Capturing → Stopping 路径先以 Release 写入 stop signal，再发布 `Stopping`；
- 目标测试连续 50 次：通过；
- `cargo fmt --check`：通过；
- `cargo clippy --all-targets --all-features -- -D warnings`：通过；
- `cargo test --all-targets --all-features`：通过，410 个库测试及全部集成/示例目标通过；
- `cargo run --release --example shape_qualification -- --check-reports`：通过，未读取图像、未执行 qualification；
- 监督者额外重跑目标测试及 `git diff --check`：通过；
- 无测试代码、公共协议、Fake Camera 语义或阶段 6 产品范围变化。

## WU 验收记录

### WU1：正式规约

- 更新 10 个计划内正式文档；
- 固定 ExtractShapeTemplate、ExistingStage 1A、密度 2A、候选所有权、结构化失败和 GUI 明确中文原因；
- 固定 ordered stage_outputs、固定 Plan 身份、四类可视化 semantic 和颜色 None 规则；
- 监督初审发现 SearchRegion 坐标误写为 ROI-local，并发现 template_bounds 坐标含糊；
- 聚焦返工后，四类 inspection 图元统一为 `frame_pixel_top_left_v1`；候选使用独立 ROI-local 闭区间 `ShapeTemplateBounds`；
- `git diff --check` 和目标术语/坐标检索通过；未修改代码，未运行运行期测试。

### WU2：公共结果和可视化模型

- 新增 OrderedStageOutput 类型，但按批准的分阶段边界暂不加入 InspectionCoreOutput，留待 WU6 原子接入；
- 新增 FiniteF64 Frame 像素点、矩形、点集、四类 semantic、geometry、坐标系和 Visualization::Primitives；
- 点集全局上限 8192，矩形和点构造校验固定 Frame 边界；
- VisualizationDescriptor 从自由字符串改为类型化字段，注册表校验 semantic 唯一性、稳定顺序、geometry 配对和上限；
- 新增通用运行期契约断言，校验 None/Primitives、StageId、数量、顺序、geometry 和 Frame；
- Worker 全量测试、Clippy、格式及 diff 检查通过；监督者重跑 WU2 目标测试、格式和 diff 检查通过。

### WU3：shape 生产提取和图元数据

- ExtractionOutcome 成功值改为自包含 ShapeExtraction，持有模板、ROI-local 闭区间 bounds、edge_count 和精确 density；
- MatchResult 新增有界 signed ROI-local 最佳变换点和缺失点；
- coverage 与缺失点共享同一距离和 COVERAGE_DISTANCE 分类，ROI 外点保持最大距离并归为缺失；
- 少于最小待测边缘路径保持零变换、coverage=0、missing=1，全部模板点归为缺失；
- 输出构造前沿用既有取消检查，取消不发布部分向量；
- 两个最大点向量最多新增 131,072 bytes 点存储，未改变正式硬上限；
- Worker 全量测试、Clippy、格式、报告检查通过且未执行 qualification；监督者重跑 shape 目标测试、格式和 diff 检查通过。

### WU4：轮廓参数 authoring 和纯表单

- 新增 shape_template_match authoring 模块，按正式十字段顺序构造完整参数并调用生产 template codec 和正式 validator；
- 普通编辑保留解码模板；ExistingStage 重提取只替换 ROI、阈值和模板并保持六项 search/tolerance；
- 新增 ShapeTemplateMatchForm、ShapePreprocessingForm、字段级错误和只读模板摘要；
- 默认值直接复用生产 RECOMMENDED 常量，表单拒绝空白、非有限、非整数、越界、阈值顺序和非法 ROI；
- 表单不包含 Base64、CRC 或 point_data 文本，不构造 StageConfig、mutation 或 GUI 消息；
- Worker 全量测试、Clippy、格式和 diff 检查通过；监督者重跑 WU4 目标测试、格式和 diff 检查通过。

### WU5：轮廓提取消息、客户端和 App Controller 边界

- 新增 NewStage/ExistingStage 类型化提取来源、可靠客户端命令、自包含候选和封闭结构化响应；
- 初始守卫固定为 lifecycle、EditMode、draft version、来源、逻辑 ROI、阈值、最新 Frame，ExistingStage 先校验 StageId 和 OperatorId；
- 逻辑 ROI/阈值校验复用生产 shape preprocessing seam，提取在 `spawn_blocking` 中执行并固定一个 `Arc<Frame>`；
- 完成阶段复核 lifecycle、mode session、draft version 及 ExistingStage 身份/算子，拒绝路径释放结果资源且不修改草稿、版本、文件或 Presentation；
- 全部 ExtractionError 映射到正式封闭响应；不可取消调用返回 Cancelled 或阻塞任务 panic/Join failure 均为内部致命错误；
- 阻塞期间继续处理 camera/inspection 投影和 InspectionEvent，后续命令保持 FIFO；Idle 在可靠提取响应前发布；
- 新增 8 个确定性 shape extraction Actor 测试，并扩充 shutdown 拒绝覆盖；固定 Frame、候选所有权、错误顺序、完成复核、FIFO 和资源释放均通过；
- `cargo test --all-targets --all-features`：429 个库测试及全部集成/示例目标通过；Clippy、格式、diff 和报告检查通过；报告检查确认 `qualification_images_read=false`、`qualification_executed=false`。

### WU6：shape 图元、Core 稳定合并和有序 StageOutput

- shape descriptor 按正式顺序声明 SearchRegion、ExpectedTemplate、BestMatch、MissingTemplate；颜色 descriptor 和运行结果继续为空；
- shape 适配器复用生产 ROI 栅格边界及 WU3 最佳/缺失点，构造固定 Frame 坐标图元；Frame 外变换点只从可绘制集合移除，不裁剪、不重算分类；
- Core 对每阶段调用输出与图元契约断言，按 Plan 阶段顺序和算子贡献顺序稳定合并；全空贡献保持 `Visualization::None`；
- `InspectionCoreOutput` 新增完整有序 `stage_outputs`；DecisionRule 继续读取同一累计输出，只有最终取消检查通过后才一次提交结果；
- 失败和取消仅返回封闭终态，不发布部分 stage_outputs 或图元；
- 测试覆盖精确图元 geometry/坐标/点顺序、普通不匹配、多 shape、颜色/shape 混合顺序、七类 Core 图元契约 panic、所有取消边界和逐字段逐点确定性；
- `cargo test --all-targets --all-features`：431 个库测试及全部集成/示例目标通过；格式、Clippy、diff 和报告检查通过；qualification 未执行。

### WU7：固定 Plan 阶段身份进入 Presentation

- 新增不可变 `PresentationStageIdentity`，Presentation 按固定 Plan 顺序自包含 StageId 和 display_name；重复名称允许，关联仍使用唯一 StageId；
- Inspection Actor 只从 RunningContext 固定 Plan 的 executable stages 构造身份，Completed 和 Failed 使用同一生产 helper；
- 检查接受后的编辑草稿名称修改、生产配置文件改写/删除和 Latest Frame 更新均不改变 Presentation 身份或固定 Frame；
- Cancelling 丢弃迟到 Completed/Failed/Cancelled 载荷并释放固定 Frame/Plan；Timeout 只发送 InspectionTimedOut，不构造 Presentation；
- App Controller 继续按 mode session 过滤过期/外部事件，旧身份和旧 Frame 不会恢复或覆盖当前 Presentation；
- `cargo test --all-targets --all-features`：433 个库测试及全部集成/示例目标通过；格式、Clippy、diff 和报告检查通过；qualification 未执行。

### WU8：GUI 轮廓 authoring 本地状态

- 新增 `ShapeAuthoringState`，覆盖 ROI 选择、提取、候选预览、插入应用和替换应用六类状态；
- 状态绑定编辑会话、草稿版本、提取来源和请求世代，迟到或重复响应不会恢复已失效候选；
- 刷新按会话、版本、阶段、算子和预览尺寸清理失效流程，Latest Frame 更新不替换候选固定 Frame；
- ReturnHome、关机和退出路径释放候选；shape 与 color authoring 保持互斥；
- Insert 仅在可靠响应和目标版本快照均观察完成后选择新 StageId；失败不重试；
- Worker 与监督者目标测试、格式、Clippy 和 diff 检查通过；WU9 视图与消息接线尚未实施。

### WU9：轮廓 authoring GUI

- 新增与 ExistingStage 重提取接入类型化提取命令；ROI 拖拽只更新 GUI 本地表单，不提前修改草稿；
- 候选预览固定使用 `source_frame`，绘制 search ROI、候选边缘和模板边界，并展示边缘数量、密度及“尚未应用”；
- 所有结构化提取失败映射为不同的明确中文原因；模板只显示尺寸与点数摘要，不暴露编码；
- NewStage 确认只构造一个完整 `InsertStage`；ExistingStage 与普通编辑各只构造一个 `ReplaceStageParameters`；
- ExistingStage 重提取保持名称、StageId、enabled 和六项匹配值；普通编辑保留模板；
- 两轮审查发现并修复 GUI 接线测试缺失、Existing ROI 重框不可达、候选与 ROI/阈值不一致以及新增表单被错误锁定；第二轮修复由用户明确批准；
- `cargo test gui::update_tests` 实际执行 13 个测试，另有 shape authoring、form 和 edit workflow 测试通过；格式、Clippy 和 diff 检查通过；
- 自动化验收完成，等待用户 GUI 手工测试门禁 A。

### WU10：结果详情和固定 Frame 图元

- 结果详情严格按 Presentation 固定阶段身份显示 `display_name (StageId)`，缺失身份视为内部契约破坏；
- 有序 StageOutput 展示 matched、score、平移、旋转、覆盖率和缺失率，六项数值使用结果携带的单位；
- 结果 renderer 只使用 Presentation 固定 Frame，将 Frame 像素坐标映射到 letterbox 展示区域，不重算算法语义；
- 四类 semantic 使用稳定顺序、颜色、点大小和层级；多阶段按 Core 输出顺序绘制；
- None、空图元和 Failed 提供明确缺省状态，Failed 不产生图元绘制输入；实时预览不绑定检查图元；
- 审查发现并修复 GUI 测试覆盖不足和 shape 阶段误显示 HSV“数据不完整”的问题；
- 有效测试过滤器实际执行 result_views 3 项、preview_geometry 5 项、roi 2 项、gui::tests 18 项；生产和编辑工作流、格式、Clippy、diff 检查通过；
- 自动化验收完成，等待用户 GUI 手工测试门禁 B。

### WU9/WU10 GUI 手工反馈修正

- 左侧 Idle 只显示 NewStage 入口；开始后初始化推荐默认值并进入新增表单；
- ExistingStage 参数、重新框选、重新提取、候选确认和取消全部位于右侧当前阶段面板；
- shape ROI 复用 `RoiSelection`、拖拽几何和实时预览 temporary overlay；拖拽中及松开后持续显示，确认前零 mutation；
- NewStage 与 ExistingStage 本地 ROI 使用显式来源身份；同版本刷新保留，版本、会话、模式、预览尺寸或选择失效时清理；
- Extracting 提供本地取消，迟到候选按世代丢弃；Applying 不允许取消；
- shape 阶段不再显示“不支持参数编辑”，Existing 重提取和普通更新只在 Idle 可用；
- `cargo test gui::update_tests` 实际执行 16 项；shape authoring、roi、gui::tests、编辑/生产工作流、格式、Clippy 和 diff 检查通过；
- 自动化和独立只读审查无阻塞发现，等待用户复测门禁 A/B。

### WU11：端到端闭环与异常回归

- 新增 tests 层真实 shape 闭环：合成 Frame 通过 App Client 和生产提取引擎生成候选，不使用提取 stub；
- 同一流程完成一个 InsertStage、一次六项参数替换、测试检查、固定 Presentation/StageOutput/六项测量/四类图元、保存和严格解码；
- ReturnHome 后重新进入 EditMode，模板和修改后的匹配参数保持；
- production workflow 增强固定 Frame/metadata、scheme identity、阶段名称、StageOutput、测量和颜色空图元断言；
- 首轮审查发现真实 shape E2E 缺口，聚焦返工后新增 `real_shape_extraction_insert_edit_test_save_and_reload_is_one_closed_loop` 并通过；
- WU11 指定的编辑、生产、Core、关机、App Controller、Inspection Actor/Worker 和 GUI 回归全部通过；格式、Clippy 和 diff 检查通过。

### WU12：阶段收尾准备、清单核对和全量门禁

- 对照阶段文件逐项核对消息、提取、候选、GUI 状态、参数编辑、Visualization、Presentation、结果 GUI、测试与资源；已有 WU1–WU11 提交、自动化测试和用户回传支持的实现项已勾选。
- 检索审计确认：GUI 仅持有/展示预处理值并调用正式 authoring/shape 类型，不含预处理算法、模板构造/codec、旋转量化或缺失判定副本；App Controller 的 shape 图像提取调用位于 `tokio::task::spawn_blocking`，Inspection Core 仍由 Inspection Worker 调用。
- 候选类型只存在于 App Controller 消息/响应和 GUI 本地 authoring 状态；没有进入草稿快照、Inspection Presentation 或配置模型。新增确认仅构造一个 `InsertStage`，重提取确认仅构造一个 `ReplaceStageParameters`。
- Presentation 阶段身份由 Inspection Actor 的固定 `RunningContext.plan` 构造；Presentation 自包含固定 Frame，GUI 只绘制其配对图元。
- 非目标检索及 diff 核对未发现自动容差、外部模板文件、通用 Schema 表单、实时算法结果、尺度/透视/GPU 或通用图形编辑器等阶段 7/范围外能力。
- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `cargo test --all-targets --all-features`：通过，共 512 个测试通过，0 失败、0 ignored。
- `cargo run --release --example shape_qualification -- --check-reports`：通过；`qualification_images_read=false`、`qualification_executed=false`，只检查既有报告，未运行 qualification 执行入口。
- `git diff --check`：通过。
- 监督者在最终 Reviewer 后复跑完整门禁：格式、Clippy、512 项全量测试、报告检查和 diff 检查均通过；`qualification_images_read=false`、`qualification_executed=false`。
- WU12 完成，等待本次收尾文档提交。

### 最终 Reviewer

- 独立只读 Reviewer 检查阶段起点 `24baa0f` 至 WU11 提交 `f357ba9` 及 WU12 文档 diff；
- 结论：`PASS`，无 blocker 或 major，允许 WU12 标记完成并提交收尾文档；
- Reviewer 确认正式规约、1A/2A、结构化失败、单 mutation、生产算法复用、blocking 边界、固定 Plan/Frame、四类图元、稳定合并、取消/资源/乱序边界、真实 E2E 和非目标约束一致；
- 两项可选 minor：缺少 shape 专用的“重提取后未保存离开”E2E，以及 production workflow 未直接使用 shape 配置；现有通用离开流程、真实 shape edit E2E 和 Core/Actor 生产链路已提供覆盖，不阻塞本阶段；
- 用户批准遗留“GUI 展示逻辑不佳”保持后续处理，不影响功能逻辑门禁。
## 批准偏差

- 用户批准新增 WU0，只调整 Camera Actor Capturing → Stopping 路径中 stop signal 与投影的先后顺序，不扩展阶段 6 产品范围。
- 用户批准 WU9 第二次聚焦修复，仅修正新增表单可编辑性和真实 GUI 消息派发测试。
- 用户在 WU9/WU10 首轮手工测试后批准 1A、2A：新增入口保留左侧；已有轮廓阶段 authoring 移至右侧；ROI 交互与颜色选择框一致并复用其拖拽/临时预览逻辑。

## 用户 GUI 手工测试

- 门禁 A：通过；用户确认功能逻辑校验通过。
- 门禁 B：通过；用户确认功能逻辑校验通过。

## 遗留问题

- GUI 展示逻辑不佳，按用户要求留待后续修复。
