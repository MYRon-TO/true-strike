# Shape 报告维护

[资格报告](../plan/v2/qualification/)按 synthetic、tuning 和留出验收（qualification）分组记录样本身份、清单哈希、命令、参数、环境、分类和资源证据。

以下两个入口都调用 `check_reports()`，任选其一。

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```

检查器核对清单哈希、分组、模板引用、冻结参数、验收结果、性能和资源数据。它只读取清单与报告，不读取留出图像或重新执行验收。

**注意事项**：检查器需要 `data/git-no-track/shape/manifest.json`。缺少这份本地清单时检查失败。

**免责声明**：开发机数据只代表开发环境。参考工控机测试的豁免不代表验收通过。
