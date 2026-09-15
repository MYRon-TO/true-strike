# 阶段 4 执行计划：轮廓算法与模板契约

## 1. 目的

本文件指导子智能体实施 [阶段 4：轮廓算法与模板契约](../04-shape-algorithm-template.md)。完成后，仓库应具备可复现的 CPU 轮廓提取与有限范围 Chamfer Matching 原型、带标签的合成与真实资格样本、固定的模板逻辑模型和单文件编码、性能与取消资格证据，以及可供阶段 5 直接实现正式算子的完整规约。

本阶段只定型算法、模板和算子契约。不得将原型加入 `OperatorRegistry::formal()`，不得接入 Scheme Manager 的正式方案构建，且不得实现 GUI、App Controller 轮廓提取命令、结果可视化或阶段 5、6 的正式能力。

## 2. 当前基线

计划编写时：

- 当前分支为 `v2`，HEAD 为 `39c4a903a85198251ce4dbcc8750764f6644355f`，工作区干净；
- 阶段 3 已完成，执行日志为 `03-color-robustness-extraction-log.md`，其中两项时序波动已经关闭；
- `OperatorRegistry::formal()` 只注册 `color_mean_match`；
- `src/scheme/operators/` 尚无轮廓模板、边缘提取或匹配实现；
- 当前生产依赖不包含 OpenCV、图像处理库、Base64 或校验和库；
- 规范 Frame 为最大 `1280×720` 的不可变紧密排列 RGB8；
- 检查执行超时为 30 秒，取消宽限期为 10 秒；
- 现有算子通过 `OperatorExecutionContext` 取得固定 Frame 和 `CancellationObserver`，并使用资格测试 hook 测量取消检查点；
- `ParameterValue` 已支持有界 Object、Array、String、Int64 和 Float64，配置编码器按 ParameterSchema 的字段声明顺序稳定写出参数；
- 仓库尚无轮廓真实样本、标签清单或对应资格报告。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的稳定决策

### 3.1 模块和注册边界

原型放在 `src/shape/`，建议按职责拆分为：

```text
src/shape/
├── template.rs       # 模板逻辑值、上限和校验
├── codec.rs          # 二进制载荷、Base64 和完整性值
├── preprocess.rs     # ROI 栅格化、灰度、平滑、边缘
├── distance.rs       # 有界距离变换
├── matching.rs       # 候选生成、评分和并列裁决
└── qualification.rs  # 仅供资格工具复用的统计类型
```

约束：

- 原型可以由 `lib.rs` 公开给 examples、测试和后续阶段复用，但不得实现 `ExecutableOperator`；
- 不得创建 `shape_template_match::descriptor()`，不得修改 `OperatorRegistry::formal()`；
- 正式算子文档可以固定未来 `operator_id = shape_template_match`，代码注册留到阶段 5；
- 提取与匹配必须共享同一预处理和模板构造语义，不得为资格工具复制算法；
- 单个代码文件原则上不超过 500 行。

### 3.2 依赖边界

首选项目内纯 Rust 实现。允许新增的运行期依赖只限：

- `base64`：使用标准 Base64 字母表和必需的 `=` 填充；
- `crc32fast`：使用 CRC-32/ISO-HDLC 完整性值。
- `sha2`：计算资格样本清单使用的 SHA-256；

正式加入前必须记录版本、许可证、直接及传递依赖、是否包含构建脚本或本地系统库，并执行依赖树检查。不得引入 OpenCV、C/C++ 图像库、GPU 运行时、随机数库或并行计算框架。若上述三个依赖的审查不通过，停止并联系监督者，不得擅自替换编码、完整性或样本身份算法。

### 3.3 图像与坐标规则

- 输入只接受规范 RGB8 Frame 和已通过参数校验的归一化矩形 ROI；
- ROI 栅格化复用颜色算子规则：左上取 `floor`、右下取 `ceil`、半开区间；
- 原点为 ROI 左上角，X 向右，Y 向下；模板点坐标相对于提取 ROI 的栅格像素；
- 不缩放模板或待测 ROI，不搜索尺度、透视或非刚性形变；
- 模板规范宽高等于提取 ROI 的栅格宽高；执行时搜索 ROI 栅格宽高必须与模板规范宽高一致，尺寸不一致在配置构建前应被参数关系校验拒绝，原型 API 使用封闭输入错误；
- 最大模板宽度为 1280，最大模板高度为 720，最大模板像素数为 921600；
- 最大模板边缘点数为 8192，最小有效边缘点数为 32；
- 点按 `(y, x)` 严格递增排序并去重；空模板、重复点、越界点、少于 32 点或超过 8192 点均无效。

### 3.4 固定预处理管线

原型只实现以下确定性管线：

1. 按 ROI 半开区间读取 RGB8；
2. 使用整数 BT.601 近似灰度：`gray = (77R + 150G + 29B + 128) >> 8`；
3. 使用可分离 `5×5` 二项式核 `[1, 4, 6, 4, 1] / 16` 做一次水平和一次垂直平滑；
4. 边界统一使用 clamp-to-edge，不使用图像库默认边界；
5. 使用 Sobel 计算 `gx`、`gy`，梯度强度固定为 `abs(gx) + abs(gy)`；
6. 使用四方向量化的非极大值抑制；
7. 使用低、高双阈值和固定邻接顺序的 8 邻域滞后连接生成二值边缘；
8. 按行优先顺序枚举边缘点；若点数超过上限，不抽样、不截断，返回 `TooManyEdges`。

阈值参数使用梯度整数单位，范围固定为 `0..=2040`，并要求 `0 < low_threshold <= high_threshold <= 2040`。原型初始推荐值为：

```text
low_threshold = 96
high_threshold = 192
```

不得加入自动阈值、随机采样、只保留最大轮廓、形态学闭合或依赖输入统计量的隐式分支。步骤 5 可以依据分离的调试样本校准推荐阈值，但不得改变上述管线；任何结构变化必须先更新本计划。

### 3.5 模板逻辑值与编码

逻辑值固定为：

```text
ShapeTemplate
├── template_format_version: 1
├── canonical_width: u16
├── canonical_height: u16
├── coordinate_system: roi_pixel_top_left_v1
├── edge_points: Vec<(u16 x, u16 y)>
├── element_count: u32
└── integrity_crc32: u32
```

进入 v2 `ParameterValue` 和 JSON 时固定字段顺序：

```text
template_format_version
canonical_width
canonical_height
coordinate_system
element_count
point_data_base64
integrity_crc32
```

字段表示：

- `template_format_version`、宽、高和计数使用 Int64；
- `coordinate_system` 固定字符串 `roi_pixel_top_left_v1`；
- 每个点按 `x`、`y` 顺序编码为两个 little-endian `u16`，每点 4 字节；
- `point_data_base64` 使用 RFC 4648 标准 Base64、必需填充且不得包含空白；
- `integrity_crc32` 是 8 个小写十六进制字符；
- CRC 覆盖固定头 `TSST`、模板版本、宽、高、坐标系 UTF-8 字节、计数和未封装点数据；所有整数按 little-endian；
- 解码顺序必须先检查文本字段类型、版本、枚举值、Base64 文本长度上限和计数上限，再分配与解码；之后检查解码长度、CRC、点顺序、重复、坐标和退化条件；
- 最大原始点数据为 32768 字节，最大 Base64 文本长度为 43692 字符，整个模板参数的编码长度必须有明确常量上限；
- 解码后必须得到完全验证且不可变的 `ShapeTemplate`，不得保留原字符串、Frame、外部路径或 GUI 对象。

CRC 只用于检测损坏，不作为安全认证。编码往返必须保持逻辑值，重新编码必须产生逐字节相同的参数值和 JSON 字段顺序。

### 3.6 匹配和评分

优先实现有限范围、粗到细的单向距离匹配，并在最终候选上加入反向额外边缘约束：

1. 对待测 ROI 执行与模板提取相同的固定预处理；
2. 生成有界整数 Chamfer 距离图，距离权重固定为轴向 3、对角 4，前向和反向各一次扫描；
3. 模板点围绕模板像素中心质心旋转，再平移；坐标计算使用固定 `f64` 运算顺序，最后使用 round-half-away-from-zero 量化到整数像素；
4. 粗搜索使用 2 像素平移步长和 1 度旋转步长；
5. 取粗搜索前 8 个候选，在各自邻域使用 1 像素和 0.25 度细化；重复候选去重；
6. 候选不得超过配置声明的最大平移和最大旋转；
7. 前向距离为模板点到图像边缘的截断 Chamfer 距离均值；
8. `edge_coverage` 为前向距离不大于 2 像素等价 Chamfer 距离的模板点比例；`missing_ratio = 1 - edge_coverage`；
9. 对最终 8 个候选计算图像边缘到变换模板点的反向覆盖，得到 `extra_edge_ratio`；搜索 ROI 中模板变换包围盒外扩 2 像素之外的边缘不参与该候选的反向约束；
10. `score = min(8.0, forward_mean_px + 2.0 × extra_edge_ratio)`，其中前向单点距离按 8 像素截断，分数越小越好；
11. `matched = score <= maximum_match_distance AND edge_coverage >= minimum_edge_coverage AND missing_ratio <= maximum_missing_ratio`。

原型初始参数和上限：

```text
maximum_translation_x_px: 0..=16，推荐 15（原推荐 8；用户依据人工拍摄样本偏差于步骤 6 明确调整）
maximum_translation_y_px: 0..=16，推荐 15（原推荐 8；用户依据人工拍摄样本偏差于步骤 6 明确调整）
maximum_rotation_deg: 0.0..=8.0，推荐 5.0
maximum_match_distance: 0.0..=8.0，推荐 2.0
minimum_edge_coverage: 0.0..=1.0，推荐 0.85
maximum_missing_ratio: 0.0..=1.0，推荐 0.15
```

候选顺序固定为：零变换优先；随后按旋转绝对值、旋转值、Y 平移绝对值、Y 值、X 平移绝对值、X 值递增。最终比较依次使用 `score`、更高 `edge_coverage`、更低 `missing_ratio`、更低 `extra_edge_ratio` 和候选顺序。不得使用哈希迭代顺序、非稳定排序、随机采样或并行归并影响结果。

若待测 ROI 无边缘或边缘不足，算子语义仍是正常 `Completed` 的不匹配结果：分数取固定最大值 8.0，覆盖率为 0，缺失率为 1，最佳变换按候选顺序取零变换。模板提取遇到相同情况则返回封闭提取错误。

步骤 5 可以依据调试样本校准推荐阈值和评分系数，但不得扩大搜索上限或改变输出语义。若明显破损、额外边缘和相似错误图案无法同时分离，停止并联系监督者，不能通过放宽资格标签掩盖算法缺陷。

### 3.7 输出契约

未来正式算子的 StageOutput 固定包含：

```text
matched: Bool
score: Float64
translation_x: Float64
translation_y: Float64
rotation_deg: Float64
edge_coverage: Float64
missing_ratio: Float64
```

规则：

- 平移单位为 ROI 像素，正 X 向右，正 Y 向下；
- 旋转单位为度，绕模板质心，正值为图像坐标系中的顺时针；
- `score` 范围 `[0.0, 8.0]`，越小越好；
- 覆盖率和缺失率范围 `[0.0, 1.0]`；
- 正常完成始终输出最佳候选的全部测量，即使 `matched = false`；
- `matched` 必须作为 Bool DecisionField；`score`、`edge_coverage`、`missing_ratio` 作为 Float64 DecisionField；平移和旋转只作为测量，不进入 DecisionField；
- 测量稳定顺序与上述 StageOutput 字段顺序一致；
- 不匹配、超限、破损、额外边缘或无有效待测边缘均不是执行错误。

### 3.8 样本和资格证据

样本分为三组，不得混用：

- `synthetic`：提交到 `tests/fixtures/shape/`，用于几何、方向、边界和手算基准；
- `tuning`：用于选择推荐阈值，不参与最终资格结论；
- `qualification`：阈值冻结后只运行一次，用于最终通过/失败分类。

步骤 6 首次 qualification 运行后，用户确认两个正样本的人工拍摄平移略微超出原推荐范围，并明确批准以下一次性偏差处理：

- qualification 样本身份和标签保持不变；
- X/Y 推荐最大平移由 `8 px` 调整为 `15 px`，硬上限仍为 `16 px`；
- 推荐旋转和旋转硬上限保持 `5°`、`8°`，不得扩大；
- 使用修订后的唯一参数集重新执行 synthetic、tuning、最大工作量、取消和资源检查；
- 允许对原 qualification 集合进行一次且仅一次重试，报告必须同时保留首次失败和重试结果，不得删除或改写首次证据；
- 重试后不得再次依据 qualification 结果调整参数、标签、ROI 或搜索范围。

真实图像默认放在 `data/git-no-track/shape/`，避免未经确认提交可能含工件信息的资产。提交以下可审查元数据：

- 样本 ID、组别、来源类型、SHA-256、尺寸、ROI、预期分类和原因；
- 采集设备及模式、照明说明和允许变化范围；
- 资格工具版本对应的 Git 提交号；
- 每个样本的实际最佳变换、分数、覆盖率、缺失率、额外边缘率、运行时间和结论。

若真实样本、许可或参考设备不可用，必须停止资格步骤并联系用户；不得用合成样本冒充真实资格证据。原始真实图像是否提交仓库由用户明确决定，默认不提交。

### 3.9 取消、时间和资源资格

取消检查点至少包括：

- ROI 每 32 行；
- 水平、垂直平滑和 Sobel/NMS 每 32 行；
- 滞后连接每处理 1024 个队列元素；
- 距离变换每 32 行；
- 搜索每 8 个候选；
- 最终反向约束每个候选；
- 输出构造前。

观察取消后释放所有未提交缓冲区并返回原型 `Cancelled`，不得发布部分模板或匹配结果。资格报告必须给出：

- 最大输入、8192 点模板和最大搜索范围的单次执行时间；
- 每个取消注入点的最大观察延迟；
- 灰度、平滑、梯度、边缘、距离图、候选和反向标记缓冲区的计算式及峰值字节数；
- Debug 与 release 的测试条件，正式资格只采用 `--release`；
- CPU、操作系统、编译器版本和样本数。

硬门禁：最大输入执行必须低于 30 秒；声明的最大取消响应值加 Core 余量必须低于 10 秒。计划目标为 `max_cancel_latency <= 250 ms`。若不满足，应先缩小模板点数或搜索上限，更新计划和规约后重跑，不得虚报资格值。

用户在步骤 6 本地分类重试、最大工作量、取消和资源检查通过后，明确豁免参考工控机门禁，并批准以当前开发机的 release 结果作为阶段 4 资格依据。该豁免只适用于本阶段，不改变 30 秒、250 ms 和 10 秒数值门禁，也不得被表述为参考工控机实测结果。

## 4. 通用执行规则

每个步骤由一个新的 Worker 执行。Worker 只能读取本计划、当前步骤指定文件和完成该步骤所必需的直接依赖，不得执行后续步骤或创建子智能体。

每个 Worker 必须：

1. 只实施当前步骤；
2. 补充或更新当前步骤要求的测试；
3. 独立运行当前步骤规定的验证命令；
4. 报告修改文件、验证结果、偏差和阻塞；
5. 遇到未批准接口选择、算法结构变化、范围扩张或规约冲突时停止并联系监督者；
6. 不提交代码，由监督者轻量复核后提交；
7. 不修改或提交执行开始前已经存在的无关工作区改动；
8. 新建或修改的代码文件原则上不超过 500 行；接近上限时按职责拆分。

监督者在每步完成后轻量复核。无偏差时单独提交该步骤；出现偏差时只允许同一 Worker 修正一次，第二次仍失败则停止并联系用户。

执行日志不得写入本文件。实施时新建 `docs/plan/v2/exec/04-shape-algorithm-template-log.md`，只记录基线、步骤状态、提交号、样本门禁、验证结果、参考设备资格和遗留问题。

## 5. 基线确认

正式执行步骤 1 前，由监督者执行：

```bash
git status --short --branch
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

要求：

- 确认阶段 3 日志状态为完成；
- 记录现有未提交文件，后续提交不得误纳入；
- 任一基线门禁失败时停止，不得把既有失败混入阶段 4；
- 新建执行日志并记录真实结果；
- 基线确认本身不要求创建提交。

## 6. 分步实施

### 步骤 1：建立样本清单、依赖审查和资格工具骨架

**目标**：先固定样本分组、标签格式、资产边界、依赖证据和可复现命令，不实现图像算法。

**主要文件**：

- `Cargo.toml`
- `Cargo.lock`
- 新建 `docs/qualification/shape-samples.md`
- 新建 `tests/fixtures/shape/manifest.json`
- 新建 `examples/shape_qualification.rs`
- 新建 `src/shape/qualification.rs`
- `src/lib.rs`

**实施内容**：

1. 审查并固定第 3.2 节依赖；记录许可证和 `cargo tree` 结果。
2. 定义封闭样本清单字段和 `synthetic/tuning/qualification` 分组校验。
3. 生成最小合成 fixture：标准图案、正负平移、正负旋转、超限、局部缺失、额外边缘、相似错误图案、空边缘、稀疏、密集和触边。
4. 资格 CLI 只解析清单、校验 SHA-256/标签完整性并输出稳定报告骨架；算法入口留为明确未执行状态，不伪造结果。
5. 明确真实资产默认位于 `data/git-no-track/shape/`，不修改配置文件或 GUI。

**测试要求**：

- 三组样本 ID 唯一且标签字段完整；
- 清单中的缺失文件、哈希不符、未知分类和重复 ID 被拒绝；
- 合成样本生成可重复，逐字节哈希固定；
- 资格报告按样本 ID 稳定排序。

**验证**：

```bash
cargo test shape::qualification
cargo run -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-manifest tests/fixtures/shape/manifest.json
cargo tree
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：样本和依赖边界可审查，后续算法结果可以绑定到固定输入，不存在未授权系统库。

---

### 步骤 2：实现模板逻辑模型和有界单文件编码

**目标**：完成与图像算法无关的模板构造、校验、Base64、CRC 和 ParameterValue 往返。

**主要文件**：

- 新建 `src/shape/template.rs`
- 新建 `src/shape/codec.rs`
- `src/shape/mod.rs`
- 对应单元测试
- `src/scheme/codec_tests.rs` 或独立模板编码测试

**实施内容**：

1. 实现第 3.3、3.5 节的类型、常量和封闭错误枚举。
2. 编码前重新验证尺寸、点数、顺序、唯一性和坐标。
3. 严格按先检查上限、后分配的顺序解码。
4. 提供 `ShapeTemplate ↔ ParameterValue` 转换；不得修改外围 JSON 解码器去识别 OperatorId。
5. 保证构造后的模板不可变，不持有 Frame 或原始字符串。

**测试要求**：

- 最小 32 点、最大 8192 点和边界坐标往返；
- 编码结果和 CRC 使用固定 golden vector；
- 重新编码逐字节相同；
- 非法 Base64、空白、错误填充、长度不符、计数不符、CRC 错误、未知版本/坐标系、乱序、重复、越界、退化和超限均有稳定首错；
- 超大声明、超长文本和畸形计数在大内存分配前被拒绝；
- `ParameterValue` 经现有 v2 JSON 编码后字段顺序稳定。

**验证**：

```bash
cargo test shape::template
cargo test shape::codec
cargo test scheme::codec
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：模板能够有界、自包含、确定地写入一个 v2 参数 Object，并在分配大内存前拒绝非法输入。

---

### 步骤 3：实现确定性预处理和模板提取

**目标**：实现唯一的 ROI 到边缘点管线，并用它构造模板候选。

**主要文件**：

- 新建 `src/shape/preprocess.rs`
- `src/shape/template.rs`
- 对应单元测试和小矩阵 fixtures

**实施内容**：

1. 实现第 3.3、3.4 节的 ROI 栅格化、整数灰度、分离平滑、Sobel、NMS、滞后连接和行优先点生成。
2. 所有缓冲区使用检查过的尺寸计算和有界分配。
3. 固定边界模式、邻居访问顺序和队列顺序。
4. 实现封闭结果：`Completed(ShapeTemplate)`、`Failed(ExtractionError)`、`Cancelled`。
5. 加入已批准取消检查点和资格 hook。
6. 不实现匹配、正式算子、GUI 或 App Controller。

**测试要求**：

- 灰度和平滑具有手算小矩阵；
- 水平、垂直、两条对角线和角点的方向量化正确；
- clamp-to-edge、ROI 半开区间和最小 ROI 边界固定；
- 多个离散轮廓全部保留，不只保留最大轮廓；
- 输出点按 `(y,x)` 稳定排序且无重复；
- 空、过少、过密和触边按批准错误分类；
- 相同输入逐值相同；每个取消检查点不返回部分模板。

**验证**：

```bash
cargo test shape::preprocess
cargo test shape::template
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：仓库只有一份轮廓预处理与模板构造语义，合成边缘结果可由小矩阵和几何 fixture 证明。

---

### 步骤 4：实现距离变换、粗到细搜索和评分

**目标**：完成纯 CPU 匹配原型，暂不调真实样本阈值。

**主要文件**：

- 新建 `src/shape/distance.rs`
- 新建 `src/shape/matching.rs`
- 对应单元测试和合成 fixtures

**实施内容**：

1. 实现固定 3-4 Chamfer 距离变换和饱和上限。
2. 实现确定候选生成、模板质心变换、粗搜 Top 8、细化去重和边界裁剪。
3. 实现前向距离、覆盖率、缺失率、反向额外边缘率和最终评分。
4. 实现稳定并列裁决和完整最佳候选输出。
5. 对无待测边缘返回正常不匹配。
6. 在批准位置观察取消，取消时释放临时结果。

**测试要求**：

- 距离图使用手算 `5×5`、单点、边界点和无边缘基准；
- 合成图验证 X/Y 正负方向、顺/逆时针符号及搜索上限；
- 允许范围内平移和旋转通过，超限不通过；
- 局部缺失降低覆盖率并提高缺失率；
- 额外边缘提高反向惩罚，相似错误图案不得仅凭局部边缘通过；
- 粗细候选不越界、不重复，分数并列按固定顺序；
- 相同输入和参数逐字段相同；取消不发布部分结果。

**验证**：

```bash
cargo test shape::distance
cargo test shape::matching
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：纯逻辑原型在合成样本上满足有限平移、有限旋转、破损和额外边缘判定目标。

---

### 步骤 5：运行调试样本并冻结算法参数

**目标**：仅用 tuning 组校准推荐阈值和允许的评分常量，再冻结参数供 qualification 组验证。

**主要文件**：

- `examples/shape_qualification.rs`
- `docs/qualification/shape-samples.md`
- 新建 `docs/qualification/shape-tuning-report.md`
- 必要的 `src/shape/` 常量和对应测试

**前置门禁**：必须已有足够真实 tuning 和 qualification 样本、明确标签及使用许可。缺失时监督者联系用户并停止，不得由 Worker 自行编造。

**实施内容**：

1. 接通资格 CLI 与生产原型 API。
2. 只运行 synthetic 和 tuning 组，记录逐样本指标和混淆情况。
3. 允许校准低/高边缘阈值、推荐匹配阈值和评分系数；不得查看 qualification 组结果后回调参数。
4. 冻结全部常量、搜索顺序和标签清单哈希，并记录决定依据。
5. 若需要改变管线、模板结构、搜索上限或输出语义，停止并由监督者先修订计划。

**验证**：

```bash
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group synthetic
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group tuning
cargo test shape
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：参数冻结记录不使用 qualification 组，所有推荐值有样本依据，算法结构未越过批准边界。

---

### 步骤 6：执行最终样本、性能、取消和资源资格

**目标**：在冻结参数上生成不可回调的分类、时间、取消和资源证据。

**主要文件**：

- `examples/shape_qualification.rs`
- 新建 `docs/qualification/shape-qualification-report.md`
- `docs/qualification/shape-samples.md`
- 资格测试辅助代码

**实施内容**：

1. 校验资格样本哈希后运行 qualification 组一次；失败不得改标签或偷偷调参。
2. 在最大 Frame、最大模板点数和最大搜索范围运行 release 基准。
3. 对每类取消检查点进行注入并测量最大观察延迟。
4. 计算并交叉检查所有临时缓冲区峰值公式。
5. 记录设备、CPU、内存、内核、Rust 版本、构建参数、样本数和 Git 提交。
6. 若当前环境不是参考工控机，自动化逻辑测试可以完成，但资格步骤不得标记完成；监督者必须联系用户在参考设备运行同一命令并回传完整输出。

**验证**：

```bash
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --group qualification
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --max-workload
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --cancellation
cargo test shape
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：最终资格样本分类符合冻结标签；最大执行低于 30 秒；取消目标和 10 秒硬门禁通过；资源上界可由代码常量和公式复算。

---

### 步骤 7：固定正式算子和系统规约

**目标**：将已经通过资格的实现语义写成阶段 5 可以独立实现的正式契约。

**主要文件**：

- 新建 `docs/core/Operators/ShapeTemplateMatch.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Scope/v2.md`
- `docs/README.md`

**实施内容**：

1. 固定身份、参数字段顺序、范围、关系校验顺序和稳定错误码。
2. 固定模板逻辑值、二进制布局、Base64、CRC、大小上限、解码首错和 `ConfigInvalid` 边界。
3. 固定预处理、搜索、评分、候选顺序、并列裁决和正常不匹配语义。
4. 固定输出字段、DecisionField、测量顺序、单位、范围和无匹配表示。
5. 固定确定性、显式输入、执行错误、取消检查点、最大取消响应和内存上界。
6. 固定模板构建后不可变、Plan 持有和任务结束释放边界。
7. 写明轮廓提取候选未来必须复用同一模板构造语义，但不定义阶段 6 GUI 消息。
8. 更新索引和 v2 标准算子集合文本；代码注册表仍不得变化。

**验证**：

```bash
git diff --check
```

人工交叉检查具体算子规约、配置格式、描述符、执行取消和资源文档对版本、大小、错误、输出、取消和所有权描述一致。

**完成标准**：正式规约无“待定义”项，阶段 5 不需要从原型实现反推业务语义。

---

### 步骤 8：阶段收尾、全量验证和最终审查

**目标**：核对阶段交付物、证明未注册原型，并完成项目级门禁。

**主要文件**：

- `docs/plan/v2/04-shape-algorithm-template.md`
- `docs/plan/v2/exec/04-shape-algorithm-template-log.md`
- 本阶段资格报告和索引

**实施内容**：

1. 对照阶段文件逐项确认样本、原型、模板、编码、规约、性能、取消和资源证据；只在存在提交和验证证据时勾选。
2. 记录每步提交号、验证命令、参考设备结果和遗留问题。
3. 检索确认预处理和模板构造没有生产重复实现。
4. 检索确认 `OperatorRegistry::formal()` 仍只含阶段 3 已有正式算子。
5. 确认不存在 GUI、App Controller、正式 Scheme 构建、可视化、尺度或透视实现。
6. 确认真实 qualification 组未用于调参，样本哈希与报告一致。

**最终验证**：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo run --release -p true-strike-tools --features shape-qualification --bin shape-qualification -- --check-reports
git diff --check
git status --short
```

之后由一个新的只读 Reviewer 复核阶段起点到当前 HEAD 的完整差异，重点检查：

- 正式规约与原型和资格报告一致；
- 样本分组没有泄漏或标签回调；
- 编码在大内存分配前拒绝非法输入；
- 算法确定性、候选并列、明显破损和额外边缘约束完整；
- 最大工作量、取消和内存资格具有可复现证据；
- 原型未进入正式注册表；
- 未混入阶段 5、6 或 GUI 变更。

Reviewer 发现阻塞问题时必须修正并重跑受影响门禁；无阻塞问题后提交收尾文档。

**GUI 测试说明**：本阶段明确不接入 GUI，因此没有 GUI 手工测试项。若实施中意外产生任何 GUI 变更，应视为范围偏差并停止，而不是由 Worker 自测。阶段 6 后续涉及 GUI 时，必须由监督者联系用户手工测试。

**完成标准**：阶段文件、原型、测试、样本、资格报告、正式规约、执行日志和 Reviewer 结论一致，工作区无未解释改动。

## 7. 步骤依赖和提交边界

```text
基线
  → 1 样本、依赖与工具骨架
  → 2 模板模型与编码
  → 3 预处理与模板提取
  → 4 距离、搜索与评分
  → 5 tuning 参数冻结
  → 6 qualification、性能、取消与资源
  → 7 正式规约
  → 8 收尾与最终审查
```

每一步必须由不同的新 Worker 执行并形成独立提交。除修复当前步骤外，不得复用 Worker 会话。步骤 5、6 的真实样本或参考设备若缺失，由监督者联系用户，不得委托 Worker 降低门禁。

## 8. 阶段完成标准

只有同时满足以下条件，阶段 4 才能标记完成：

1. 合成、调试和最终资格样本分离，并记录预期分类、原因和哈希；
2. 真实样本覆盖允许平移/旋转、超限、破损、额外边缘、相似图案、亮度变化和提取失败；
3. 固定预处理不依赖图像库默认值，不丢弃离散轮廓；
4. 有限平移和旋转在范围内通过，超限、明显破损及错误图案不通过；
5. 模板能够有界、自包含、确定地写入一个 v2 JSON 参数 Object；
6. 解码在大内存分配前拒绝非法字符、长度、计数、CRC、版本、坐标和上限错误；
7. 输出、评分、覆盖率、缺失率、方向、单位、候选顺序和并列裁决全部固定；
8. 不匹配、超限、破损和无待测边缘属于正常 Completed，而非执行错误；
9. 最大工作量低于检查超时，取消响应低于资格目标及应用硬门禁，临时内存有可复算上界；
10. 正式算子规约无待定义项，阶段 5 可以仅依据规约实现；
11. `OperatorRegistry::formal()` 未加入轮廓原型；
12. 未实现 GUI、App Controller 轮廓提取、正式可视化、尺度、透视、GPU 或外部模板资产；
13. 全量格式、Clippy、测试和资格报告检查通过；
14. 最终 Reviewer 无阻塞发现。
