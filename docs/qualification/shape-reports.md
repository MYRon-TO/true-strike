# Shape 报告维护

既有 Shape 报告必须保持样本身份、manifest hash、命令、参数、环境、分类和资源证据可核对，并明确区分 synthetic、tuning 与 held-out qualification。开发机数据不得冒充参考工控机结果；豁免也不得改写为通过。

当前只读报告检查命令为：

```bash
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
cargo run -p true-strike-tools --features shape-qualification --bin shape-report-check
```

两条命令检查仓库中既有报告与资格证据的一致性，不启动 GUI、摄像头，也不重新执行 held-out qualification。历史结果保留在[历史 qualification 目录](../plan/v2/qualification/)；当前维护文档不复制执行历史或追加结果。
