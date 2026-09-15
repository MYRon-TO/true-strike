# Shape 样本清单

已提交的 [`tests/fixtures/shape/manifest.json`](../../tests/fixtures/shape/manifest.json) 使用 schema version 1。每项具有唯一 ID、封闭的 `synthetic`/`tuning`/`qualification` 分组、来源类型、相对图像路径、SHA-256、尺寸、ROI、期望分类和原因；真实样本还必须提供采集元数据。

仓库只提交确定性的 synthetic PGM。真实 tuning 与 held-out qualification 资产保持在忽略目录，qualification 项不得作为模板 reference。选择一个分组时仍校验整个 manifest 的元数据，但只读取并散列所选分组的图像；不得用 held-out 数据调参或修改期望标签来适配实现。

维护者修改 manifest 或已提交样本后运行：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
```

该命令检查清单和文件完整性，不启动 GUI 或设备。需要保留的既有执行证据见[历史报告目录](../plan/v2/qualification/)；不要把新的执行日志写入当前规约文档。
