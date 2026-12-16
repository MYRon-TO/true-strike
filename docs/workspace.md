# Workspace 职责与公开边界

下表列出各 crate 的生产职责和公开边界。各 `Cargo.toml` 声明 crate 名称、feature 和 target。

| crate | 职责与公开边界 | 不得承担 |
| --- | --- | --- |
| `true-strike-domain` | `execution_contracts`、Frame、geometry、ID、limits、time 等运行时无关值 | 配置、算法、Actor、GUI 或设备依赖 |
| `true-strike-vision` | Shape codec、template、preprocess、distance、matching；`qualification-support` 仅开放诊断 | 配置/Plan、应用状态、GUI 或设备 |
| `true-strike-inspection` | `config`、`descriptor`、`operators`、`plan`、`runtime` 公共边界 | AppState、Camera、GUI、bootstrap |
| `true-strike-application` | 用例、ports、App Controller、Camera/Inspection 协调、Scheme Manager、快照；`composition` 仅供外层装配 | 具体设备后端、iced 视图、生产 bootstrap |
| `true-strike-adapters` | 通过 `V4lCameraFactory` 提供生产 V4L 相机适配器 | GUI、配置、检查算法或应用状态 |
| `true-strike-gui` | `run`/`RunResult`，通过应用 port 展示和提交命令 | registry、Plan、可执行算子、设备能力或 bootstrap |
| `true-strike-bin` | 唯一生产 composition root 与进程入口 | 可被内层生产 crate 依赖的业务能力 |
| `true-strike-tools` | feature 隔离的 qualification、报告检查、camera/iced 探针 | 生产依赖图或生产启动路径 |

生产组合由 `true-strike-bin` 创建内置 registry、编辑目录、presentation projector、V4L adapter、应用 launcher 与 GUI。Shape 生产预览 projector 位于 composition 边界，把已验证参数投影为 `ShapeSearchRoi`；GUI 不解析 `ParameterValue`。qualification 诊断只通过非默认 feature 暴露，生产 crate 不依赖 `true-strike-tools`。

`check_architecture.py` 检查清单依赖和生产源码中的模块引用、GUI、装配及算子标识边界。`cargo metadata` 用于核对包、feature 和 target。

```bash
python3 scripts/check_architecture.py
cargo metadata --no-deps
```

**注意事项**：架构脚本按清单和源码规则检查依赖。职责表中的业务语义仍需人工核对。
