# 阶段 1 执行计划：工程骨架与技术验证

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/01-foundation.md`。阶段目标是建立可扩展、可测试的 Rust 工程边界，并验证 iced、Tokio、阻塞工作和 `/dev/video0` 在当前目标环境中的集成方式。

本阶段不得实现正式业务闭环，不得实现 Camera Actor、Latest Frame Store、配置文件格式、算子、检查状态机、生产界面、编辑界面或完整关机流程。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Scope.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md` 中标识与业务 UTC 时间部分
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/FrameFormat.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/01-foundation.md`

规范优先级高于本计划。本计划只安排实现，不修改既有规约。

## 3. 已批准决策

### 3.1 目标环境与摄像头

- 当前开发机作为阶段 1 技术资格验证环境。
- 测试设备固定为 `/dev/video0`。
- 使用 nokhwa 的 Linux 原生后端枚举并打开该设备。
- 摄像头探针必须枚举支持模式，在可稳定采集并转换为紧凑 RGB8 的模式中选择：先按分辨率像素数降序，再按帧率降序；候选模式连续取得至少 30 幅完整帧且尺寸、缓冲区长度和转换均一致，才视为稳定。
- 记录设备、后端、源格式、分辨率、帧率、源行跨度或 SDK 可观察的等价信息、源通道顺序、RGB 转换方式及选择结果。
- 将稳定使用的摄像头信息持久化到 `data/camera.yaml`。该文件简要记录设备路径、设备标识、后端、枚举模式、最终模式、RGB 转换约定和验证时间；后续开发以此文件作为固定开发摄像头的环境事实，不在运行时读取它作为业务配置。
- `MAX_FRAME_WIDTH` 和 `MAX_FRAME_HEIGHT` 使用最终通过稳定性验证的选定模式尺寸。不得用未验证的占位尺寸作为阶段结论。

### 3.2 时间参数

采用偏保守的固定值：

- 检查执行超时：30 秒；
- 检查取消宽限期：10 秒；
- Camera 停止截止：10 秒；
- Inspection Worker 关闭截止：10 秒；
- Inspection Actor 关闭截止：10 秒。

这些值属于应用级固定部署配置，不从检查方案配置文件读取。验证记录必须说明阶段 1 仅完成运行边界和静态约束验证；后续算子资格验证若证明取消延迟要求更严格，必须在对应阶段重新审查取消宽限期。

### 3.3 工程边界

建立以下顶层职责边界，允许按 Rust 习惯使用子模块，但不得合并职责：

- `domain`：UTC 时间、单调时间、标识等纯领域基础类型；
- `config`：应用固定配置及其校验；
- `scheme`：Scheme Manager 边界占位，不实现配置格式；
- `inspection::core`、`inspection::worker`、`inspection::actor`：分别保留纯检查、阻塞执行和串行裁决边界；
- `camera`：摄像头边界；正式 Actor 留待阶段 5；
- `frame_store`：Latest Frame Store 边界占位；
- `app_controller`：应用状态唯一所有者边界占位；
- `gui`：iced 边界；
- `lifecycle`：启动和关机协调边界；
- `runtime`：异步运行时与阻塞任务调度适配；
- `tests/support`：集成测试替身、固定小图和临时文件工具。

`src/lib.rs` 是 library crate 入口；`src/main.rs` 只负责组合、日志初始化、固定配置校验和启动 GUI。纯领域模块不得依赖 iced、nokhwa、文件系统或 GUI。

### 3.4 技术验证代码

- iced/Tokio 验证代码放入独立 example；可复用的运行边界进入正式模块。
- 摄像头探针放入独立 example，不得伪装成 Camera Actor。
- example 不得定义替代 `AppState`、业务命令或正式消息协议。
- 技术验证完成后删除无复用价值的临时代码，只保留可重复运行的最小探针和验证记录。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须先运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：整理依赖并建立工程模块骨架

**目标**

将占位二进制工程拆分为 library/binary 结构，建立职责边界并清理明显超出 v1 的依赖。

**文件范围**

- `Cargo.toml`
- `Cargo.lock`
- `src/lib.rs`
- `src/main.rs`
- 上述第 3.3 节对应的模块入口文件
- `src/logging.rs`，如日志初始化独立成模块

**实现要求**

1. 建立全部模块边界；未到实现阶段的模块只写职责说明，不添加虚构业务类型或状态机。
2. 建立统一、幂等或明确只能初始化一次的 tracing 初始化入口；日志文本不得充当稳定错误类型。
3. `main.rs` 不再输出 `Hello, world!`，只保留应用组合入口；在后续步骤完成前允许使用可编译的最小启动函数。
4. 删除未使用的 OpenCV、imageproc、数据库、条形码等依赖。只有摄像头 RGB 转换确实需要时才保留 `image`。
5. 为阶段 2 严格 JSON 准备最小 `serde`/`serde_json` 依赖；增加测试临时目录所需的 dev dependency。
6. 收紧 Tokio、iced、nokhwa feature；只保留 Linux GUI、异步运行和原生摄像头验证所需能力。不得启用无关算法或硬件后端。
7. 不修改核心规约和阶段计划。

**验证**

```bash
cargo fmt --check
cargo check --lib
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- library 和 binary 均可编译；
- 模块依赖方向可从文件结构和 import 看出；
- 没有正式业务实现或无关依赖。

### 步骤 2：实现时间、标识和测试基础设施

**目标**

建立可替换的 UTC 时间、单调时间、计时器和运行期唯一标识生成边界。

**文件范围**

- `src/domain/` 下时间与标识模块
- `tests/support/`
- 对应单元测试或集成测试

**实现要求**

1. `UtcTimestamp` 包含 `unix_seconds: i64` 和合法的 `nanosecond: u32`，构造时拒绝 `nanosecond >= 1_000_000_000`。
2. 提供业务 UTC 时钟 trait 和系统实现。UTC 值只用于展示、记录和关联。
3. 提供进程内单调时钟与截止计时器边界。单调时间不得与 UTC 类型互换；截止计时器不得早于指定截止产生完成。
4. 提供可手动推进的测试时钟/计时器；并发测试不依赖真实 `sleep` 决定竞争结果。
5. 为 `ModeSessionId`、`InspectionId`、`FrameId` 和 `command_seq` 提供独立的顺序生成器。每类在单次运行中从 1 开始、严格递增、不复用；空间耗尽直接进入可测试的致命路径，不允许回绕。
6. 为测试提供受控设置“下一个值”的构造方式，以稳定制造末值和溢出场景；该入口不得用于生产组合。
7. 在 `tests/support` 提供紧凑 RGB 小图生成器，能够生成纯色及按坐标生成的已知像素；提供临时目录和 UTF-8 配置文件写入工具。测试工具不得进入生产状态所有权。

**验证**

```bash
cargo test --lib domain::
cargo test --test '*' --no-fail-fast
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- UTC 与单调时间由类型和测试明确隔离；
- 四类生成器覆盖顺序、独立性、末值和溢出；
- 可控计时器测试不使用真实睡眠进行裁决；
- 小图和临时文件工具可供后续阶段复用。

### 步骤 3：实现并运行 `/dev/video0` 摄像头探针

**目标**

验证 nokhwa 原生后端、目标摄像头、完整帧获取、RGB8 转换和资源释放，并产出可复查记录。

**文件范围**

- `examples/camera_probe.rs`
- 摄像头探针所需的最小 `src/camera/` 边界代码；不得实现 Actor
- `docs/plan/v1/exec/01-foundation-verification.md`
- `data/camera.yaml`
- `Cargo.toml`、`Cargo.lock`，仅当实际验证要求调整摄像头/image feature

**实现要求**

1. 探针显式接受并验证 `/dev/video0`；不得静默选择其他设备。
2. 枚举设备和模式，按第 3.1 节规则验证候选并选择模式。
3. 连续采集至少 30 帧；每帧必须完整，尺寸稳定，转换后的长度严格等于 `width × height × 3`，所有乘法检查溢出。
4. 转换结果必须为无 Alpha、无行填充的 R/G/B 交错紧凑字节。
5. 保存或打印少量确定性像素样本用于通道检查；不得把 SDK 原始缓冲区暴露为正式 Frame。
6. 正常退出前显式释放摄像头；同一命令至少重复运行 3 次，证明设备可重新打开且进程可退出。
7. 若 SDK 不公开实际源行跨度或通道顺序，记录可观察信息、SDK 转换契约及无法直接观察的字段，不得编造值。
8. 验证记录写明命令、设备、后端、所有候选、失败原因、最终模式、30 帧结果、RGB 布局检查和三次释放结果。
9. 创建 `data/camera.yaml`，以简洁 YAML 固化设备路径、设备标识、原生后端、成功枚举的模式、最终模式、输出 RGB8 布局、验证时间和验证状态。枚举模式使用结构化列表；未知信息写 `null`，不得猜测。该文件只记录开发环境事实，不引入运行时 YAML 解析依赖。
10. 本步骤只输出后续固定配置使用的已验证宽高，不提前修改固定配置实现。

**验证**

```bash
cargo run -p true-strike-tools --features camera-probe --bin camera-probe -- /dev/video0
cargo run -p true-strike-tools --features camera-probe --bin camera-probe -- /dev/video0
cargo run -p true-strike-tools --features camera-probe --bin camera-probe -- /dev/video0
cargo check -p true-strike-tools --features camera-probe --bin camera-probe
cargo clippy -p true-strike-tools --features camera-probe --bin camera-probe -- -D warnings
```

**手工检查**

使用已知彩色物体或明确的红、绿、蓝场景检查输出/保存的 RGB 图像，确认 R/B 未颠倒。结果写入验证记录。

**完成条件**

- `/dev/video0` 可重复打开、采集、转换和释放；
- 得到最终选定模式和经验证的最大宽高；
- `data/camera.yaml` 与实际枚举和验证结果一致；
- 探针没有成为正式 Camera Actor 的替代实现。

### 步骤 4：实现应用固定配置与启动校验

**目标**

根据步骤 3 的实际结果实现应用级固定配置，并在启动组合前完成校验。

**文件范围**

- `src/config/`
- `src/main.rs`
- 对应测试
- `docs/plan/v1/exec/01-foundation-verification.md`

**实现要求**

1. 固定配置至少包含两个帧尺寸上限和五个时间参数。
2. `MAX_FRAME_WIDTH`、`MAX_FRAME_HEIGHT` 必须等于步骤 3 最终选定模式的已验证宽高。
3. 五个时间参数使用第 3.2 节批准值。
4. 启动校验至少覆盖：宽高非零、时长非零、取消宽限期满足当前已知执行边界、`width × height <= i64::MAX`、`255 × width × height <= u64::MAX`、RGB 字节长度可安全表示，以及平台内存索引转换不会溢出。
5. 所有算术使用 checked 运算；错误使用稳定枚举，不使用日志文本分类。
6. 启动必须先校验配置，再启动 GUI 或硬件组合；非法配置不得产生已提交运行资源。
7. 测试必须通过显式构造非法配置覆盖每条约束，不得修改生产常量制造失败。

**验证**

```bash
cargo test --lib config::
cargo check --lib
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 固定值有硬件验证依据；
- 非法配置稳定失败；
- 配置不从检查方案或外部 JSON 读取。

### 步骤 5：实现 iced/Tokio/阻塞任务技术验证

**目标**

证明 GUI 最新值订阅、可靠一次性响应和独立阻塞执行环境可协同工作。

**文件范围**

- `src/runtime/`
- `src/gui/`
- `src/lifecycle/`
- `src/main.rs`
- `examples/iced_tokio_probe.rs`
- 对应自动化测试
- `docs/plan/v1/exec/01-foundation-verification.md`

**实现要求**

1. 最小 iced 窗口不定义正式 `AppState` 或业务命令。
2. 使用替换式最新值通道持续产生递增样本；GUI 订阅后只替换本地最新值，允许跳过中间值，不建立无界队列。
3. 提供一个用户触发的一次性异步请求。请求通过可靠响应通道返回，GUI 收到后更新独立的本地交互状态；不得使用最新值投影证明请求完成。
4. 提供一个用户触发的阻塞任务。任务必须通过专用线程或 `spawn_blocking` 运行，不得直接占用 GUI 线程或 Tokio worker；测试记录线程身份或使用运行时探针证明边界。
5. 后台任务不得持有或构造正式业务状态；关闭窗口后技术验证任务可终止并释放运行时资源。
6. 可复用的运行边界放入 `runtime`；纯演示状态留在 example。
7. `main.rs` 完成日志初始化、固定配置校验并启动最小 GUI 组合，不复制 example 的演示协议。

**自动验证**

```bash
cargo test --lib runtime::
cargo check -p true-strike-tools --features iced-probe --bin iced-probe
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**手工验证**

```bash
cargo run -p true-strike-tools --features iced-probe --bin iced-probe
cargo run --bin true-strike
```

逐项确认窗口可启动、刷新和关闭；最新值持续变化；一次性请求只在收到响应后改变本地状态；阻塞任务期间 GUI 仍可刷新和关闭。结果写入验证记录。

**完成条件**

- GUI、最新值、可靠响应和阻塞任务边界均被验证；
- 没有以演示类型替代正式领域模型；
- 阻塞工作不直接运行在 GUI 或 Tokio 异步 worker 上。

### 步骤 6：整理环境说明和阶段验证证据

**目标**

使构建与硬件验证可重复，删除临时试验残留并完成阶段质量门禁。

**文件范围**

- `README.md` 或项目已有的开发环境文档；若根目录无 README，则创建 `docs/DEV.md` 并同步调整 `.gitignore`
- `flake.nix`
- `docs/plan/v1/exec/01-foundation-verification.md`
- `Cargo.toml`、`Cargo.lock`
- 仅限清理所需的 example 和源码文件

**实现要求**

1. 记录 Nix 开发环境、非 Nix 环境所需系统库、摄像头权限、`/dev/video0` 检查命令、GUI 会话要求、构建和验证命令。
2. `flake.nix` 只保留当前实际需要的系统依赖；删除因 OpenCV、SQLite 等已移除 Rust 依赖遗留的包和环境变量。
3. 汇总依赖保留/删除理由，明确 bardecoder、rusqlite、OpenCV、imageproc 未接入 v1 阶段 1。
4. 删除不能重复运行、与正式边界冲突或无验证价值的临时代码。
5. 验证记录逐项对应 `01-foundation.md` 的自动化测试、手工验证、交付物和完成标准，不得把未执行项写成通过。

**验证**

```bash
nix develop --command cargo fmt --check
nix develop --command cargo clippy --all-targets --all-features -- -D warnings
nix develop --command cargo test --all-targets --all-features
nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因；不得伪造 Nix 结果。

**完成条件**

- 新环境可依据文档建立构建条件；
- 依赖和 feature 与阶段范围一致；
- 阶段证据完整且没有临时残留。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 遇到以下情况必须停止并联系主智能体：

- `/dev/video0` 不存在、无权限或无法稳定采集；
- 摄像头枚举结果无法映射到 `/dev/video0`；
- 最高候选模式无法稳定转换，且规则不足以决定降级候选；
- iced、Tokio 或 nokhwa 的实际 API 迫使改变已批准模块边界；
- 需要恢复 OpenCV、数据库、条形码或其他范围外依赖；
- 规范与本计划冲突；
- 需要确定新的产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出和计划偏差。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `build: establish stage-one crate boundaries`
2. `feat: add deterministic time and id foundations`
3. `test: qualify video0 camera capture boundary`
4. `feat: validate fixed application configuration`
5. `feat: verify iced tokio execution integration`
6. `docs: record stage-one environment and verification`

## 7. 最终验收

必须同时满足：

- library crate 和 binary crate 均可编译；
- 工程不再只有占位 `main.rs`；
- 纯领域代码无需 GUI 和摄像头即可测试；
- 固定配置非法值在启动校验中失败；
- UTC 与单调时间不会混用；
- 四类顺序生成器可稳定测试顺序和溢出；
- 并发基础测试不依赖真实睡眠裁决；
- iced 窗口可启动、刷新和关闭；
- 最新值与可靠一次性响应使用不同边界；
- 阻塞任务不占用 GUI 或 Tokio 异步执行线程；
- `/dev/video0` 可连续取得完整帧并转换为紧凑 RGB8；
- 已通过已知颜色场景确认 R/B 未颠倒；
- 摄像头重复运行至少三次均能释放并正常退出；
- `data/camera.yaml` 已简要持久化实际枚举和最终模式；
- Camera SDK 未进入 GUI、Core 或正式 Frame 类型；
- 未实现阶段 1 非目标；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- 验证记录只陈述实际执行结果。
