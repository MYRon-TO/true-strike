# Shape 样本清单

已提交的 [`tests/fixtures/shape/manifest.json`](../../tests/fixtures/shape/manifest.json) 使用 schema version 1。每项具有唯一 ID、封闭的 `synthetic`/`tuning`/`qualification` 分组、来源类型、相对图像路径、SHA-256、尺寸、ROI、期望分类和原因；真实样本还必须提供采集元数据。

仓库只收录确定性生成的 synthetic PGM。真实 tuning 和留出验收（qualification）资产保存在 Git 忽略目录。清单校验拒绝以 qualification 样本作为模板引用。按组运行时，工具校验全清单的元数据，只读取并校验所选组的图像。

维护者修改 manifest 或已提交样本后运行：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
```

`--check-manifest` 校验清单中所有样本的文件和哈希，并按样本 ID 输出结果。该命令不运行匹配算法。执行证据见[资格报告](../plan/v2/qualification/)。

**注意事项**：留出样本仅用于验收。调优时必须保留原始期望标签。
