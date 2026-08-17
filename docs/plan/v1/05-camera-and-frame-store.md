# 阶段 5：摄像头与 Latest Frame Store

## 1. 阶段目标

实现 Camera Actor、Camera SDK 适配和 Latest Frame Store，使系统能够持续采集单摄像头图像，完整复制为规范不可变 Frame，并以不积压、不等待消费者的方式发布最新帧。

## 2. 前置条件

- 阶段 1 已验证目标摄像头、后端和源像素格式；
- 阶段 2 的 Rgb8Image、Frame、UtcTimestamp 和 FrameId 已完成；
- 阶段 4 已建立可靠控制消息与最新值投影的实现模式；
- 应用级最大图像尺寸已确定。

## 3. 实施范围

### 3.1 Latest Frame Store

- [ ] 在 Camera Actor 启动前创建初始为空的 Store。
- [ ] Camera Actor 是唯一写入者；GUI 和 App Controller 只取得只读句柄。
- [ ] Store 只持有一个 `Shared<Frame>`。
- [ ] 发布新帧时原子替换 Store 自身的旧引用。
- [ ] 读取时返回读取边界上最新 Frame 的独立共享引用；无帧时明确返回 None。
- [ ] 替换不得修改旧 Frame、等待消费者或建立待消费队列。
- [ ] 提供关机资源释放阶段的清空能力，但不使其他持有者引用失效。

### 3.2 Camera SDK 边界抽象

- [ ] 定义只由 Camera Actor 使用的设备适配接口。
- [ ] 实现 nokhwa 适配，明确设备选择、格式协商和分辨率策略。
- [ ] SDK 原始缓冲区和格式不得越过适配边界。
- [ ] 为自动化测试实现 FakeCamera，可控制帧、阻塞、迟到结果和失败。
- [ ] 不向 GUI 或 App Controller 暴露设备对象和单帧请求 API。

### 3.3 采集到规范 Frame 的转换

每次成功采集严格执行：

- [ ] 取得一幅完整 SDK 图像；
- [ ] 读取一次合法业务 UTC 时间作为 captured_at；
- [ ] 将 Bayer、BGR、填充行或其他源格式转换为紧凑 RGB8；
- [ ] 在 SDK 复用缓冲区前完整复制到应用拥有内存；
- [ ] 通过受检构造器形成 Rgb8Image；
- [ ] 分配单次运行唯一且不复用的 FrameId；
- [ ] 构造不可变 Frame 后再发布共享引用；
- [ ] 任一步骤失败不得发布部分 Frame。

Frame 排序只使用 frame_id，不使用可能回拨的 captured_at。

### 3.4 Camera Actor 状态机

- [ ] 实现 NotStarted、Capturing、Stopping、Stopped。
- [ ] NotStarted 中 StartCamera 初始化设备并启动独立采集环境。
- [ ] CameraCapturing 响应表示已进入 Capturing，但不等待首帧。
- [ ] Capturing 跨所有业务模式持续采集。
- [ ] StopCamera 使 Capturing 先提交 Stopping，再停止发布、结束循环并关闭 SDK。
- [ ] Stopping 中重复停止附着同一流程；Stopped 中重复停止幂等确认。
- [ ] Stopping/Stopped 中迟到采集结果整体丢弃，不更新 Store。
- [ ] Stopped 后拒绝重新启动，返回 RestartNotSupported。
- [ ] Capturing/Stopping 中重复 StartCamera 视为内部协议错误。
- [ ] 初始化、采集、转换、复制和关闭失败按 v1 直接进入致命错误路径。

### 3.5 阻塞采集执行边界

- [ ] 阻塞 SDK 调用在独立执行环境中运行。
- [ ] 采集不占用 GUI 线程、App Controller 串行处理边界或 Inspection Worker。
- [ ] Camera Actor 不等待 Store、GUI 或检查消费者。
- [ ] 停止请求能够使采集循环退出并进入设备关闭流程。
- [ ] 明确处理 SDK 阻塞读取的唤醒或停止方式，并在目标设备验证停止时限。

### 3.6 Camera 状态投影

- [ ] 发布 NotStarted、Capturing、Stopping、Stopped 的不可变最新值投影。
- [ ] 投影采用替换式最新值语义，不用于证明 Start/Stop 请求完成。
- [ ] GUI 的 Starting 状态留给 App Controller 根据 ApplicationLifecycle 与 Actor 投影组合。
- [ ] v1 不增加可恢复 Error 状态。

### 3.7 预览读取基础

- [ ] 提供 GUI 可按刷新节奏调用的最新帧读取边界。
- [ ] 读取方最多维护一个当前预览引用。
- [ ] frame_id 变化时替换引用；未变化时可复用已有引用。
- [ ] Store 为空时释放本地预览并展示无帧状态。
- [ ] 不把高频 Frame 放入 AppViewSnapshot。

正式 iced 预览控件和模式界面在阶段 6 集成。

## 4. 测试要求

### 4.1 Store 单元测试

- [ ] 初始无帧；
- [ ] 新帧替换旧帧；
- [ ] 旧 Frame 被消费者持有时内容和存活不受替换影响；
- [ ] 多次快速发布后 Store 只暴露最新一帧；
- [ ] 清空只释放 Store 自身引用。

### 4.2 FakeCamera 状态测试

- [ ] Start 成功且不等待首帧；
- [ ] Stop 的全部状态组合；
- [ ] Stopping 后迟到结果不发布；
- [ ] Stopped 后不可重启；
- [ ] 初始化、采集和关闭失败进入致命路径；
- [ ] FrameId 唯一且发布顺序稳定。

### 4.3 转换测试

- [ ] RGB、BGR 和实际目标源格式的通道正确；
- [ ] 行填充不会进入规范图像；
- [ ] SDK 缓冲区后续修改不影响已发布 Frame；
- [ ] 超尺寸、长度不符和转换失败不发布部分 Frame；
- [ ] captured_at 在规定边界读取并保持合法。

### 4.4 目标硬件验收

- [ ] 长时间连续采集无帧队列增长；
- [ ] GUI/测试读取慢于采集时不会反压摄像头；
- [ ] 多次启动进程和正常停止均能释放设备；
- [ ] Camera 停止时间满足阶段 8 关机截止配置的依据；
- [ ] 已知色块确认通道和方向正确。

## 5. 交付物

- Latest Frame Store；
- Camera SDK 抽象、FakeCamera 和 nokhwa 适配；
- 规范 Frame 转换边界；
- Camera Actor 状态机、控制响应和投影；
- 自动化测试与目标硬件验证记录。

## 6. 完成标准

- 应用可以持续发布完整不可变 Frame；
- GUI 和检查读取不会阻塞采集，也不会积压帧；
- SDK 缓冲区生命周期与 Frame 完全隔离；
- Camera Actor 进入 Stopping 后不再发布；
- 目标摄像头能够稳定运行并在规定方式下停止释放。

## 7. 非目标

- 不实现多摄像头或摄像头选择界面；
- 不实现采集故障恢复和自动重启；
- 不在 GUI 中直接访问摄像头；
- 不把 Frame 存入数据库或历史队列；
- 不实现 App Controller 的完整启动和关机流程。

## 8. 主要参考规约

- `docs/core/Contract/FrameFormat.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Architecture.md`
