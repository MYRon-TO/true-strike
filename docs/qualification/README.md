# Shape qualification 维护说明

维护工作包括检查样本完整性、冻结调优参数和核对[资格报告](../plan/v2/qualification/)。

- [样本清单](./shape-samples.md)：manifest 分组、完整性和 held-out 隔离；
- [调优纪律](./shape-tuning.md)：只使用 synthetic/tuning 数据冻结参数；
- [报告维护](./shape-reports.md)：检查已有报告而不重新执行 GUI、设备或 held-out qualification。

第一条命令检查仓库样本。后两条命令调用同一个报告检查器，任选其一。

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```

**注意事项**：报告检查需要本地清单 `data/git-no-track/shape/manifest.json`。

**免责声明**：清单和报告检查通过不代表设备或算法通过资格验收。
