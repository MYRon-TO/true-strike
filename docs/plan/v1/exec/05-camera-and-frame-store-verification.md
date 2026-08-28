# 阶段 5：摄像头与 Latest Frame Store 验证记录

## 1. 验证范围与边界

本记录对应 `05-camera-and-frame-store.md` 的实施范围、测试要求、交付物和完成标准，并执行阶段 5 执行计划步骤 8。

硬件证据来自用户在已经进入 `nix-shell-env` 的目标 shell 中顺序直接执行的两次 `cargo run --example camera_stage5_verify`。两次均使用默认 600 秒时长；没有使用外层 `env -u LD_LIBRARY_PATH nix develop --command` 包装。项目级自动门禁则由本步骤按执行计划所列 Nix 命令执行。没有启动 GUI，也没有实现 App Controller、摄像头恢复、多摄像头或帧历史。

## 2. 目标硬件手工验收

### 2.1 两次顺序运行的用户返回证据

| 项目 | 第一次运行 | 第二次运行 |
| --- | --- | --- |
| 实际命令环境 | 已进入 `nix-shell-env` 的 shell 内直接运行 `cargo run --example camera_stage5_verify` | 同左，第一次进程正常退出后顺序运行 |
| 默认采集时长 | 600 秒 | 600 秒 |
| 慢读取次数 | 1198 | 1198 |
| 不同 frame_id 数 | 1197 | 1197 |
| 跳过 frame_id 数 | 16787 | 16787 |
| 首个 frame_id | `Some(15)` | `Some(15)` |
| 末个 frame_id | `Some(17998)` | `Some(17998)` |
| Store 当前 Frame 强引用数 | 2 | 2 |
| 观察到的当前 Frame 最大强引用数 | 2 | 2 |
| Stop 至 CameraStopped | 70 ms | 80 ms |
| PPM | 正常保存 | 正常保存 |
| 退出/再次打开 | 正常退出 | 第一次退出后设备可再次打开并完成第二次运行 |

两次各约观察 18,000 个发布序号范围，而慢读取仅 1198 次；不同观察值为 1197，且跳过 16787 个 frame_id。这证明慢读取只观察最新值并允许跳帧，没有逐帧消费确认。当前 Frame 的 Store/读取临时引用强引用数为 2，观察到的最大值也为 2，没有随运行时间形成 Frame 历史引用增长。

两次 CameraStopped 分别在 70 ms 和 80 ms 后返回，均远小于固定 10 秒截止。第二次顺序运行成功打开同一固定设备，证明第一次进程退出前已释放设备。验收工具在 CameraStopped 后完成受监管边界并正常退出；Stopping 后不发布和迟到结果丢弃另由确定性 Actor 自动测试覆盖。

### 2.2 已知颜色与方向

用户明确选择手工检查结果 A：两次保存的 PPM 均确认红、绿、蓝通道正确，没有 R/B 颠倒；图像方向正确，没有上下或左右翻转。该结果是定性通道和方向检查，不是色彩标定。

目标硬件手工验收通过。

## 3. 阶段验收矩阵

| 阶段范围/要求 | 实际证据 | 结果 |
| --- | --- | --- |
| Store 初始为空、唯一 Writer、Reader 只读且原子替换最新 Frame | `frame_store` 的初始、替换、快速发布、清空及引用测试 | 通过 |
| Store 与 PreviewFrameSlot 各最多持有一帧，旧消费者引用不失效 | `store_and_preview_each_retain_at_most_one_frame`、`replacement_does_not_change_an_old_consumer_reference`、`clear_releases_only_the_store_reference` | 通过 |
| SDK 边界封闭；FakeCamera 可控帧、阻塞、迟到和故障 | `camera::adapter`、`camera::fake` 与 `camera::nokhwa_adapter` 测试 | 通过 |
| 固定设备 0、Video4Linux、MJPEG 1280 × 720 @ 30 fps，无回退 | `fixed_selection_is_device_zero_v4l2_mjpeg_1280x720_at_30_fps`；两次目标设备运行 | 通过 |
| 完整图像后读取一次 UTC，再转换/复制；紧凑 RGB8 与缓冲区隔离 | `capture_reads_utc_once_after_complete_image_and_before_conversion`、转换矩阵及 source ownership 测试 | 通过 |
| FrameId 按发布顺序唯一，不以 UTC 排序；只发布完整不可变 Frame | `publishes_canonical_latest_frames_with_ids_independent_of_utc_order` 及失败路径测试 | 通过 |
| Actor 仅有 NotStarted/Capturing/Stopping/Stopped；Start 不等首帧 | 协议封闭测试、`succeeds_without_waiting_for_first_frame_and_runs_off_tokio` | 通过 |
| Stop 全状态、重复 Stop 附着、Stopped 不可重启 | `covers_all_states_and_attaches_waiters_until_close_and_join` | 通过 |
| 阻塞采集在专用线程且 Actor 前不形成结果队列 | start 线程身份测试、`capture_thread_waits_for_actor_processing_before_next_capture` | 通过 |
| Stopping 后不发布，迟到结果丢弃；CameraStopped 只在关闭与 join 后完成 | stop/failure 确定性测试；硬件停止为 70 ms、80 ms | 通过 |
| 初始化、UTC、采集、转换、关闭和线程故障均为 fatal，不伪造成功 | `camera::actor::tests::failures` 全组及 FakeCamera 故障脚本；满邮箱初始化失败回归测试证明 join 不依赖完成事件入队 | 通过 |
| 慢读取不反压且无历史增长 | 两次各 1198 reads、1197 distinct、16787 skipped；strong_count 当前/最大均为 2 | 通过 |
| 连续采集、停止释放、进程再次打开设备 | 两次顺序默认 600 秒运行；第二次成功；CameraStopped 均小于 10 秒 | 通过 |
| 目标 MJPEG 的 RGB 通道与方向 | 用户检查两次 PPM：RGB 正确、无 R/B 颠倒、无上下或左右翻转 | 通过 |
| 正式 GUI、完整 App Controller、多摄像头、恢复、重试、帧历史均不在本阶段 | 本步骤仅新增验证记录；未改源码 | 通过 |

## 4. 交付物与完成标准核对

- Latest Frame Store、只读边界和预览单引用槽已由 Store 测试和硬件慢读取证据验证。
- Camera SDK 抽象、FakeCamera、固定 nokhwa 适配、规范转换边界、Camera Actor 协议/状态机/投影均由 153 项库测试中的对应 Camera/Store 测试覆盖。
- FakeCamera 的 Start → Capturing → 多帧替换 → Stop → Stopping → Stopped 闭环、迟到结果、失败路径和资源释放由 Actor、FakeCamera 和 Store 确定性测试覆盖；外部 `tests/camera_actor.rs` 另覆盖 NotStarted Stop 不分配设备资源。
- `initialization_failure_panics_when_control_messages_fill_mailbox` 使用初始化进入/释放屏障，在 Actor 等待初始化时确定性填满容量 2 的统一邮箱；初始化失败不再发送依赖 Actor 消费的 CaptureThreadFinished，Actor 完成 join 后进入 fatal panic。测试不以 sleep 排列竞争，仅以 1 秒 timeout 作为死锁失败上限。
- 两次目标硬件运行均持续 600 秒并正常停止；慢读取大量跳帧而引用数不增长；第二次成功重新打开设备；用户完成两幅 PPM 的颜色和方向检查。
- 应用能够持续发布完整不可变 Frame；读取不阻塞采集且不积压；SDK 缓冲区与 Frame 隔离；Stopping 后不发布；目标摄像头按固定截止停止并释放。阶段 5 完成标准全部通过。

## 5. 自动验证命令与实际结果

| 命令 | 实际结果 |
| --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过；退出码 0，无输出 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过；退出码 0，dev profile 完成，无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过；退出码 0。库测试 153 项、集成测试 21 项、example 参数测试 3 项，共 177 项通过，0 失败、0 忽略；main 与其余 example 测试目标亦通过 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过；退出码 0，dev profile 完成 |
| `git diff --check` | 通过；退出码 0，无输出 |

五条要求命令均在本步骤实际执行。四条 Cargo 门禁使用计划指定的 `env -u LD_LIBRARY_PATH nix develop --command`；这与用户已经进入 `nix-shell-env` 后直接执行两次硬件命令的环境形式不同，二者没有混写。

## 6. 偏差、阻塞项、残余风险与范围确认

### 偏差

- 执行计划给出的硬件命令示例带外层 Nix 包装；用户实际在已经进入 `nix-shell-env` 的 shell 中直接运行 Cargo。本记录按实际命令环境记载，未伪造成包装命令。
- 自动集成闭环主要保留在 crate 内单元测试中，以避免为测试扩大生产公开 API；外部集成测试补充 NotStarted Stop 资源边界。全目标测试统一验证两者。
- 步骤 8 最终审查返工修复初始化失败时 CaptureThreadFinished 满邮箱发送与 Actor join 的循环等待；仅初始化失败跳过该冗余完成事件，成功启动、采集、正常停止及其他 fatal 完成事件仍沿用统一邮箱。

### 阻塞项

无。

### 残余风险

- 硬件证据绑定本次 `/dev/video0`、目标 Wayland 主机及用户观察的场景；没有据此声称对其他摄像头、驱动或主机有效。
- PPM 检查只证明用户观察到的 RGB 通道和方向正确，不构成曝光、白平衡、Gamma 或计量色彩标定。
- 硬件停止耗时仅代表两次本机运行（70 ms、80 ms）；SDK/驱动异常卡死仍按既定 fatal 路径处理，没有自动恢复。

### 范围与工作树

本步骤只新增 `docs/plan/v1/exec/05-camera-and-frame-store-verification.md`，未修改阶段 5 源码或测试，未修改核心规约、阶段计划原文或既有阶段验证记录。用户预存且未跟踪的 `docs/plan/v1/exec/05-camera-and-frame-store-execution.md` 保持未修改。未提交或暂存任何文件。
