# 项目文档

## 通用约定

### 术语

- **命令**：GUI 或应用运行环境向 App Controller 发出的操作请求；
- **申请**：App Controller 向 Actor 发出的、可能被业务状态拒绝的操作请求；
- **控制请求**：应用生命周期协调方要求组件停止或关闭的请求；
- **任务**：Actor 向 Worker 提交的工作；
- **输出**：Worker 返回 Actor 的任务终止结果；
- **事件**：Actor 向 App Controller 发送的异步领域事实；
- **投影**：组件发布的可替换最新状态。

### 规范用语

- **必须、不得**：规约要求遵守的约束。具体检查方式以实现和测试为准；
- **应当**：无特殊理由时必须遵守；
- **可以**：允许但不要求；
- **待定义**：仅为预留项，不构成有效约定。

### 资源与所有权术语

- **资源**：具有明确创建、持有、转移或共享以及释放边界的值、对象或外部能力；
- **持有**：组件对资源的生命周期负有释放责任，并可以在规约允许的范围内使用该资源；
- **唯一持有**：同一逻辑资源在同一时刻只有一个持有者；
- **共享持有**：多个持有者通过彼此独立的不可变共享引用使用同一对象；
- **临时持有**：资源只在一次命令、消息处理或同步调用期间存在，尚未进入已提交状态；
- **借用**：在限定调用或处理边界内临时访问资源，不取得释放责任，也不得使引用越过该边界；
- **转移**：释放责任从发送方移交给接收方；转移完成后，发送方不得再访问该值；
- **复制共享引用**：产生一个新的独立持有者，不转移或复制底层不可变对象；
- **释放引用**：当前持有者放弃自己的共享引用，不保证底层对象立即销毁；
- **销毁对象**：最后一个持有者释放后结束底层对象的物理存活期；
- **逻辑有效期**：资源可以作为当前领域状态或操作依据的期间；
- **物理存活期**：底层对象因仍被持有而实际存在的期间，可以长于逻辑有效期。

### 默认行为

除非文档另有说明：

- 未明确允许的状态转换均非法；
- 操作失败不改变状态或已提交资源；
- 系统不进行隐式重试；
- 状态和资源变化必须显式定义；
- 实现不得自行扩展未定义行为。

## 文档索引

- [用户使用指南（Typst）](./tutorial/user-guide.typ)：从双击启动开始，完成方案建立、测试保存与日常生产检查。

- [系统范围（v3）](./core/Scope/v3.md)：静止工件的多摄像头协同检查、采集要求和现场验证范围；
- [UX/UI 目标系统](./core/UXUI/README.md)：编辑、设备配对与生产工作空间的构成及入口；
  - [UX/UI 基本规约](./core/UXUI/BasicRules.md)：对象导航、面板调度、布局与设备配对的交互约束；
  - [编辑面板信息展示](./core/UXUI/PanelPresentation.md)：五个面板的信息层级、布局示例和跨面板反馈；
  - [视觉设计](./core/UXUI/VisualDesign.md)：工业状态语义、配色、信息分组、图像标注与现场复核；
- [workspace 职责](./workspace.md)：crate、公开边界、bootstrap、adapter 与 tools 隔离；
- [qualification 维护](./qualification/README.md)：Shape 样本、调优纪律和报告检查；
- [系统架构](./core/Architecture.md)：[设备采集与通道绑定](./core/Architecture.md#44-配对与绑定提交)、多通道工件检查、组件职责、状态所有权和执行边界；
- [行为规约](./core/Contract.md)：行为规约索引、基础约束和系统级不变量；
  - [用例与命令](./core/Contract/UseCases.md)：[设备预览和配对](./core/Contract/UseCases.md#11-选择通道和设备)、端到端用例、命令边界和错误顺序，包括颜色目标提取及 GUI 单次确认协议；
  - [状态机](./core/Contract/StateMachines.md)：应用生命周期、应用模式和 Actor 状态转换；
  - [消息规约](./core/Contract/Messages.md)：异步消息、请求响应、领域事件、投影、只读目录注入和组件控制消息；
  - [资源生命周期](./core/Contract/Resources.md)：运行期资源的创建、持有、共享、转移和释放边界，包括颜色候选固定 Frame；
  - [执行、并发与取消](./core/Contract/ExecutionAndCancellation.md)：执行边界、时间语义、协作式取消、颜色提取阻塞边界和竞争裁决；
  - [配置、方案与算子](./core/Contract/SchemeAndOperators.md)：方案构建边界、所有权和算子规约；
  - [配置文件格式](./core/Contract/ConfigFileFormat.md)：v3 产品方案的 JSON 表示、AST 与引用编码、读写错误边界和格式演进；
  - [判定表达式](./core/Contract/DecisionExpression.md)：判定表达式的封闭 AST、值类型、操作符、静态类型规则和结构限制；
  - [算子编辑目录与引用候选](./core/Contract/OperatorEditorCatalog.md)：只读目录、引用候选、局部类型过滤、本地表单和失效状态；
  - [算子描述符](./core/Contract/OperatorDescriptor.md)：具体算子的参数、输入输出、构建、执行、错误、取消、派生产物与编辑目录元数据契约；
  - [规范 Frame](./core/Contract/FrameFormat.md)：图像类型、内存布局、构造和采集边界转换；
  - [系统级不变量](./core/Contract/SystemInvariants.md)：按正确性性质分类的跨组件核心不变量；
  - [系统级不变量整理与维护指南](./core/Contract/SystemInvariantsGuide.md)：双轴检查框架、覆盖矩阵和维护方法。
- 现有算子：文档统一位于 `./core/Operators/` 目录；
  - [ROI 颜色均值匹配算子](./core/Operators/ColorMeanMatch.md)：`color_mean_match` 的阈值、共享颜色测量和判定规则；
  - [轮廓模板匹配算子](./core/Operators/ShapeTemplateMatch.md)：`shape_template_match` 的模板编码、固定预处理、搜索评分、输出、取消、资源与所有权正式规约（包括生产执行、编辑提取、生产 ROI 预览和结果可视化）；

