# v3 验证与现场验收

[总计划](README.md) · [工作单元](work-units.md)

已通过 D、V（离线）、B、C、I1–I3、I、A1–A3、A、G 和 R。CP3 独立审查完成。非 GUI 测试共 455 项通过，其中五个核心 crate 420 项、bin 库 19 项、六组 workflow 16 项。验收索引 100 条及自检通过。GUI 库的 161 项单元测试已通过。用户已确认 M 验收通过。H 尚未验收，待设备就位后按 WU14 执行，不阻塞后续开发。

命令在仓库根目录的开发环境中运行。优先复用现有测试、`FakeCameraFactory`、`FakeBarrier`、`FakeReceipt` 和临时文件。只为持续成立的行为及重要失败路径补测试；相同风险在能发现回归的最低层验证一次，跨层测试关注实际接线和时序。

## 分项命令

| 编号 | WU | 命令 |
| --- | --- | --- |
| D | 01 | `cargo test -p true-strike-domain` |
| V | 02 | `cargo test -p true-strike-adapters`；`cargo check -p true-strike-tools --features camera-verification --bin camera-verification` |
| B | 03 | `cargo test -p true-strike-application --lib`，重点检查选择覆盖范围、重复项和活动会话冲突 |
| C | 04 | `cargo test -p true-strike-application --lib --test camera_actor` |
| I1 | 05 | `cargo test -p true-strike-inspection --lib scheme_config`；`cargo test -p true-strike-inspection --test config_codec --test config_domain` |
| I2 | 06 | `cargo test -p true-strike-inspection --lib --test inspection_core` |
| I3 | 07 | `cargo test -p true-strike-inspection --lib --test inspection_actor` |
| I | CP1 | `cargo test -p true-strike-inspection --all-features` |
| A1 | 08 | `cargo test -p true-strike-application --lib --test camera_actor`，重点检查进入、增开、返回和关机 |
| A2 | 09 | `cargo test -p true-strike-application --lib`，重点检查 Scheme Manager、取图、忙和事件隔离 |
| A3 | 10 | `cargo test -p true-strike-application --lib`，重点检查编辑、提取和快照 |
| A | CP2 | `cargo test -p true-strike-application --all-features`；`cargo test -p true-strike-adapters`。依赖 GUI 的 bin 装配测试在 R 执行。 |
| G | 11、12 | `cargo check -p true-strike-gui --all-targets --all-features`；`cargo check -p true-strike-bin --bin true-strike`；界面测试见 M |

专项过滤须实际命中目标用例。更改或移动已有测试时同步更新受影响的验收索引条目。

## 集成场景

以[双端标记示例](../../core/Contract/ConfigFileFormat.md)为基础。测试无启用阶段时改用显式常量规则，测试图元时使用轮廓阶段。左右两路阶段同名、ID 不同，配置顺序与设备枚举顺序相反，输入图像可明确区分。使用测试门闩控制首帧、覆盖、执行和停止时点。第三路只用于验证子集与批量回滚，不是硬件数量要求。

| 场景 | 操作及预期 | 首选覆盖位置 |
| --- | --- | --- |
| 每次重新选择 | 同名设备按本次选择打开。返回 Home 后重进同一产品，未提供选择时不打开设备；重新选择相反配对后依新配对采集。产品文件与版本不变。 | `application_workflow`、`production_workflow` |
| 查询与打开分离 | Home 查询只返回有序通道摘要。查询后改变方案通道集合，再提交原选择，返回 `BindingInvalid`，无设备打开。 | Controller 模式测试、`production_workflow` |
| 两种回滚 | 生产缺一路绑定时零次打开；第二路启动失败或第一路在提交前报告中断时，本批全部释放。编辑已开左路，批量增开另两路，最后一路失败时仅新增路回收。 | Controller 模式测试、`bootstrap_actor_recovery_tests` |
| 分范围测试 | 离线进入编辑，为左路选择并打开设备。使工件规则引用失效，左路测试仍成功且无判定，完整测试和保存失败。修复并保存后按完整方案重载。 | `edit_workflow`、`edit_workflow_stage2` |
| 双路 OR | 左匹配右不匹配得到合格；两路均不匹配得到不合格。左匹配而右路算子报错时，仅有带右路阶段的失败和固定帧组，没有局部成功输出。 | `inspection_core`、`production_workflow` |
| 必需空路 | 右路无启用阶段且尚无首帧，进入生产成功，检查返回右路 `NoFrame`，无 Worker 任务。补帧后两路都出现在元数据，工件按显式规则判定。 | `production_workflow` |
| 不可变输入 | 先发布 L1/R1，停止发布仍可受理。阻塞计算后发布 L2/R2；预览更新，第一次结果仍为 L1/R1，第二次才使用 L2/R2。比较帧 ID、实际输出和图元所属图像。 | `inspection_actor`、`production_workflow` |
| 提取与重建 | 从不同通道提取颜色与轮廓，确认仅修改所属阶段。删除再添加相同通道，旧令牌无效，新位置为空，迟到帧不能污染新位置。 | `color_extraction_workflow`、`edit_workflow_stage2` |
| 采集中断 | 取图前中断则返回该路 `CameraUnavailable`。该路已取图或任务已受理后中断，本次仍用固定输入完成，后续需要该路的申请被拒绝。另一路持续刷新。编辑可重新选择中断路，生产须返回 Home 重选。 | `camera_actor`、Controller 检查测试 |
| 退出竞争 | 检查在途时返回 Home，再进入新会话。旧任务占用时返回原元数据，旧结果不覆盖新界面。多路关机时延迟一条停止确认，验证其他路已收到停止请求且共用截止。 | `application_workflow`、`shutdown_workflow` |

## R：非 GUI 集成门禁

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo build --workspace --all-targets --all-features
cargo test -p true-strike-domain -p true-strike-vision -p true-strike-inspection -p true-strike-application -p true-strike-adapters
cargo test -p true-strike-bin --features test-support --lib
cargo test -p true-strike-bin --features test-support --test application_workflow --test color_extraction_workflow --test edit_workflow --test edit_workflow_stage2 --test production_workflow --test shutdown_workflow
python3 scripts/verify_acceptance_index.py tests/acceptance/v1_tests.tsv
python3 scripts/verify_acceptance_index.py --self-test
cargo tree -p true-strike-bin -e normal
```

检查生产依赖树不包含 `true-strike-tools` 或 `nokhwa`。若调整资格验证工具或报告接口，按仓库 README 补跑相应的离线清单、报告检查。此阶段不运行真实设备探针。

## M：用户在 Wayland 环境执行

```bash
cargo test --workspace --all-targets --all-features
cargo run -p true-strike-bin
```

1. 离线新建方案、添加通道、改名、排序、删除和保存；重载后顺序和身份一致。进入编辑时所有设备均未绑定。
2. 在编辑模式按路选设备并打开预览，提取颜色与模板，组合跨路规则，分别执行两种测试。刷新枚举时已打开的通道保持采集，未提交的选择清空。
3. 返回 Home 后为生产重新逐路选设备。检查切换方案、重新枚举和退出再进时均不自动选设备，同名设备可以区分。进入生产后能同时观察各路预览，有图像时可直接手动检查，无视野确认步骤。结果图元仅覆盖对应固定图像。需要设备的项目可在 H 同一现场执行。

## H：目标工控机现场清单

**准备。** 记录构建版本、CPU、USB 控制器与集线器接线、相机型号、本次所选视频节点与通道映射、方案版本、样件预期和光照条件。使用方案副本和可区分左右视野的静止样件。

1. **会话隔离。** 核对各路预览来自本次选定的设备。返回 Home 后交换 USB 接口、重新枚举，检查所有通道均待选择。重新配对后以本次选择核对采集来源，不以旧节点路径推断相机身份。
2. **并发。** 从单路到实际所需组合逐组启动。核对后端协商结果为 MJPG、1280 × 720、帧间隔 1/15 秒；记录同一观察窗口内每路成功采集帧数、实际帧率、中断及启动失败原因。使用每路采集计数除以观察秒数，不能用全局帧 ID 差或 GUI 重绘频率代替。
3. **换件。** 连续交替放置可区分的合格、不合格工件，每次等所有预览显示新工件后手动检查，保持静止至完成。对照检查 ID、每路固定帧及阶段输出，核实检查期间持续预览不会替换结果图像。
4. **检测。** 在编辑模式下以正式采集参数建立模板，保存后进入生产模式测试代表性的颜色、轮廓和组合规则，记录预期与实际、误判或异常样本。核对局部测试没有工件判定，完整检查只有一次结论。
5. **故障和释放。** 在允许的测试条件下验证未绑定、被占用、无法同时启动和断流。核对通道、原因及恢复步骤，返回 Home 或退出后设备可再次打开。
6. **耗时。** 用同一单调时钟记录 Controller 开始处理检查请求到提交终止结果的耗时。分开记录生产与编辑、成功与执行失败、拒绝与取消。按组合给出样本数、典型值和最大值，注明测量方式。

每种组合记录一行，另附异常样本及可复核的日志或截图。实测不足时标注未验证，避免由单路或模拟测试推断多路容量。

| 机器、版本、接线与组合 | 实际模式、每路帧率与观察时长 | 换件数与错件数 | 颜色和轮廓结果 | 整件耗时与样本数 | 故障、恢复及证据 | 结论 |
| --- | --- | --- | --- | --- | --- | --- |
| 待现场填写 | — | — | — | — | — | 未验证 |
