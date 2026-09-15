# GUI 与真实设备人工验收清单

## 1. 使用规则

1. 本清单由用户执行，实施者不得自行启动 GUI、文件选择器或真实摄像头。
2. 每次请求人工测试前，实施者必须提供：待测 commit、操作系统要求、构建命令、启动命令、受影响项目和预期结果。
3. 用户按项目返回 `PASS`、`FAIL` 或 `BLOCKED`。`FAIL` 必须附步骤和日志；`BLOCKED` 必须说明环境缺失。
4. 任何必测项目未取得 `PASS`，对应阶段不得完成。
5. 修复后只要求重测受影响项目及明确列出的依赖项目。

## 2. 测试前信息

由实施者填写：

```text
Commit:
Branch:
OS/版本:
图形会话: Wayland / X11 / 其他
GPU/驱动:
摄像头型号:
摄像头设备节点:
构建命令:
启动命令:
GUI test 命令:
本次受影响项目:
```

## 3. 自动 GUI test target

虽然这些测试不一定打开窗口，但按用户要求仍由用户执行。workspace 建立后使用以下最终 package 命令；`gui_composition` 也属于 GUI target，实施者只编译，用户显式运行：

```bash
cargo test -p true-strike-gui --all-targets --all-features
cargo test -p true-strike-bin --test gui_composition --features test-support
```

自动验证不得运行上述目标。bin 的非 GUI 自动回归应显式列出 library 和各非 GUI integration target，例如：

```bash
cargo test -p true-strike-bin --lib --features test-support
cargo test -p true-strike-bin --features test-support \
  --test application_workflow --test color_extraction_workflow \
  --test edit_workflow --test edit_workflow_stage2 \
  --test production_workflow --test shutdown_workflow
```

Cargo 没有 `cargo test --exclude <test-target>` 这种排除测试目标的写法；不要用不存在的命令冒充自动验证。

记录：

```text
退出码:
执行测试数:
通过数:
失败数:
失败测试完整名称:
日志位置:
```

## 4. 人工项目

### MG-01 启动与首页

**步骤：**

1. 启动正式 binary；
2. 等待首页和应用状态加载；
3. 不选择或打开摄像头。

**预期：**

- 窗口正常创建；
- 无重复启动、空白窗口或崩溃；
- 首页状态、中文文案和默认控件与基线一致；
- 未主动打开摄像头。

### MG-02 颜色阶段新增与编辑

**步骤：**

1. 进入编辑模式；
2. 新增 `color_mean_match` 对应颜色阶段；
3. 修改 ROI、目标值和容差；
4. 保存并重新进入编辑。

**预期：**

- 专用颜色表单可用；
- 默认值、验证提示和保存结果与基线一致；
- 重新进入后参数无漂移；
- GUI 未显示内部类型或错误调试文本。

### MG-03 轮廓阶段新增与编辑

**步骤：**

1. 新增 `shape_template_match` 对应轮廓阶段；
2. 调整 ROI 和预处理参数；
3. 保存并重新进入编辑。

**预期：**

- 专用轮廓表单可用；
- 参数、验证和保存行为与基线一致；
- 未知/不支持表单项仍可见但禁用。

### MG-04 Authoring 候选确认与取消

**步骤：**

1. 分别执行颜色目标提取和轮廓模板提取；
2. 在候选界面检查预览；
3. 各执行一次取消；
4. 重新提取并确认；
5. 触发一次草稿版本变化后再尝试确认旧候选。

**预期：**

- 取消不修改草稿；
- 确认只产生一次修改；
- 旧候选被拒绝且错误提示与基线一致；
- Frame、ROI、session、stage 和 draft version 关联无错位。

### MG-05 ROI、预览与窗口变化

**步骤：**

1. 拖拽并调整颜色和轮廓 ROI；
2. 查看候选预览和生产预览；
3. 缩放窗口并切换不同尺寸；
4. 切换编辑/生产页面后返回。

**预期：**

- ROI 与 Frame 坐标对齐；
- 缩放、裁剪、边界和纵横比与基线一致；
- 生产 Shape 可视化类型和几何无变化；
- resize 或页面切换后无漂移。

### MG-06 模式切换与未保存状态

**步骤：**

1. 首页进入编辑；
2. 产生未保存修改；
3. 执行返回首页、进入生产和关闭窗口；
4. 按提示分别取消与确认。

**预期：**

- ReturnHome、未保存提示和状态转换顺序与基线一致；
- 未确认时不丢失修改；
- 确认后无重复命令或卡死。

### MG-07 关闭窗口与优雅关机

**步骤：**

1. 无活动设备时关闭窗口；
2. 应用启动中关闭窗口；
3. 编辑操作进行中关闭窗口；
4. 检查进程退出状态。

**预期：**

- GUI 请求 shutdown 后等待 completion；
- 只在 `ShutdownCompleted` 后退出；
- 无挂起进程、panic 或重复窗口；
- 退出时间符合既有 deadline。

### MG-08 真实 V4L 摄像头基本流程

**步骤：**

1. 连接受支持摄像头；
2. 启动应用并枚举设备；
3. 选择、打开并连续预览；
4. 停止采集并重新打开。

**预期：**

- 设备枚举和名称正确；
- JPEG/RGB Frame 正常显示；
- 停止后设备 lease 释放；
- 重新打开成功且无重复 session。

### MG-09 真实设备错误处理

**步骤：**

1. 测试设备被其他进程占用；
2. 采集中拔出设备；
3. 尝试不可用设备或无设备启动；
4. 恢复设备后重试。

**预期：**

- 错误分类和提示与基线一致；
- 应用状态不进入伪运行状态；
- 不崩溃、不无限重试；
- 恢复后可重新建立 session。

### MG-10 活动采集/检查期间关机

**步骤：**

1. 打开真实摄像头并开始生产检查；
2. 在活动检查期间关闭窗口；
3. 等待进程退出；
4. 立即用其他工具或再次启动应用打开同一设备。

**预期：**

- camera 先停止；
- inspection 取消并回到 idle；
- worker、actor、frame store 按规约释放；
- 设备可立即重新打开；
- 无残留进程、句柄或超时错误。

## 5. 桌面集成补充检查

用户环境适用时检查：

- Wayland/WGPU 渲染；
- rfd 文件选择器打开、取消和选择文件；
- 中文文本、焦点、键盘输入、滚动和高 DPI；
- 窗口最小化、恢复和 resize。

## 6. 回执模板

```text
Commit:
环境:
GUI tests: PASS / FAIL / BLOCKED
MG-01:
MG-02:
MG-03:
MG-04:
MG-05:
MG-06:
MG-07:
MG-08:
MG-09:
MG-10:
桌面集成:
失败日志:
备注:
```
