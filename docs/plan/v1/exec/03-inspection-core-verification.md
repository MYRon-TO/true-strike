# 阶段 3 验证记录

## 步骤 5：`color_mean_match` 取消资格

- 状态：已在当前目标开发环境实际完成。
- 环境：`MYRonTO-SFC`，Linux `7.1.8-zen1-3-zen` x86_64，Rust `1.96.1`（LLVM `21.1.8`），host `x86_64-unknown-linux-gnu`。
- 构建：Cargo release/optimized。
- 输入：规范 RGB8 `1280 × 720`（`MAX_FRAME_WIDTH × MAX_FRAME_HEIGHT`），整图 ROI，固定像素值 127；不访问摄像头或 GUI。
- 方法：每个注入点 100 个样本。资格钩子在生产算法的确定位置设置同一任务取消信号并开始计时；算子仍只在正式取消检查点观察信号。记录从设置至 `OperatorOutcome::Cancelled` 返回的持续时间。

| 取消注入位置 | 最大观测值 |
| --- | ---: |
| 首像素前 | 76 ns |
| 首行处理中（首像素后） | 6,626 ns |
| 最大一行检查点间窗口（末行首像素后） | 2,709 ns |
| RGB 均值后 | 104 ns |
| StageOutput 前 | 72 ns |
| 全部样本最大值 | 6,626 ns |

正式描述符声明 `max_cancel_latency = 50 ms`。依据是固定最大检查点间工作量不超过 `MAX_FRAME_WIDTH = 1280` 个 RGB8 像素及固定标量工作，且本环境最大实测值为 6,626 ns；声明值比实测最大值多 49,993,374 ns，作为调度抖动和目标环境波动的保守余量。关系为 `50 ms + 200 ms = 250 ms < 10 s`，满足严格小于约束。

执行命令：

```text
cargo build --release --example color_mean_match_qualification  # 通过
cargo run --release --example color_mean_match_qualification    # 通过，产生上述数据
```

阶段 3 其余步骤未在本记录中声明为已验证。
