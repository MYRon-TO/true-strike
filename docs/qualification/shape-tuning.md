# Shape 调优纪律

调优只使用 manifest 中的 `synthetic` 和 `tuning` 分组。ROI、模板 reference、边缘阈值、平移/旋转上限、匹配距离、覆盖率和缺失率必须在观察 held-out qualification 图像前冻结。生产默认值和硬上限以[轮廓算子规约](../core/Operators/ShapeTemplateMatch.md)及实现为准；报告不得通过改标签、改样本映射或选择性删除失败项掩盖算法差异。

调优报告至少记录输入 manifest/hash、选中分组、模板与 ROI、全部参数、稳定样本顺序、期望/实际分类和异常。报告中的数字是特定运行证据，不反向定义生产契约。重新调优属于独立受控资格活动，不是文档门禁的一部分；当前文档检查不会运行调优、GUI 或设备命令。
