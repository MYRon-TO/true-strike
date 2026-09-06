# v2.1 功能执行计划

## 1. 目的

本文件指导子智能体实施 [v2.1 开发计划](../README.md) 中以下交付：

1. 应用启动与主页展示不依赖摄像头；
2. 用户选择方案和摄像头后建立采集会话；
3. 摄像头枚举、打开失败、占用和释放形成可恢复闭环；
4. `color_mean_match` 与 `shape_template_match` 提供容错度百分比和详细参数两种编辑方式；
5. 阶段新增入口改为算子目录驱动的下拉菜单与添加按钮；
6. 完成相关自动化回归和用户手工验收。

本文件是本轮执行的唯一工作单元、依赖、验收和状态来源。子智能体不得从上层计划自行扩展范围。

## 2. 编写基线

计划编写时：

- 分支：`pkg`；
- HEAD：`5c6e8ce5a8a943f18aa3a452509c7b7c916f812b`；
- `docs/plan/gui_refactor/` 与 `docs/plan/v2_1/` 为执行前已有未跟踪内容，不得删除、覆盖或混入无关修改；
- 启动路径 `src/lifecycle.rs::start_application_with_camera_factory` 当前在启动阶段创建 Camera Actor；
- `src/app_controller/actor/driver.rs::run_driver` 当前等待 `camera.start()` 成功后才提交 `Running + Home`；
- `CameraDeviceFactory` 当前只有固定设备 `start()`，没有枚举或按设备标识打开能力；
- Camera Actor 当前只允许一次 `NotStarted → Capturing → Stopping → Stopped`，不支持新会话；
- GUI 当前以“开始新增颜色”“开始新增轮廓”两个顶层按钮选择算子；
- 两个算子当前只提供详细参数输入，推荐值已存在于算子实现常量中。

正式执行前，WU0 必须重新记录 HEAD 和工作区状态；本节不得当作实时状态。

## 3. 已批准设计决策

### 3.1 摄像头会话边界

1. 应用核心启动时不得创建 Camera Actor、打开摄像头或等待首帧；Home 与 `ApplicationLifecycle::Running` 在非摄像头组件准备完成后提交。
2. `StartedApplication` 继续向 GUI 提供 App Controller、快照、Latest Frame Reader 和只读算子目录；摄像头工厂由应用核心持有，不向 GUI 暴露。
3. Home 不新增持久领域子状态。方案路径、设备列表、选中设备和最近一次连接错误属于 GUI 本地交互状态。
4. GUI 先选择方案路径，再请求枚举设备；进入编辑或生产模式的可靠命令同时携带 `config_path` 与稳定 `camera_device_id`。
5. App Controller 按以下顺序准备模式：
   1. 读取、解析并校验方案；
   2. 生产模式额外构建 Inspection Plan；
   3. 创建本次摄像头会话的 Camera Actor，并按设备标识打开设备；
   4. 打开成功后一次性提交目标 AppState 和活动摄像头会话；
   5. 任一步骤失败时释放全部临时资源并保持 Home。
6. 每次成功进入 EditMode 或 ProductionMode只持有一个活动摄像头会话。Camera Actor 是该会话内设备和采集循环的唯一所有者。
7. Camera Actor 打开失败后必须完成内部清理并退出；失败 Actor 不进入活动应用状态。
8. 返回 Home 时先停止并等待活动 Camera Actor 释放设备，再提交 Home，随后按既有 `ModeSessionId` 规则通知 Inspection Actor 取消旧会话任务。返回响应只在设备释放边界完成后发送。
9. 关机时活动摄像头存在则先停止摄像头；不存在则跳过该步骤。其余检查取消和组件关闭顺序保持不变。
10. Latest Frame Store 在应用启动时创建。新摄像头会话建立前和旧会话结束后必须为空；不得让旧会话最后一帧成为新会话的当前帧。
11. 再次进入工作模式时创建新的 Camera Actor；不复用已停止 Actor，也不增加进程锁、跨实例协调或隐式重试。

### 3.2 设备枚举与错误

1. `CameraDeviceFactory` 扩展为阻塞的设备枚举与按稳定设备标识打开接口；调用必须在独立阻塞执行环境中完成。
2. 设备摘要只包含稳定设备标识和简短显示名称，不包含后端句柄或执行能力。
3. 枚举不打开采集流，不长期占用设备。
4. 打开错误使用封闭业务分类：
   - `DeviceNotFound`；
   - `DeviceBusy`；
   - `UnsupportedMode`；
   - `BackendInitializationFailed`。
5. GUI 只按类型化错误选择中文提示，不解析 diagnostic；底层 diagnostic 和设备摘要只写 tracing。
6. 枚举、打开及返回 Home 都是可靠 App Controller 命令。枚举和打开不允许自动重试。
7. 设备选择界面的“未选择、枚举中、可选择、打开中、已连接、失败”由 GUI 本地状态、可靠响应、`command_status` 和当前摄像头投影组合得到，不把一次性错误塞入可跳过快照。

### 3.3 容错度编辑

1. 百分比仅是 GUI 编辑方式，不进入 `ParameterValue`、配置文件、算子描述符、Inspection Plan 或执行输出。
2. 新增无 Iced 依赖的纯映射模块，集中实现正向映射和整数百分比识别。
3. 百分比输入只接受 `0..=100` 的整数；容错度越高，匹配越宽松。
4. 颜色映射只修改：
   - `tolerance.h_deg = 30.0 × p`；
   - `tolerance.s = 0.20 × p`；
   - `tolerance.v = 0.20 × p`。
5. 轮廓映射只修改：
   - `maximum_match_distance = 6.0 × p`；
   - `minimum_edge_coverage = 1.0 - 0.46 × p`；
   - `maximum_missing_ratio = 0.46 × p`。
6. 正向映射固定按 `percent → f64 → p → 各字段` 的顺序计算。反向识别枚举 `0..=100`，使用与正向映射相同的函数逐字段精确比较，不通过除法和四舍五入猜测百分比。
7. 新阶段默认 50%。已有参数只有在三个映射字段恰好对应同一整数百分比时显示该百分比，否则显示“自定义”。
8. 打开编辑器、切换简化/详细模式和加载自定义参数均不得修改本地权威字段或提交 mutation。
9. 用户在简化模式主动修改百分比时，只更新表单中的映射字段；提交仍复用一次 `ReplaceStageParameters` 和既有 `draft_version` 协议。
10. 详细模式始终显示全部权威参数；从详细模式提交不计算或保存百分比。

### 3.4 阶段新增入口

1. 候选只来自注入 GUI 的 `OperatorEditorCatalog`，保持目录顺序，显示 `display_name`，内部保存 `OperatorId`。
2. 未选择候选时添加按钮禁用，不自动选择第一项。
3. 选择 `color_mean_match` 后进入现有颜色新阶段表单，使用 50% 对应的推荐容差。
4. 选择 `shape_template_match` 后进入现有轮廓模板提取与确认流程，使用 50% 对应的三个匹配判定容差。
5. 添加成功后，以新 `StageId` 选中新阶段并打开对应编辑面板；该选择必须在目标 `draft_version` 快照被观察后完成，不得依赖旧本地索引。
6. 添加失败保留算子选择、表单输入和当前草稿，并显示结构化错误。
7. GUI 不按 OperatorId 硬编码下拉候选集合。若目录出现当前没有专用新增流程的已注册算子，候选仍显示，但添加操作禁用并明确提示“当前版本不支持该算子的新增表单”；不得伪造默认参数。
8. 本轮不实现描述符驱动通用参数表单。

## 4. 交付物与记录

执行期间维护：

- 执行计划：`docs/plan/v2_1/exec/01-functional-execution.md`；
- 执行日志：`docs/plan/v2_1/exec/01-functional-execution-log.md`；
- 正式规约：`docs/core/Architecture.md`、`docs/core/Contract/` 下受影响文件；
- 实现与测试：`src/`、`tests/` 下受影响文件。

执行日志只记录基线、WU 状态、提交、验证结果、Reviewer 结论、批准偏差、用户手工测试和遗留问题，不粘贴大量原始命令输出。

## 5. 通用执行规则

每个 Worker 必须：

1. 只执行任务包指定的 WU，不实施后续 WU；
2. 读取本计划、指定正式规约和直接依赖，不以本文件替代正式规约；
3. 遵守 App Controller 状态唯一所有权、Actor 设备唯一所有权、可靠响应、最新值投影和 `draft_version` 协议；
4. 不把阻塞设备调用放在 GUI、App Controller driver、Actor 消息处理或异步运行时执行线程上；
5. 不解析 diagnostic 进行业务分支，不增加隐式重试；
6. 不创建进程锁、实例发现、配置文件锁、多摄像头并行采集、热插拔恢复、完整模式设置中心或通用表单；
7. 不修改算子执行语义、配置 JSON 格式或百分比未声明的参数；
8. 不创建子智能体，不提交代码；提交由监督者负责；
9. 不修改执行前已有无关内容；发现无关改动时停止并报告；
10. 报告修改文件、验证命令与结果、偏差、残余风险和需要用户测试的项目；
11. 遇到规约冲突、后端无法稳定分类占用错误、公共协议需要超出本计划扩张、资源无法确定释放或未批准产品决策时停止并联系监督者；
12. GUI 自动化测试只能证明纯状态、消息和视图构造逻辑，不能替代用户手工测试。

监督者按“接受、一次聚焦返工、重新规划、联系用户”裁决。WU 只有在验证通过且无未解释偏差后才能标记完成。Worker 不得顺手修复任务包之外的问题。

## 6. 工作单元与依赖

```text
WU0 基线、正式规约与覆盖矩阵
  ↓
WU1 摄像头枚举、会话 Actor 与后端错误分类
  ↓
WU2 App Controller 延迟获取、模式事务与资源释放
  ↓
Reviewer 检查点 A
  ↓
WU3 GUI 方案后选设备与连接流程
  ↓
用户手工测试门禁 A
  ↓
WU4 容错度纯映射与表单状态
  ↓
WU5 容错度 GUI 交互
  ↓
WU6 算子目录驱动的阶段新增入口
  ↓
Reviewer 检查点 B
  ↓
WU7 集成回归、用户手工验收与收尾
  ↓
最终 Reviewer
```

WU1 与 WU4 在 WU0 后技术上可独立，但本计划默认顺序执行，避免正式规约和公共测试支持并发修改。监督者只有确认文件不重叠、接口已冻结并使用独立 worktree 时，才可以并行。

### 6.1 当前状态

| 项目 | 状态 | 证据 |
| --- | --- | --- |
| WU0 | 完成 | 正式规约与 C01～C25 覆盖矩阵；`git diff --check` 通过 |
| WU1 | 完成 | direct-v4l 枚举/打开、结构化错误、单会话 Actor、28 个 camera 单元测试；监督者验收 |
| WU2-A | 完成 | 启动解耦、可靠枚举、模式进入事务、活动会话与 75 个 app_controller 测试；监督者验收 |
| WU2-B | 完成 | ReturnHome/Shutdown 严格顺序、Store 隔离、旧协议删除、全量测试；监督者验收 |
| Reviewer 检查点 A | 通过 | 无 blocker/major；tracing 与 errno 分类发现已修复 |
| WU3 | 完成 | Home 设备枚举/刷新/选择/连接，126 个 GUI 测试；监督者验收 |
| 用户手工测试门禁 A | 完成（1 项未验证） | 开发机+开发摄像头；A-1～A-6、A-7 中设备不存在/模式不支持、A-8 通过；后端初始化失败场景未验证 |
| WU4 | 完成 | `gui::tolerance` 纯映射/识别与两个表单本地状态；监督者验收 |
| WU5 | 完成 | 两算子简化/详细 GUI、百分比本地更新与单 mutation 保存；监督者验收 |
| WU6 | 完成 | 目录驱动统一入口、专用分派与 StageId 快照观察；监督者验收 |
| WU6-R | 完成 | 所有新 Shape 取消路径统一清理并即时恢复权威表单；监督者验收 |
| Reviewer 检查点 B | 通过 | 无 blocker/major；WU4～WU6-R 编辑交互与状态清理复审通过 |
| WU7 | 完成 | 用户确认原清单其余项及 WU7-R 滑条/整数输入、ROI 隔离复测全部通过 |
| WU7-R | 完成 | 0～100 滑条+整数输入与新增阶段 ROI 隔离；监督者验收，用户复测通过 |
| 最终 Reviewer | 通过 | PASS；无 blocker/major，2 项文档 P2 已收尾 |

## 7. 分步实施

### WU0：基线、正式规约与覆盖矩阵

**目标**：把本计划的稳定行为先写入正式规约，建立“要求 → 实现位置 → 自动化测试 → 手工测试”矩阵，冻结后续 Worker 的接口和错误语义。

**范围**：

- `docs/core/Architecture.md`；
- `docs/core/Contract/UseCases.md`；
- `docs/core/Contract/StateMachines.md`；
- `docs/core/Contract/Messages.md`；
- `docs/core/Contract/Resources.md`；
- `docs/core/Contract/ExecutionAndCancellation.md`；
- `docs/core/Contract/SystemInvariants.md`；
- 必要时更新 `docs/core/Contract.md` 和 `docs/README.md` 的索引说明；
- 新建 `docs/plan/v2_1/exec/01-functional-execution-log.md`。

**实施内容**：

1. 记录实时分支、HEAD、工作区和现有测试基线；
2. 将第 3 节摄像头命令、状态、事务、错误、资源和关机规则正式化；
3. 将百分比的 GUI-only 边界、映射、反向识别和草稿提交规则正式化；
4. 将算子目录驱动的新增流程和未知专用表单行为正式化；
5. 删除正式规约中“启动必须打开摄像头”“摄像头失败直接 panic”“Stopped 后不能建立新会话”等冲突陈述，不能保留互相矛盾的旧规则；
6. 建立逐项覆盖矩阵并指向 WU1～WU7，不用“全量测试”代替具体证据；
7. 如正式规约更新暴露未决产品或架构问题，停止并由监督者重新规划。

**排除**：不修改生产代码或测试代码。

**验证**：

```bash
git diff --check
```

**验收标准**：正式规约内部一致；后续 WU 无需自行决定命令、错误、状态或资源边界；覆盖矩阵无空项；执行日志已建立；无实现文件变化。

---

### WU1：摄像头枚举、会话 Actor 与后端错误分类

**依赖**：WU0 完成。

**目标**：建立可枚举、可按设备打开、打开失败可清理、每个工作会话独立创建和停止的摄像头底层能力。

**主要符号与文件**：

- `src/camera/adapter.rs::CameraDeviceFactory`；
- `src/camera/nokhwa_adapter.rs::NokhwaCameraFactory`；
- `src/camera/actor.rs`；
- `src/camera/message.rs`；
- `src/camera/fake.rs`；
- `src/camera/actor_tests.rs`；
- 必要的摄像头模块拆分文件。

**实施内容**：

1. 定义不可变 `CameraDeviceSummary { device_id, display_name }` 和封闭枚举/打开错误；
2. 工厂支持枚举与 `open(device_id)`，Nokhwa 适配器不得再固定 `DEVICE_INDEX` 作为唯一业务选择；
3. 保持当前受支持格式策略，设备不支持时返回 `UnsupportedMode`；
4. 将后端错误映射为稳定分类并保留 tracing diagnostic；无法可靠识别“占用”时不得用字符串包含判断冒充稳定分类，必须报告监督者；
5. Camera Actor 以单次会话为生命周期：创建后只负责一次打开、采集和停止；失败完成清理并终止；新会话创建新 Actor；
6. 打开和采集继续在独立阻塞线程执行；枚举不长期占用设备；
7. fake 支持多个设备、占用竞争、打开失败、部分初始化失败、关闭后再打开和确定性同步点；
8. 补齐无 sleep 的资源释放和双实例竞争测试。

**排除**：不修改 App Controller、GUI、方案模式或百分比编辑。

**验证**：

```bash
cargo fmt --check
cargo test camera
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：枚举不打开设备；同一 fake 设备并发打开仅一个成功；失败不 panic 且资源释放；停止后可由新 Actor 再次打开；错误分类不依赖 diagnostic 文本；既有 Frame 转换和采集测试无回归。

---

### WU2：App Controller 延迟获取、模式事务与资源释放

**依赖**：WU1 完成。

**目标**：移除摄像头启动前置条件，把设备枚举和模式进入纳入 App Controller 可靠命令，并形成完整的模式/摄像头资源事务。

**主要符号与文件**：

- `src/lifecycle.rs::{start_application_with_camera_factory, StartedApplication}`；
- `src/app_controller/message.rs`；
- `src/app_controller/actor.rs` 及 `actor/driver.rs`；
- `src/app_controller/state.rs`；
- `src/app_controller/snapshot.rs`；
- `src/app_controller/shutdown.rs`；
- `src/frame_store.rs`；
- `src/app_controller/actor_tests/`；
- `tests/production_workflow.rs`、`tests/edit_workflow*` 和受影响集成测试。

**实施内容**：

1. 启动只创建非设备核心组件并立即提交 `Running + Home`；
2. 新增可靠枚举命令及响应，使用 `ForegroundOperation::EnumeratingCameraDevices`；
3. 扩展进入编辑/生产命令输入，携带 `camera_device_id`，并使用明确的 `OpeningCamera` 前台操作阶段；若一个命令只能有一个 operation，则使用能够覆盖完整事务的稳定 operation，不引入内部进度假象；
4. 按第 3.1 节顺序执行方案准备、Actor 创建、设备打开和模式提交；
5. 打开失败返回结构化业务响应，保持 Home、清空未提交资源和 Latest Frame Store；
6. 活动模式持有摄像头会话控制资源；快照只投影当前已提交会话状态，不投影临时失败；
7. 检查和颜色/轮廓提取仅在活动会话已有 Frame 时继续工作，首帧前仍返回 `NoFrame`；
8. ReturnHome 异步停止并等待摄像头，清空 Store，再提交 Home 和发送旧会话取消；
9. Shutdown 对可选活动摄像头执行条件化停止，保持“摄像头停止后再取消检查”的顺序；
10. 适配启动、模式进入、返回 Home、关机、事件竞争和快照组合测试。

**拆分执行决定**：首次委派因 WU2 跨生命周期、公共命令、模式事务、关机和集成测试过大而未产生实现。WU2 重新拆为两个顺序子单元，由同一新 Worker 会话连续执行，完成 WU2-B 前不提交中间状态：

- **WU2-A**：完成第 1～7 项，包括启动解耦、可靠枚举、公共命令签名、方案后按设备打开、临时失败清理、活动会话所有权和首帧前守卫；允许最小 GUI 编译桥接：Home 本地保存 `Option<camera_device_id>`，未选择时不发命令并提示，测试可显式注入 fake ID；不得实现设备选择视图或伪造默认 ID。
- **WU2-B**：完成第 8～10 项，包括 ReturnHome、Shutdown、Store 清理、旧帧隔离和全部集成测试；删除 WU1 的 `start()`、StartCamera/RestartNotSupported 过渡协议。
- WU2-A 只运行受影响的编译与局部测试以证明接口和模式进入事务；WU2-B 运行本 WU 的全部验证并达到统一验收标准。

**排除**：除上述最小编译桥接外不实现 GUI 设备交互；不实现运行中换摄像头；不改变检查 Actor 的单任务协议。

**验证**：

```bash
cargo fmt --check
cargo test app_controller
cargo test --test production_workflow
cargo test --test edit_workflow_stage2
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：无摄像头或摄像头被占用时应用仍进入 Home；方案失败时不访问摄像头；打开失败保持 Home 且无残留 Actor/线程/句柄；模式成功前不发布半提交状态；ReturnHome 响应前设备已释放；无摄像头关机与有摄像头关机均通过；旧帧不会跨会话复用。

---

### Reviewer 检查点 A：摄像头边界

**范围**：WU0～WU2 的正式规约、摄像头适配器、Actor、App Controller、生命周期和测试。

**重点**：

1. 启动、模式事务、ReturnHome 和 Shutdown 的提交顺序；
2. 设备和线程在全部失败路径的释放；
3. 错误分类是否稳定且不解析 diagnostic；
4. Latest Frame Store 是否清除旧会话 Frame；
5. 多实例竞争是否只影响失败实例；
6. 阻塞调用是否离开异步执行线程；
7. 是否出现计划外公共协议或状态所有权变化。

存在 blocker/major 或无法证明的资源释放时，不得进入 WU3。

---

### WU3：GUI 方案后选设备与连接流程

**依赖**：检查点 A 通过。

**目标**：让用户在 Home 选择方案后枚举、刷新、选择并连接摄像头，按结构化响应展示失败并进入目标模式。

**主要符号与文件**：

- `src/gui.rs::{Shell, Message}`；
- `src/gui/views.rs::home_view` 及相关视图模块；
- `src/gui/update.rs` 和拆分 update 模块；
- `src/gui/texts.rs`；
- `src/gui/update_tests/`、`src/gui_tests/`。

**实施内容**：

1. 建立 GUI 本地设备选择状态，区分未选择、枚举中、可选择、打开中、已连接和各失败结果；
2. 编辑/生产入口均先选择方案，再显示设备枚举与连接操作；
3. 刷新保留仍存在的选中设备；设备消失时清除选择并提示；
4. 未选择设备时禁用连接；命令在途时禁止重复枚举、连接和模式进入；
5. 类型化错误分别映射明确中文提示；不展示原始 diagnostic；
6. 成功进入模式后清除 Home 本地设备列表和错误；ReturnHome 后要求重新枚举或刷新并重新选择；
7. 预览、检查、颜色提取和轮廓提取继续使用已提交会话的 Latest Frame；
8. 添加纯状态和消息测试，覆盖响应先后、重复点击、失败保留选择和模式切换清理。

**排除**：不增加分辨率或帧率设置。

**自动验证**：

```bash
cargo fmt --check
cargo test gui
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：GUI 不直接持有工厂或设备句柄；候选设备来自可靠枚举响应；所有连接错误有独立中文提示；失败后仍可刷新和再次连接；自动化测试覆盖本地状态清理和重复操作。

---

### 用户手工测试门禁 A：摄像头流程

监督者必须联系用户执行，子智能体不得自行宣称通过。至少验证：

1. 无摄像头时应用能进入主页并选择方案；
2. 两个应用实例可同时进入主页且未提前访问摄像头；
3. 两实例选择不同方案不触发设备打开；
4. 首个实例连接摄像头后可预览和检查；
5. 第二实例连接同一设备时显示占用提示，首个实例继续工作；
6. 首个实例返回 Home 或退出后，第二实例刷新并成功连接；
7. 设备不存在、不支持当前模式或后端初始化失败时提示可区分，应用不退出；
8. 连接失败后修改选择并重试，无残留“正在打开”状态。

结果、环境摘要和失败现象写入执行日志。未通过时由监督者选择聚焦返工或重新规划。

---

### WU4：容错度纯映射与表单状态

**依赖**：WU0 完成；默认在门禁 A 后执行。

**目标**：实现两个算子的确定性百分比映射、整数百分比识别和不破坏自定义参数的本地表单状态。

**主要符号与文件**：

- 新增无 Iced 依赖的纯映射模块；
- `src/gui/form.rs::ColorMeanMatchForm`；
- `src/gui/shape_form.rs::ShapeTemplateMatchForm`；
- 对应单元测试文件。

**实施内容**：

1. 为颜色和轮廓分别实现 `percent → mapped fields` 和 `mapped fields → Option<integer percent>`；
2. 固定 0%、50%、100% 测试向量和全部 101 个整数的往返测试；
3. 测试相邻百分比的单调宽松关系；
4. 测试任一映射字段偏离后识别为自定义；
5. 表单增加 `Simplified | Detailed` 本地模式和百分比/自定义显示状态；
6. `from_parsed` 只识别显示状态，不归一化字段；
7. 用户主动设置百分比只替换三个映射字段；ROI、目标、模板、阈值和搜索范围逐字段保持；
8. 新建颜色和轮廓表单默认 50%；
9. 所有提交继续生成既有完整 `ParameterValue`，不增加配置字段。

**排除**：不修改 Iced 视图；不修改算子执行、参数校验或推荐常量的业务值。

**验证**：

```bash
cargo fmt --check
cargo test gui::form
cargo test gui::shape_form
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：101 个整数均确定往返；边界向量符合上层计划；自定义值加载和模式切换零修改；主动设置只改变声明字段；序列化内容仍只有具体参数。

---

### WU5：容错度 GUI 交互

**依赖**：WU4 完成。

**目标**：在两个算子的新建和已有阶段编辑区提供简化/详细模式，并保持既有草稿修改协议。

**主要符号与文件**：

- `src/gui/edit_views.rs`；
- `src/gui/shape_authoring_view.rs`；
- `src/gui/color_extraction_view.rs`；
- `src/gui.rs::{Shell, Message}`；
- `src/gui/update/`；
- `src/gui/update_tests/`、`src/gui_tests/`。

**实施内容**：

1. 两个算子的阈值区域提供简化/详细切换；
2. 简化模式提供整数输入和 0～100 控件，显示当前百分比或“自定义”；
3. 自定义状态下不得自动写入 50%；只有用户主动选择百分比后才覆盖映射字段；
4. 详细模式继续显示全部现有参数；
5. 模式切换不发送消息、不设置未保存、不改变候选；
6. 提交时复用单次 `ReplaceStageParameters`、在途锁和快照观察协议；
7. 新建轮廓候选确认继续一次 `InsertStage`，不得因简化模式增加第二个 mutation；
8. 增加消息和状态测试，覆盖自定义、切换、提交失败、版本冲突和快照重建。

**排除**：不改变候选提取算法或确认所有权；不实现自动学习容差。

**自动验证**：

```bash
cargo fmt --check
cargo test gui
cargo test --test edit_workflow_stage2
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：两个算子均可使用两种模式；自定义参数不被静默修改；每次用户提交最多一个 mutation；失败后按权威快照恢复；配置保存和重载保持具体参数。

---

### WU6：算子目录驱动的阶段新增入口

**依赖**：WU5 完成。

**目标**：用统一算子下拉菜单和添加按钮替换两个硬编码顶层新增入口，并保持颜色与轮廓专用流程。

**主要符号与文件**：

- `src/gui/edit_views.rs::edit_content`；
- `src/gui/operator_editor.rs`；
- `src/gui.rs::{Shell, Message}`；
- `src/gui/update/update_editing.rs`；
- `src/gui/update/update_extraction.rs`；
- `src/gui/update_tests/`、`src/gui_tests/`；
- `src/scheme/editor_catalog.rs` 的只读使用边界，原则上不修改目录结构。

**实施内容**：

1. 从 `OperatorEditorCatalog.entries` 构造下拉选项，显示目录名称并保存类型化 OperatorId；
2. 初始不选择；未选择时添加按钮禁用；
3. 点击添加后按 OperatorId 进入现有专用流程，不直接提交半成品阶段；
4. 颜色和轮廓默认参数使用 WU4 的 50% 表单状态；
5. 成功提交并观察目标草稿快照后，按新 StageId 选中阶段并打开编辑面板；
6. 失败保留下拉选择、表单、ROI/候选和草稿；取消新增清除新增本地状态但不修改草稿；
7. 目录新增未知专用表单算子时按第 3.4 节规则展示但禁用添加；
8. 删除原两个顶层按钮及其不再需要的消息分支，不保留重复入口；
9. 测试目录顺序、显示名、无选择、两个现有算子、未知表单、失败保留、版本冲突和成功选择新 StageId。

**排除**：不修改注册表顺序；不在 GUI 复制算子清单；不实现通用参数表单。

**验证**：

```bash
cargo fmt --check
cargo test gui
cargo test operator_editor_catalog
cargo test --test edit_workflow_stage2
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**验收标准**：候选与目录完全同源；没有硬编码顶层算子按钮；两个现有算子新增流程可达；未选择与未知表单不能产生 mutation；成功后按 StageId 选中；失败不丢本地输入或草稿。

---

### WU6-R：取消新 Shape 后恢复既有 Shape 权威表单

**依赖**：WU6 已完成；Reviewer B 两次聚焦返工的已验证改动保留；用户选择由 fresh Worker 独立修复。

**目标**：消除取消新 Shape 流程后旧 provenance 阻止权威表单重建的问题，不改变新增、映射或 mutation 协议。

**范围**：`src/gui/update/update_extraction.rs` 的 Shape 新增开始/取消分支、`refresh::sync_shape_form_from_snapshot` 及直接 GUI 状态测试；必要时调整 `ShapeFormProvenance` 失效接缝。排除 WU7、视觉整理和其他重构。

**批准设计**：
1. 启动新 Shape 新增并用默认表单替换 `shape_form` 时，必须使既有 Shape provenance 失效；
2. `CancelNewStage` 及新 Shape 上下文的取消完成后，立即按当前权威 Edit snapshot 与仍选中的 StageId 重建既有 Shape 表单/显示名/provenance；若当前未选中 Shape，则保持默认且 provenance 为空；
3. 取消只清新增本地状态，不产生 Task、mutation 或自动重试；
4. 同 session/stage/version 的普通 snapshot 仍不得覆盖未提交的既有 Shape 本地编辑；
5. extraction/insert failure 的重试与取消、generation 守卫、StageId 观察协议保持不变。

**验证**：`cargo fmt --check`；`cargo test gui`；`cargo test --test edit_workflow_stage2`；`cargo clippy --all-targets --all-features -- -D warnings`；`git diff --check`；无 staged 文件。

**验收标准**：测试复现“选择非默认既有 Shape→启动新增 Shape→取消→权威逐字段恢复”；再次同版本刷新不覆盖恢复后的本地编辑；取消零 Task/零 mutation；Reviewer B 复审无 material finding。

---

### Reviewer 检查点 B：编辑交互集成

**范围**：WU4～WU6，以及与 WU3 共用的 GUI 状态和消息路径。

**重点**：

1. 百分比是否严格为 GUI 编辑方式；
2. 自定义参数、模式切换和失败恢复是否零静默修改；
3. 两个算子的映射字段是否准确且不越界修改；
4. 新增阶段是否只从目录取候选；
5. 每次提交是否遵守单 mutation 和 `draft_version` 观察协议；
6. 成功后的 StageId 选择是否避免旧索引竞态；
7. GUI 本地摄像头状态与编辑本地状态是否在模式变化时完整清理；
8. 是否出现重复入口、范围漂移或无关改动。

存在未解决的 material finding 时不得进入 WU7。

---

### WU7：集成回归、用户手工验收与收尾

**依赖**：检查点 B 通过。

**目标**：验证全部改动的集成状态，完成用户手工测试并形成可追溯执行记录。

**范围**：

- 全部受影响正式规约、实现和测试；
- `docs/plan/v2_1/exec/01-functional-execution-log.md`；
- 不新增用户功能。

**实施内容**：

1. 按 WU0 覆盖矩阵逐项登记具体测试名或用户手工证据；
2. 运行完整 Rust 质量门禁；
3. 运行无设备、打开失败、资源释放、双实例 fake 竞争、模式回归、编辑保存重载和关机回归；
4. 检查 diff 是否遗漏正式规约、存在无关改动、残留调试代码或废弃入口；
5. 联系用户执行本节手工验收；
6. 将失败、批准偏差和残余风险如实写入执行日志；
7. 未取得用户结果时只能标记“等待用户手工验收”，不得标记本轮完成。

**自动验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
git diff --check
```

**用户手工验收**：

1. 重复执行门禁 A 的双实例真实设备流程；
2. 两个算子分别新建阶段，确认默认简化值为 50%；
3. 两个算子在简化和详细模式间切换，确认切换本身不改变参数或未保存状态；
4. 加载具有非整数百分比映射的自定义参数，确认显示“自定义”，进入和退出编辑器后保存内容不变；
5. 主动选择 0%、50%、100% 并保存、重载，确认具体参数符合映射；
6. 通过统一下拉菜单分别新增颜色与轮廓阶段，完成编辑、保存和重载；
7. 不选择算子时添加不可用；添加失败后选择和输入保留；
8. 既有预览、测试检查、生产检查、取消、返回 Home 和退出流程正常。

**验收标准**：全部自动门禁通过；用户手工验收通过或每个失败均已解决并复测；正式规约与实现一致；无 unresolved material finding；执行日志可追溯到具体命令、测试和用户结论。

### WU7-R：容错度滑条输入与新增阶段 ROI 隔离

**依赖**：WU7 自动门禁通过；用户手工验收确认除本 WU 两项外其余项目通过。

**决策**：用户选择 1A/2A。Iced 0.14 内建 `slider` 与 `text_input`，未提供组合式可编辑数值滑条；使用两者组合，不新增第三方组件依赖。百分比保持整数 `0..=100`，步长 1。

**目标与范围**：
1. 将颜色和轮廓简化模式的 101 项 `pick_list` 替换为同步的 `slider(0..=100)` 与整数 `text_input`；适用于已有颜色、待新增颜色及轮廓表单；
2. 输入框允许键盘精确编辑；合法完整整数立即复用既有百分比映射，空值/非法/越界输入不修改三个权威映射字段并显示明确校验状态；滑条操作写入合法整数并同步输入框；自定义参数初始仍显示“自定义”，首次滑动或输入合法值后转为 Mapped；
3. 不自动保存，不产生 Task/mutation；详细模式与 JSON/领域/AppController 协议不变；
4. 进入任一新增阶段专用流程后立即隐藏此前选中阶段的权威 ROI，只显示新增流程临时框选/候选 ROI；取消新增后恢复原选中阶段 ROI；提交并观察权威快照后显示新阶段 ROI；
5. 不做其他视觉整理或功能扩展。

**相关文件**：`src/gui/{form.rs,shape_form.rs,tolerance.rs,edit_views.rs,shape_authoring_view.rs,roi.rs}`、GUI Message/update 与直接测试。

**验证**：`cargo fmt --check`；`cargo test gui`；`cargo test tolerance`；`cargo test --test edit_workflow_stage2`；`cargo clippy --all-targets --all-features -- -D warnings`；`cargo test --all-targets --all-features`；`git diff --check`；无 staged 文件。

**验收标准**：两算子所有简化入口均为 0～100 步长 1 的滑条+整数输入且同步；非法输入零参数修改/零 mutation；新增开始即隐藏旧 ROI，取消恢复，提交后显示新 ROI；用户复测两项通过。

## 8. 提交与 Reviewer 规则

1. WU0 可形成独立文档提交；
2. WU1 与 WU2 在检查点 A 通过后形成一个摄像头功能提交，或在各自状态完整且测试通过时分别提交；
3. WU3 在用户门禁 A 前必须形成可复现提交，便于用户报告对应版本；
4. WU4 可作为纯映射与表单状态提交；WU5 与 WU6 若单独状态完整可分别提交，否则在检查点 B 后提交；
5. Worker 不提交；监督者只提交已接受 WU，不包含执行前已有无关未跟踪内容；
6. 检查点 Reviewer 获取本计划、对应正式规约、累计 diff、Worker 摘要和验证结果，不接收完整父对话；
7. Reviewer 发现是建议，监督者必须核实 material finding 后再决定接受、返工或重新规划；
8. 最终 Reviewer 检查全部未深审改动、完整门禁、用户手工结果和执行日志。

## 9. 本轮完成标准

仅当以下条件全部满足，才可在执行日志中标记本轮完成：

1. Home 启动不创建或打开摄像头；
2. 方案与设备选择、连接、失败提示和释放形成闭环；
3. 多实例竞争同一设备时只有一个实例成功，失败实例不 panic，成功实例不受影响；
4. 两个算子的百分比映射、整数识别、自定义保护和详细编辑通过自动化与手工验收；
5. 阶段新增候选来自只读算子目录并使用统一入口；
6. 所有自动质量门禁通过；
7. 所有要求 GUI 操作的验收均已由用户执行并记录；
8. Reviewer 的 material finding 全部解决；
9. 正式规约、实现、测试和执行日志一致；
10. 不存在范围外功能或无关改动。
