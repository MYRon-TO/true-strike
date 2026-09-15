# 阶段 5 执行计划：摄像头与 Latest Frame Store

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/05-camera-and-frame-store.md`。阶段目标是实现 Latest Frame Store、Camera SDK 边界、FakeCamera、nokhwa 生产适配、规范 Frame 转换、Camera Actor 状态机、阻塞采集执行边界、摄像头状态投影和预览读取基础。

阶段完成后，系统必须能够使用单摄像头持续发布完整、不可变、应用持有的规范 Frame。Store、GUI 预览读取方和检查固定帧的读取方不得形成帧队列或反压采集。Camera Actor 必须唯一裁决启动、采集、停止和迟到结果，并在进入 `Stopping` 后停止发布。

本阶段不得实现 AppState、App Controller 的完整启动或关机协调、Inspection Actor 与 Store 的业务集成、正式 iced 预览控件、生产模式、编辑模式、多摄像头、摄像头选择、自动重启、故障恢复、帧历史或数据库持久化。

本阶段不执行 GUI 自动化测试。若实施中出现 GUI 相关验证需求，Worker 必须停止并联系用户手工测试，不得自行以截图、自动点击或替代界面结果证明完成。目标硬件和已知颜色检查也必须由主智能体联系用户执行。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/FrameFormat.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/05-camera-and-frame-store.md`
- `docs/plan/v1/exec/01-foundation-verification.md`
- `docs/plan/v1/exec/04-worker-and-actor-verification.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约。

## 3. 当前输入与已批准决策

### 3.1 已有交付物

- `src/domain/frame.rs` 已提供不可变 `Frame`、受检 `Rgb8Image` 和紧凑 RGB8 访问边界。
- `src/domain/id.rs` 已提供进程内不复用的 `FrameIdGenerator`，耗尽时直接 panic。
- `src/domain/time.rs` 已区分 `UtcClock` 与单调时间；Camera 只使用 `UtcClock` 生成 `captured_at`。
- `src/config.rs` 已固定最大图像尺寸 `1280 × 720` 和 Camera 停止截止 10 秒。
- 阶段 1 已确认目标设备为 `/dev/video0`、后端为 Video4Linux、固定模式为 MJPEG `1280 × 720 @ 30 fps`，并验证 nokhwa `RgbFormat` 解码得到紧凑 RGB8。
- 阶段 4 已建立 Tokio Actor、可靠请求响应、最新值投影、受监管驱动和专用线程的实现模式。
- `src/camera.rs` 与 `src/frame_store.rs` 目前仅为占位边界，可以按本计划拆分为子模块。

### 3.2 模块边界

- `src/frame_store.rs` 承载 Latest Frame Store、唯一写入能力、只读句柄和无 GUI 依赖的预览引用槽。
- `src/camera/message.rs` 承载 `StartCamera`、`StopCamera` 的响应值、拒绝原因和 `CameraActorProjection` 等纯协议类型。
- `src/camera/adapter.rs` 承载 Camera Actor 专用的设备工厂、设备接口、SDK 无关的完整采集结果和内部转换工具。
- `src/camera/fake.rs` 承载自动化测试使用的可控 FakeCamera；仅在测试构建中导出，不形成 GUI 或 App Controller 能力。
- `src/camera/nokhwa_adapter.rs` 承载 `/dev/video0`、Video4Linux、MJPEG `1280 × 720 @ 30 fps` 的固定生产适配。
- `src/camera/actor.rs` 承载 Camera Actor 状态、统一可靠邮箱、控制请求、采集线程监管、Frame 构造、Store 发布和投影。
- `src/camera/mod.rs` 只导出阶段 5 所需公共边界，不导出 nokhwa `Camera`、`Buffer`、像素格式或单帧请求能力。

### 3.3 Latest Frame Store 实现

- 使用 `arc-swap` 的 `ArcSwapOption<Frame>` 或能证明同等语义的原子共享引用容器；不得使用无界队列。
- 工厂必须返回一个不可克隆的 `LatestFrameWriter` 和可克隆的 `LatestFrameReader`。正式组合中只把 Writer 移交 Camera Actor；GUI 和 App Controller 后续只能取得 Reader。
- Writer 的 `publish` 原子替换 Store 自身引用；Reader 的 `latest` 返回读取边界上的独立 `Arc<Frame>`；初始和清空后返回 `None`。
- Writer 提供阶段 8 资源释放可复用的 `clear`，但本阶段不实现完整关机协调。清空只释放 Store 自身引用。
- `PreviewFrameSlot` 最多持有一个本地 `Arc<Frame>`：frame_id 改变时替换，相同时复用，Store 为空时清空。该类型不得依赖 iced，也不得进入 `AppViewSnapshot`。

### 3.4 Camera SDK 与时间边界

- Camera SDK 只能在专用具名 OS 采集线程中创建、访问和关闭。Camera Actor、GUI、App Controller、Inspection Worker 和 Tokio 工作线程不得持有 nokhwa 设备对象。
- 设备工厂和设备接口不泄漏 nokhwa 类型。适配器返回的结果只能包含已脱离 SDK 生命周期的宽、高、`captured_at` 和应用拥有的紧凑 RGB8 字节。
- 设备接口必须让 Actor 注入的 `UtcClock` 在“完整 SDK 图像取得后、像素转换和应用内存复制前”恰好读取一次。生产适配和 FakeCamera 都必须能验证该调用顺序。
- nokhwa 适配固定使用 `/dev/video0`、`ApiBackend::Video4Linux` 和精确 MJPEG `1280 × 720 @ 30 fps`；实际应用格式不一致时致命失败，不回退到其他设备、格式、分辨率或帧率。
- 生产适配在完整 `Buffer` 返回后读取 UTC，再使用 nokhwa `RgbFormat` 解码；解码结果必须完整复制为拥有所有权的 `Vec<u8>`，并检查尺寸和 `width × height × 3`。
- RGB、BGR、行填充等纯转换测试放在 adapter 内部工具边界。目标 MJPEG 路径由 nokhwa 解码后再通过相同紧凑 RGB8检查。不得引入隐式 Gamma、色彩标定、白平衡、曝光补偿或图像增强。

### 3.5 Camera Actor 执行和通信模型

- Camera Actor 使用 Tokio 异步任务作为摄像头状态唯一所有者，内部状态严格为 `NotStarted`、`Capturing`、`Stopping`、`Stopped`。
- Start、Stop 和采集线程事件进入同一个有界可靠 FIFO 邮箱并由 Actor 串行处理。控制响应使用 oneshot；投影使用 Tokio `watch` 或等价替换式最新值通道。
- 邮箱容量必须为固定小值。采集线程每次只允许一个完整结果进入或等待进入邮箱，不得在 Actor 前建立帧结果队列。
- `StartCamera` 处理期间在专用线程初始化设备并启动流。Actor 逻辑异步等待启动结果，不阻塞 Tokio 线程，也不处理排在该 Start 后的控制请求；初始化完成后提交 `Capturing`、发布投影、响应 `CameraCapturing`，不等待首帧。
- 采集线程唯一持有设备并循环执行阻塞采集。它不访问 Store、GUI、App Controller、Inspection Worker 或 Inspection Core。
- Actor 仅在 `Capturing` 中处理完整采集结果：通过 `Rgb8Image::try_from_packed_bytes` 验证，分配唯一 FrameId，构造不可变 Frame，再发布 `Arc<Frame>`。任一步骤失败不得发布部分 Frame。
- `StopCamera` 在 `Capturing` 中先提交 `Stopping` 并发布投影，再设置停止信号。采集线程在阻塞读取返回后观察信号，停止循环并关闭 SDK；已经入队或随后到达的完整采集结果在 `Stopping/Stopped` 中整体丢弃。
- 首次 Stop 的响应和 `Stopping` 中重复 Stop 的响应附着同一关闭流程。设备关闭、采集线程退出并由非 Tokio 阻塞边界完成 join 后，Actor 才提交 `Stopped`、发布投影并向全部等待者响应 `CameraStopped`。
- `NotStarted` 中 Stop 幂等返回 `CameraWasNotStarted`；`Stopped` 中 Stop 幂等返回 `CameraStopped`；`Stopped` 中 Start 返回 `CameraStartRejected(RestartNotSupported)`；`Capturing/Stopping` 中 Start 直接 panic。
- Actor 驱动和采集线程不得脱离监管。初始化、时钟、采集、转换、复制、关闭、可靠发送、线程 panic、意外退出或协议不一致均进入致命 panic 路径，不得转换为可恢复 Error、空帧、停止成功或业务拒绝。

### 3.6 停止阻塞采集

- 采集线程使用共享停止信号，在每次阻塞读取前后检查。Stop 不得强制终止线程，也不得从第二线程并发访问 nokhwa 设备。
- 若 nokhwa/目标设备提供安全且经过验证的同线程唤醒方式，可以在不改变设备唯一访问者的前提下使用；不得假定未验证的跨线程 `stop_stream` 安全。
- 目标硬件必须验证一次阻塞读取能够在 Camera 10 秒停止截止内返回并完成 `stop_stream`、设备释放和线程退出。自动化测试使用 FakeCamera 的可控阻塞与释放屏障，不用真实 sleep 裁决。
- 如果目标设备无法在固定截止内停止，Worker 必须停止并报告。这属于硬件/SDK 阻塞项，不得通过伪造 `CameraStopped`、泄漏线程或延长既定截止掩盖。

### 3.7 测试边界

- Store、状态转换、迟到结果、转换和资源释放使用确定性单元测试。
- FakeCamera 必须可脚本化控制初始化成功/失败、完整帧、阻塞捕获、停止后迟到结果、采集失败、转换失败和关闭失败，并提供明确处理屏障。
- 竞争测试按 Actor 邮箱实际处理顺序注入，不以发送时间、随机 sleep 或重复运行概率推断结果。
- 资源测试使用 `Arc::strong_count`、`Weak`、drop 探针或测试收据，不向生产 Frame 增加析构副作用。
- 预期 panic 必须隔离在线程或 Tokio 任务中，不能污染其他测试。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：实现 Latest Frame Store 和预览引用槽

**目标**

建立初始为空、单写多读、只保存一帧且不等待消费者的原子最新值边界。

**文件范围**

- `Cargo.toml`
- `Cargo.lock`
- `src/frame_store.rs`
- 对应单元测试

**实现要求**

1. 增加固定版本的 `arc-swap` 直接依赖；不得借机调整其他依赖或 feature。
2. 工厂返回唯一、不可克隆 Writer 和可克隆 Reader；两者共享同一个 `ArcSwapOption<Frame>`。
3. 初始读取返回 `None`；`publish(Arc<Frame>)` 原子替换旧引用；`latest()` 返回独立共享引用；`clear()` 写入 None。
4. Writer API 与 Reader API 分离。Reader 不得取得发布或清空能力。
5. 实现无 iced 依赖的 `PreviewFrameSlot`，最多保存一个预览引用，并按 frame_id 替换、复用或清空。
6. 测试覆盖初始为空、新帧替换、多次快速发布只读到最新、旧消费者引用不变、清空只释放 Store 引用和 PreviewFrameSlot 的三种刷新结果。
7. 不实现订阅帧历史、通知队列、阻塞等待下一帧或 AppViewSnapshot 接入。

**验证**

```bash
cargo fmt --check
cargo test --lib frame_store
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Store 在结构上最多持有一个 Frame；
- 写入能力与只读能力分离；
- 替换和清空不影响其他共享引用；
- 预览基础最多持有一个本地引用。

### 步骤 2：建立 Camera 协议、适配接口、转换边界和 FakeCamera

**目标**

定义后续 Actor 与生产适配共同依赖的封闭协议和 SDK 无关采集边界，并提供可控测试设备。

**文件范围**

- `src/camera.rs`，允许替换为 `src/camera/mod.rs`
- `src/camera/message.rs`
- `src/camera/adapter.rs`
- `src/camera/fake.rs`
- `src/lib.rs`，仅限模块导出调整
- 对应单元测试

**实现要求**

1. 定义 `CameraActorProjection::{NotStarted, Capturing, Stopping, Stopped}`。
2. 定义 Start 响应 `CameraCapturing | CameraStartRejected(RestartNotSupported)` 和 Stop 响应 `CameraWasNotStarted | CameraStopped`；可靠响应句柄留在 Actor 邮箱封装中，不进入投影。
3. 定义只由 Camera Actor 使用的设备工厂和设备接口，覆盖初始化/启动、阻塞取得下一幅完整图像、停止/关闭。
4. SDK 无关采集结果只包含合法 captured_at 候选、宽、高和应用拥有的紧凑 RGB8 Vec；不包含 nokhwa 类型、借用、设备对象或裸 SDK 缓冲区。
5. 时间回调必须可证明在完整采集结果后、转换和复制前调用一次。UTC 失败必须作为致命采集错误返回 Actor。
6. 实现 checked 的 RGB/BGR、带行跨度 RGB/BGR 到紧凑 RGB8 的内部转换；拒绝零尺寸、超尺寸、长度不足、非法 stride、乘法溢出和不完整行，不返回部分结果。
7. FakeCamera 使用脚本和处理屏障控制初始化、帧、阻塞、迟到结果、失败及关闭；不依赖真实设备或 sleep。
8. 测试覆盖协议封闭性、RGB/BGR 通道、行填充、输入缓冲区后续修改不影响结果、UTC 调用顺序和次数、各类转换失败不产生候选 Frame。
9. 不实现 Actor 状态机、Store 发布或 nokhwa 生产设备。

**验证**

```bash
cargo fmt --check
cargo test --lib camera::message
cargo test --lib camera::adapter
cargo test --lib camera::fake
cargo clippy --all-targets --all-features -- -D warnings
```

如果实际测试模块路径不同，Worker 必须报告等价命令和原因。

**完成条件**

- 纯协议、可靠响应值和投影明确分离；
- SDK 类型不能越过适配边界；
- FakeCamera 能确定性控制 Actor 后续所需的全部正常与故障输入；
- 转换只产生完整紧凑 RGB8 或明确失败。

### 步骤 3：实现 Camera Actor 启动、采集和 Frame 发布

**目标**

建立 Camera Actor 的唯一串行状态所有权，完成 NotStarted 启动、独立阻塞采集、规范 Frame 构造和 Capturing 发布闭环。

**文件范围**

- `src/camera/actor.rs`
- `src/camera/mod.rs`
- `src/camera/message.rs`，仅限 Actor 邮箱内部封装
- `src/camera/adapter.rs`，仅限线程交付封装
- `src/frame_store.rs`，仅限 Writer 移交所需接口调整
- 对应 Actor 单元测试

**实现要求**

1. 建立 Camera Actor client、统一有界可靠邮箱、Tokio Actor 驱动、watch 投影和受监管完成句柄。
2. Actor spawn 时取得唯一 LatestFrameWriter、设备工厂、`Arc<dyn UtcClock>` 和 FrameIdGenerator；不得取得 Reader、GUI 或 Inspection 能力。
3. NotStarted 中 Start 在具名专用 OS 线程初始化并启动设备。Actor 异步等待启动边界，不阻塞 Tokio 线程；成功后提交 Capturing、发布投影并响应 CameraCapturing，不等待首帧。
4. 采集线程循环调用阻塞设备接口，每次最多向 Actor 邮箱交付一个完整 SDK 无关结果。不得建立无界帧队列。
5. Capturing 中按“验证 Rgb8Image → 分配 FrameId → 构造不可变 Frame → Arc 发布”的顺序处理；失败前后均不得发布部分 Frame。
6. FrameId 只按发布顺序递增；captured_at 不参与排序。UTC 回拨测试仍必须得到递增 frame_id。
7. Start 初始化失败、UTC 失败、转换/复制失败、Frame 构造失败、FrameId 耗尽、线程 panic 和可靠交付失败均使受监管 Actor 进入 panic，不发布替代帧或 Error 投影。
8. 测试覆盖 Start 成功不等待首帧、Actor/Tokio 与采集线程身份分离、首帧及连续帧发布、FrameId 唯一递增、UTC 回拨、规范 Frame 字段、Store 只暴露最新帧和 SDK 输入修改不影响已发布 Frame。
9. Capturing 中重复 Start 直接 panic；停止流程留到步骤 4，但状态和资源结构必须允许无第二设备地转入 Stopping。

**验证**

```bash
cargo fmt --check
cargo test --lib camera::actor::tests::start
cargo test --lib camera::actor::tests::capture
cargo test --lib frame_store
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Camera Actor 是状态、设备和 Store Writer 的唯一所有者；
- CameraCapturing 返回不等待首帧；
- 阻塞 SDK 工作不占用 Tokio、GUI、Inspection Worker 或 Actor 串行处理线程；
- 只有完整不可变 Frame 可见。

### 步骤 4：实现停止、迟到结果、重复请求和线程退出确认

**目标**

完成 Camera Actor 全状态表，保证进入 Stopping 后不再发布，并使 CameraStopped 可靠证明设备关闭和采集线程退出。

**文件范围**

- `src/camera/actor.rs`
- `src/camera/message.rs`
- `src/camera/adapter.rs`
- `src/camera/fake.rs`
- 对应 Actor 停止和故障测试

**实现要求**

1. NotStarted 中 Stop 返回 CameraWasNotStarted，状态与投影不变。
2. Capturing 中首次 Stop 先提交 Stopping、发布投影，再设置唯一停止信号并保存响应等待者。
3. Stopping 中重复 Stop 只附着同一流程；不得重复设置信号、关闭设备、创建线程或延长截止。
4. 采集线程在阻塞读取前后检查停止信号，在同一线程结束循环并关闭设备，只发送一次关闭完成结果。
5. Stopping/Stopped 中处理迟到采集结果时整体丢弃，不构造 Frame、不分配 FrameId、不更新 Store。
6. Actor 必须在设备关闭成功、采集循环终止且专用线程经非 Tokio 阻塞 join 边界确认退出后，提交 Stopped、发布投影并完成全部 Stop 响应。
7. Stopped 中重复 Stop 幂等返回 CameraStopped；Stopped 中 Start 返回 RestartNotSupported；Capturing/Stopping 中 Start 直接 panic。
8. 初始化、采集、关闭、线程退出或通信失败均直接 panic。失败不得发布 Stopped 或完成 CameraStopped。
9. 测试覆盖 Stop 的全部状态组合、两个及以上附着等待者、关闭只执行一次、阻塞捕获释放、Stopping 后迟到结果、Stopped 后注入结果、不可重启和投影不能替代响应。
10. 测试证明 Stopping 后不增加 Store 中 frame_id；停止不使 Store 最后一帧或外部旧 Frame 引用失效。

**验证**

```bash
cargo fmt --check
cargo test --lib camera::actor::tests::stop
cargo test --lib camera::actor::tests::failures
cargo test --lib camera::fake
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- Camera Actor 状态表完整；
- Stopping 提交后绝不发布；
- 重复停止不重复关闭；
- CameraStopped 证明设备资源和采集线程已结束。

### 步骤 5：实现固定 nokhwa 生产适配

**目标**

把阶段 1 已验证的目标设备和模式接入 Camera Actor 专用适配边界，不扩展设备选择或格式协商范围。

**文件范围**

- `src/camera/nokhwa_adapter.rs`
- `src/camera/mod.rs`
- `src/camera/adapter.rs`，仅限生产实现所需非 SDK 接口调整
- `Cargo.toml`、`Cargo.lock`，仅在现有 nokhwa feature 确有缺口时调整
- 对应无硬件单元测试

**实现要求**

1. 固定设备索引 0、Video4Linux 后端、MJPEG、1280 × 720、30 fps；不得扫描后选择、自动回退或读取 `data/camera.yaml`。
2. 初始化时请求精确格式，验证实际格式完全相同，再打开流。任何不一致作为初始化致命错误。
3. 每次 `camera.frame()` 完整返回后立即通过注入边界读取一次 UTC，再执行 `RgbFormat` 解码和应用所有内存复制。
4. 验证 Buffer 源格式、源尺寸、解码尺寸和紧凑 RGB8长度。任何变化或不一致作为采集致命错误。
5. SDK `Camera`、`Buffer`、FourCC、RequestedFormat 和解码图像不得离开本模块；返回前不得保留 SDK 借用。
6. 关闭仅执行一次：开放流时调用 `stop_stream`，随后释放 Camera。关闭错误不得转换为成功。
7. 使用纯函数或工厂配置测试固定选择值、精确格式检查、checked 长度和错误映射；本步骤自动测试不得打开 `/dev/video0`。
8. 保留阶段 1 的 `camera_probe`，除非生产适配抽取共享的无副作用常量确有必要；不得把探针变成运行时配置来源。

**验证**

```bash
cargo fmt --check
cargo test --lib camera::nokhwa_adapter
cargo check -p true-strike-tools --features camera-probe --bin camera-probe
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 生产适配可由 Camera Actor 工厂创建；
- 设备、后端和模式固定且经过实际格式验证；
- nokhwa 类型和缓冲区生命周期完全封闭；
- 无硬件自动测试不会访问设备。

### 步骤 6：补齐确定性状态、竞争、转换和资源测试

**目标**

用 FakeCamera、显式邮箱顺序和资源证据覆盖阶段 5 自动化验收矩阵。

**文件范围**

- `src/camera/` 中的模块测试
- `src/frame_store.rs` 中的模块测试
- `tests/support/`，仅限 Camera 阶段通用测试工具
- `tests/camera_actor.rs` 或等价阶段集成测试
- 仅限修复测试暴露问题所需的阶段 5 源码

**实现要求**

1. 覆盖 Camera Actor 的完整状态表和 Start/Stop 响应矩阵。
2. 覆盖采集结果先于 Stop、Stop 先于采集结果、多个结果快速到达、关闭完成与重复 Stop 的明确处理顺序。
3. 竞争样例使用统一邮箱和处理屏障，不依赖真实 sleep、发送时间或线程调度概率。
4. 覆盖初始化、UTC、采集、RGB/BGR/行填充转换、规范构造、关闭和线程 panic 的致命路径，证明失败不发布部分 Frame 或伪造成功响应。
5. 覆盖输入缓冲区复用、Store 替换、Store 清空、外部消费者、PreviewFrameSlot 与停止后的共享引用存活。
6. 使用 Arc/Weak/drop 探针证明 Store 最多持有一帧、预览最多持有一帧、迟到结果和失败候选释放、清空只释放 Store 引用。
7. 证明快速生产和慢读取只跳帧并读取最新值，不形成消费确认或待处理历史。
8. 证明 Actor projection 只包含纯状态，不含设备、Frame、Store Writer、线程句柄、响应句柄或错误恢复状态。
9. 不接入 GUI、App Controller、Inspection Actor 或完整关机协调。

**验证**

```bash
cargo fmt --check
cargo test --lib frame_store
cargo test --lib camera
cargo test --test camera_actor
cargo clippy --all-targets --all-features -- -D warnings
```

如果没有单独集成测试目标，Worker 必须报告由等价 crate 内集成测试覆盖的原因和命令。

**完成条件**

- 状态表、竞争矩阵、转换矩阵和资源矩阵均有确定性证据；
- 测试不依赖真实设备或不稳定 sleep；
- Store 和预览不积压 Frame；
- 所有致命错误边界未被降级。

### 步骤 7：准备目标硬件验收工具

**目标**

提供可重复的命令行硬件验收入口，收集连续采集、慢读取、停止释放和已知颜色检查所需数据，但不代替用户执行手工验收。

**文件范围**

- `examples/camera_stage5_verify.rs`
- `src/camera/`，仅限生产组合所需最小公开构造边界
- 根 `README.md`，仅限新增阶段 5 硬件验收命令说明
- 对应无硬件构建测试

**实现要求**

1. 验收工具必须使用正式 Latest Frame Store、Camera Actor 和 nokhwa 适配，不得复制另一套采集循环。
2. 工具固定运行 `/dev/video0` 和批准模式，默认连续采集 10 分钟；允许命令行缩短时长仅用于冒烟，最终记录必须使用默认时长。
3. 工具以明显慢于 30 fps 的固定节奏读取 Store，记录读取次数、观察到的 frame_id 跳跃、首末 frame_id 和 Store 当前强引用信息；不得逐帧排队或保存历史。
4. 停止时记录 Stop 请求至 CameraStopped 的单调耗时，确认小于固定 10 秒 Camera 停止截止，并在退出前完成 Actor/线程监管边界。
5. 工具保存最后一帧为 PPM 或其他不引入新依赖的无损格式，供用户确认红、绿、蓝通道和图像方向。该检查不是色彩标定。
6. 工具退出后提示用户再次顺序运行，以验证设备可重新打开；同一进程内不得重启已 Stopped 的 Actor。
7. 无硬件自动验证仅检查构建、Clippy 和参数解析；不得在 CI 或 Worker 自动测试中打开设备。
8. 本步骤不得宣称硬件、图像或 GUI 手工验收已通过。

**验证**

```bash
cargo fmt --check
cargo check -p true-strike-tools --features camera-verification --bin camera-verification
cargo clippy -p true-strike-tools --features camera-verification --bin camera-verification -- -D warnings
cargo test --lib camera
```

**完成条件**

- 用户可以用单一命令执行阶段 5 目标硬件验收；
- 工具使用正式组件边界；
- 无硬件质量门禁不访问 `/dev/video0`；
- 尚未执行的手工结果没有被写成通过。

### 步骤 8：用户手工硬件验收、阶段集成验收与验证记录

**目标**

在目标环境完成硬件手工检查，执行项目级自动门禁，并记录阶段 5 的实际证据。

**文件范围**

- `docs/plan/v1/exec/05-camera-and-frame-store-verification.md`
- 仅限修复阶段 5 验收问题所需的阶段 5 源码、测试或验收工具

**执行要求**

1. 主智能体必须先联系用户，请用户在目标 Wayland/摄像头环境顺序执行两次：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo run -p true-strike-tools --features camera-verification --bin camera-verification
```

2. 用户必须返回两次运行的完整输出，并手工查看保存图像，确认已知红、绿、蓝目标通道正确、图像方向正确。若涉及 GUI 窗口或 GUI 预览，必须由用户手工测试；本阶段默认不启动 GUI。
3. 每次默认 10 分钟运行必须证明持续采集、慢读取存在 frame_id 跳跃、Store 无历史队列、停止耗时小于 10 秒、CameraStopped 后不再发布。第二次运行证明前一次正常释放设备。
4. 用户未执行、输出不完整、颜色/方向不确定、设备忙、停止超时或任一运行失败时，不得把目标硬件验收标记为通过；记录为阻塞项并停止阶段收尾。
5. 自动集成验收必须覆盖 FakeCamera 的 Start → Capturing → 多帧替换 → Stop → Stopping → Stopped 闭环，以及迟到结果丢弃、失败路径和资源释放。
6. 验证记录逐项对应 `05-camera-and-frame-store.md` 的实施范围、测试要求、交付物和完成标准，只记录实际命令、实际结果、用户返回证据、偏差、阻塞项和残余风险。
7. 不修改核心规约、阶段计划原文或既有阶段验证记录。

**自动验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因，不得伪造 Nix 结果。硬件手工验收不能由 FakeCamera、旧阶段 1 记录或自动构建结果替代。

**完成条件**

- 两次目标硬件默认时长运行和已知颜色/方向手工检查均有用户返回证据；
- Camera 停止耗时小于固定截止，进程退出后设备可再次打开；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录完整且只陈述实际证据；
- 未引入正式 GUI、App Controller 流程、摄像头恢复或 v1 外能力。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读本计划对应步骤及列出的相关规约。除非步骤明确允许，不得修改核心规约、其他阶段计划、既有验证记录或无关依赖。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约与本计划已批准决策冲突；
- 需要新增未定义的 Camera 状态、恢复策略、默认回退、重试或业务错误；
- 无法保持 Camera Actor 为设备、状态和 Store 写入能力的唯一所有者；
- nokhwa 类型、Buffer 借用或源格式必须暴露给 GUI、App Controller、Inspection Core 或 Store；
- 无法在完整图像取得后、转换和复制前读取一次 UTC；
- CameraCapturing 必须等待首帧才能响应；
- 进入 Stopping 后仍必须发布 Frame；
- 必须使用无界帧队列、消费者确认或等待 GUI/检查读取方；
- 必须从第二线程并发访问设备、强制终止采集线程或伪造 CameraStopped；
- 目标设备无法在固定 10 秒截止内停止；
- 可靠 Start/Stop 响应只能通过 projection 实现；
- 初始化、采集、转换、关闭或线程故障只能降级为可恢复 Error；
- 自动测试必须访问真实设备、依赖随机 sleep 或启动 GUI；
- GUI 或硬件手工验证成为当前步骤的完成条件；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差和关键状态/资源边界。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: add latest frame store`
2. `feat: define camera adapter boundary`
3. `feat: publish captured frames from camera actor`
4. `feat: stop camera actor safely`
5. `feat: add fixed nokhwa camera adapter`
6. `test: cover camera actor races and resources`
7. `test: add camera hardware verification tool`
8. `test: verify stage-five camera pipeline`

## 7. 最终验收

必须同时满足：

- Latest Frame Store 初始为空，只有 Camera Actor 持有唯一 Writer，Reader 只能取得最新独立共享引用；
- Store 和 PreviewFrameSlot 各自最多持有一个 Frame，不建立帧历史或待消费队列；
- 新帧替换和 Store 清空只释放当前持有者引用，不修改旧 Frame 或使其他持有者失效；
- Camera SDK、设备和 Buffer 只存在于专用采集线程及 adapter 边界；
- 目标设备、Video4Linux 后端、MJPEG 1280 × 720 @ 30 fps 固定且不隐式回退；
- 每次成功采集在完整 SDK 图像取得后、转换和复制前读取一次合法 UTC；
- RGB、BGR、行填充和目标 MJPEG 解码最终形成受检紧凑 RGB8，SDK 缓冲区复用不影响已发布 Frame；
- FrameId 在单次应用运行中唯一且按发布顺序不复用，captured_at 不用于排序；
- Camera Actor 状态严格为 NotStarted、Capturing、Stopping、Stopped，没有 Starting 或可恢复 Error 内部状态；
- CameraCapturing 表示设备已初始化、采集循环已启动且 Actor 已提交 Capturing，不等待首帧；
- Camera Actor 的 Start/Stop 状态表、重复停止附着、Stopped 不可重启和可靠响应符合规约；
- 阻塞采集不占用 GUI、App Controller、Inspection Worker、Actor 串行处理或 Tokio 工作线程；
- Actor 进入 Stopping 后不再发布，迟到结果不构造 Frame、不分配 FrameId、不更新 Store；
- CameraStopped 只在设备关闭、采集循环停止和专用线程退出后完成；
- 初始化、UTC、采集、转换、复制、关闭、通信和线程失败直接进入受监管 panic，不发布部分 Frame、Error 投影或伪造成功；
- FakeCamera 自动测试覆盖可控帧、阻塞、迟到结果和全部规定故障；关键竞争不依赖真实 sleep；
- 两次目标硬件默认 10 分钟连续采集、慢读取、停止释放和已知颜色/方向检查取得用户证据；
- Camera 停止耗时小于固定 10 秒截止，第一次进程退出后第二次可重新打开设备；
- 未实现正式 GUI 预览、App Controller 完整流程、多摄像头、自动重试、故障恢复或帧历史；
- GUI 测试如成为必要条件，已停止自动执行并联系用户手工测试；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
