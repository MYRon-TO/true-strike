# Shape qualification 维护说明

本目录说明当前工具、样本和报告的维护边界，不新增执行记录，也不宣告最终资格通过。历史执行证据保留在 [`docs/plan/v2/qualification`](../plan/v2/qualification/)；历史计划中的阶段措辞和命令不作为当前实现名称的来源。

- [样本清单](./shape-samples.md)：manifest 分组、完整性和 held-out 隔离；
- [调优纪律](./shape-tuning.md)：只使用 synthetic/tuning 数据冻结参数；
- [报告维护](./shape-reports.md)：检查已有报告而不重新执行 GUI、设备或 held-out qualification。

安全的当前维护命令：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```
