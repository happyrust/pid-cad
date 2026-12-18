# 默认 P&ID 元件库标准、分类规范与实施交接报告

> 日期：2026-12-09
> 状态：4 项核心决策已确认，待接手实施
> 目标：以最新 SPPID 备份包为数据源，重构 `pid-cad` 的图例标准、分类树、连接点模型与默认元件库，作为平台默认标准交付

## 1. 移交说明与关联文档

本报告用于把默认元件库标准化与重构任务完整移交给接手工程师。文中全部数据源统计、文件哈希与代码耦合数量均来自 2026-12-09 对当前工作区的实测结果。

关联需求文档与既有规格如下。

- 业务类型库需求：`pid-cad/docs/pid-platform/requirements/20-type-library.md`
- 符号库与项目设置需求：`pid-cad/docs/pid-platform/requirements/30-symbol-library-and-project-settings.md`
- 图块导入规格：`pid-cad/docs/plans/2026-11-19-pid-symbol-block/SPEC-pid-symbol-block.md`
- 图例类型与位号配对规格：`pid-cad/docs/plans/2026-11-20-pid-symbol-identity/SPEC-pid-symbol-identity.md`
- 界面与现有能力映射：`pid-cad/docs/plans/2026-11-11-pid-ui-overhaul-map.md`
- 备份包数据清点：`pid-cad/docs/plans/2026-11-10-pid-backup-ui-coverage.md`

---

## 2. 已确认的 4 项核心决策

接手工程师在设计与编码时必须严格遵守以下四项已拍板决策，不得自行更改范围。

### 决策 1：默认标准策略与去项目化命名

1. 平台采用多标准并存架构（满足 `REQ-SYM-001`）。
2. 从最新备份包提取的元件库直接作为平台默认图例标准。默认标准 ID 设为 `default_ansi_si`，产品界面显示名称设为 `默认图例标准（ANSI/SI）`（或 `标准图例库（ANSI/SI）`）。
3. 产品 UI、资产目录名、块名、配置字段与对外文档中不得出现任何“苏桥”或“SQPlant”项目字样。仅在仓库内部构建脚本参数与本移交文档的“数据源核查”章节记录原始备份包文件名。
4. 不保留旧的 7 符号“内置示例标准”作为生产库。生产资产中彻底移除旧示例库，避免与新默认标准混淆。
5. 兼容清理约束：当前仓库有 31 个 `.rs` 源码文件直接引用 `PID_SYM_equipment_vessel`、`PID_SYM_valve_gate_valve` 等旧块名（含 `pid-cad/src/app/collab/` 下 15 个协同测试），且协同指纹（`SymbolLibrary::builtin_source`，标注为 `#97`）强依赖内置 JSON 内容。Phase 2 移除旧示例库时，必须同步把这 31 处测试引用迁移到 `#[cfg(test)]` 专用测试夹具或新默认库代表符号，确保全量回归测试全部通过。

### 决策 2：728 个 `.sym` 全量提取与按 `role` 分桶

1. 备份包内的全部 728 个 `.sym` 文件全部提取入库，不在采集端直接丢弃非工艺元件。
2. 每个符号必须携带 `role` 字段并严格归入以下五个语义桶：`element`、`connector`、`line_style`、`label_template`、`annotation`。
3. 绘图工具选项板（`pid_palette`）默认只展示 `element` 与 `connector`（实测合计约 548 个）。`line_style`（21 个）归入管线与信号线绘制工具，`label_template`（131 个）预留给属性标注系统，`annotation`（28 个）归入图纸注释与交叉缺口规则，严禁混入工艺设备选项板。

### 决策 3：双语命名与稳定溯源键

1. 保留 SPPID 原始英文相对路径（`source_path`）与英文原名作为稳定溯源键，保证从元件库放置的符号与从 `.pid` 图纸导入的图例在底层路径上一一对应。
2. 产品界面默认展示中文工程名称，并支持同时按中文名、英文原名和图例编码即时检索。
3. 首版中文名称基于中油与 `HG/T` 常用工程词典自动翻译生成，再对 94 张真实 `.pid` 图纸中的高频核心元件进行人工校准。

### 决策 4：分波次交付边界

1. 本波次聚焦以下交付物：多标准注册表与新 `SymbolLibrary` 数据模型、多级分类树、`pid-parse` 的 `.sym` 连接点与 `CatalogIndex.xml` 解码、业务类型树骨架（`types.json`）、可重跑的离线库生成工具、工具选项板与资产中心接入、94 张图纸高频元件核对。
2. `rules.rul`、`T_OPTIONSYMBOLOGY` 中的完整位号自动化规则与颜色条件规则引擎留到下一波次，不在本波次展开。

---

## 3. 数据源核查与实测基线

### 3.1 备份包版本比对

对工作区内所有备份归档进行脚本比对后，实测结果如下表。

| 数据源路径 | 文件时间戳 | `RefData~4~681.zip` 大小 | `.sym` 数量 | `.pid` 图纸数 | 实测结论 |
| --- | --- | ---: | ---: | ---: | --- |
| `pid-cad/资料/sppid备份包/Copyof_SQPlant.zip` | 2026-10-16 15:00 | 6,129,918 B（`sha256: 87459747a657`） | 728 | 94 | SavePlant 备份，额外含明文 `SPAPLANT/*.xml`（如 `T_Formats_0.xml`） |
| `pid-cad/资料/sppid备份包/SQPlant_21_p.zip` | 2026-10-15 23:05 | 6,129,918 B（`sha256: 87459747a657`） | 728 | 94 | Oracle 备份，含 135,118,848 B 的 `Export.dmp` 与 `PlantConfig.xml` |
| `pid-dev-data-bundle/D/work/plant-code/cad/pid-test-data` | 2026-07-19 20:15 | 5,510,126 B | 644 | 53 | 7 月旧备份包 |

关键事实如下。

1. 10 月的两个最新备份包中，符号库归档 `RefData~4~681.zip` 与图纸归档 `PlantData~2~711.zip`（37,038,347 B，94 张 `.pid`）字节级完全一致。
2. 10 月最新包相比 7 月旧包净增 84 个 `.sym` 文件，删减 0 个。新增符号主要位于 `Equipment/Heat Transfer Equipment`、`Equipment/Mechanical/Compressors`、`Equipment/Mechanical/Pumps`、`Equipment/Other Equipment`、`Equipment Components/Nozzles` 与 `Design/Annotation/Graphics`。
3. `Manifest.txt` 记录基础标准为 `RefPid = ANSI/IGR with &SI units`，并包含中油施工图本地化定制符号（如 `CPE Title Block Label.sym`）。

### 3.2 目录结构与 `CatalogIndex.xml` 精确对账

1. **目录树分布**：728 个 `.sym` 分布在 5 个一级目录、73 个叶级目录中，去掉文件名后的目录深度为 1 到 4 层。一级目录计数分别为：`Instrumentation` 290、`Piping` 229、`Equipment` 151、`Design` 35、`Equipment Components` 23。
2. **`CatalogIndex.xml` 索引缺口**：归档内的 `CatalogIndex.xml`（481,740 B，文件时间 2024-06-04）共登记 581 条 `CICatalogItem` 记录。将其路径规范化后与 zip 内 728 个 `.sym` 逐条对账，实测结果为：
   - 两边匹配：578 个；
   - zip 中存在但 `CatalogIndex.xml` 未登记：150 个（含 10 月新增的 84 个及部分本地定制元件，主要分布于 `Piping/Specialty Components` 22 个、`Equipment/Vessels` 19 个、`Piping/Valves` 19 个、`Equipment/Other Equipment` 17 个、`Equipment/Heat Transfer Equipment` 16 个、`Instrumentation/In-Line` 13 个、`Equipment/Mechanical` 9 个）；
   - `CatalogIndex.xml` 登记但 zip 中缺失：3 个（`design\annotation\labels\text.sym`、`design\clone of drawing revision (1).sym`、`design\drawing revision .sym`）。
3. **处理原则**：构建生成器必须以 zip 内的 728 个 `.sym` 文件树为全集。`CatalogIndex.xml` 仅作为已登记 578 项的 `ItemType / Class / Subclass / Type / IsDefForType` 优先元数据来源。未登记的 150 个符号按其所在目录规则及 `Export.dmp` 中的实际引用推断 `ItemType`，并全部写入构建对账清单供人工复核。

### 3.3 728 个 `.sym` 功能分桶统计

按目录语义与 `CatalogIndex.xml` 的 `ItemType` 对全部 728 个文件统计，分布如下表。

| 语义角色（`role`） | 涵盖目录 / `ItemType` | 实测数量 |
| --- | --- | ---: |
| `element`（工艺元件） | 仪表/控制阀/逻辑功能/执行机构（254）、管道阀门/管件/消防（160）、工艺设备（103）、设备管口（17） | 534 |
| `label_template`（标签模板） | `Labels - Equipment`、`Labels - Piping Segments`、`Labels - Piping Components`、`Labels - General Instrument`、`Label` 等 | 131 |
| `annotation`（注释与缺口） | `Design`（不含 `Labels`，24）、`Gaps` / `_Gap`（4） | 28 |
| `line_style`（管线/信号线样式） | `Piping/Routing`（8）、`Instrumentation/Signal Line`（13） | 21 |
| `connector`（连接与分割符） | `Piping/Piping OPC's`、`Instrumentation/Instrument OPC's`（10）、`Piping/Segment Breaks`（4） | 14 |
| 合计 | — | 728 |

注：个别目录边界项（例如 `Segment Breaks` 归入 `connector` 或 `annotation`）可在 Phase 3 生成器配置文件中微调，上表为按当前目录结构的精确计数。

### 3.4 配套规范文件清单

除 `RefData~4~681.zip` 外，备份包内还包含以下与后续阶段相关的规范资产。

- `RefData~4~680`（`rules.rul`，379,785 B）：位号与工程规则定义（留待下一波次）。
- `RefData~4~683`（`ProjectStyles.spp`，122,880 B）：OLE 容器样式库。
- `RefData~4~703`（`exportlayer.xlsx`，9,435 B）：图层导出映射表。
- `RefData~4~804.zip`：`SPPIDDataMap.xml`（3,678,496 B）与历史版本、`CatalogIndex.mdb`（327,680 B），提供 SPPID 业务类与枚举值映射参考。
- `SQPlant_21_p.zip` 内的 `Export.dmp`（135,118,848 B）：Oracle 导出的全库转储，包含 `SQPLANTPIDD` 数据字典表与 `T_OPTIONSYMBOLOGY` 等表。

---

## 4. 现有代码现状与 5 大技术差距

### 4.1 涉及的核心文件

- `pid-cad/assets/pid-symbols.json`：现有默认符号库（156 行，1 套标准，3 分类，7 个手工定义符号）。
- `pid-cad/assets/pid-types.json`：现有默认类型库（72 行，仅 `EQUIPMENT`、`VESSEL`、`TANK`、`PUMP` 4 个类型）。
- `pid-cad/src/pid/symbols.rs`：`SymbolLibrary` 加载、校验与块实例化逻辑（1,257 行）。
- `pid-cad/src/pid/type_lib.rs`：`TypeLib` 类型树、分组、要素与规则继承模型（603 行）。
- `pid-cad/src/io/pid_sym_census.rs`：`.sym` 批量解码普查模块，当前把解码结果归为 `SuccessDrawable`、`SuccessEmptyBody`、`PartialNotDrawn`、`Failed` 四档。
- `pid-cad/src/io/pid_backup_browse/symbol_file.rs`：单个 `.sym` 预览扁平化与读取逻辑。
- `pid-cad/src/ui/window/pid_palette.rs`：设计区 P&ID 符号调色板渲染与交互。
- `pid-cad/src/app/commands/pidpalette.rs`：`PIDPALETTE` 与 `PIDINSERT` 命令，以及 `author_type_of` 类型归并。
- `pid-cad/src/app/pid_shell/assets_studio.rs` 与 `symbols.rs`：工作区「标准与模板」的目录浏览与未接入的「07 标准图例定制」屏幕。
- `pid-parse/src/symbol_library.rs`：SPPID `.sym` OLE 复合文档解析器，已解码 7 类 `SymbolPrimitive`（`Line`、`Circle`、`Arc`、`Polyline`、`Text`、`BSpline`、`Boundary`）和正常视图裁剪。

### 4.2 必须弥合的 5 个技术差距

| 编号 | 维度 | 当前实现 | 目标要求 | 差距说明 |
| --- | --- | --- | --- | --- |
| G1 | 标准容器与规模 | 单文件只写死 1 个 `standard` 字符串，7 个符号，4 个业务类型 | 多标准注册表，默认库即含 728 个符号与完整 17+ 类型树，且无项目名称硬编码 | 必须将 `SymbolLibrary` 升级为 `SymbolStandardRegistry` 与分片加载结构 |
| G2 | 分类层级 | `Vec<SymbolCategory>` 只有一层扁平数组 | 73 个叶目录组成 2 到 4 层树，符合 `REQ-SYM-002` 至少 3 层要求 | `SymbolCategory` 需支持递归 `children`，UI 选项板与资产中心需改为树/级联浏览 |
| G3 | 几何与样式 | `Geometry` 仅 5 种无样式图元，缺填充、样条、颜色、线型、线宽和文字对齐 | `pid-parse` 已解码 `Boundary`、`BSpline`、样式颜色、线宽与文字排布 | 必须扩展 `Geometry`（新增 `Fill`、样条采样或 `Spline`、样式字段），否则实心阀门与设备符号绘制失真 |
| G4 | **连接点（关键缺口）** | `PortKind` 只有 `Equal`/`Reducing`/`Blind`，缺 `Signal`；且 `pid-parse` 目前跳过 `.sym` 连接点记录 | `REQ-SYM-005` 要求 `Equal`/`Reducing`/`Signal` × `In`/`Out`/`Bidir` 9 种组合；放置与打断管线依赖精确端口坐标 | **必须在 `pid-parse` 补齐 `.sym` 连接点记录解码**，否则几百个元件无法自动吸附管线和信号线 |
| G5 | 测试与协同强耦合 | 31 个 `.rs` 文件（含 `src/app/collab/` 下 15 个测试文件）硬编码 `PID_SYM_equipment_vessel`、`PID_SYM_valve_gate_valve` 等旧块名，且 `builtin_source()` 参与协同指纹 `#97` | 生产库移除旧 7 符号示例，不得让旧块名残留于默认库 | 必须把旧块名依赖隔离到测试夹具或迁移到新默认库代表符号 |

---

## 5. 默认元件库技术标准与数据规范

### 5.1 资产目录与标准注册表布局

将 `pid-cad/assets/pid-symbols.json` 升级为面向多标准的目录结构（以下路径均相对于 `pid-cad/assets/`）。

```text
assets/
├── pid-types.json                           # 同步升级为默认完整业务类型树（或由 standards 下挂载）
└── symbol-standards/
    ├── registry.json                        # 多标准清单与默认标准指针（default: "default_ansi_si"）
    └── default_ansi_si/
        ├── manifest.json                    # 标准元信息：id / name / ref_basis / version / counts
        ├── categories/                      # 按顶层大类拆分 JSON，避免单文件膨胀导致审阅与加载卡顿
        │   ├── equipment.json
        │   ├── equipment_components.json
        │   ├── piping.json
        │   ├── instrumentation.json
        │   └── design.json
        ├── types.json                       # 默认业务类型树与属性分组骨架
        ├── symbol-type-map.json             # 符号块名 <-> 业务类型映射表
        └── census-report.json               # 全量 728 符号构建体检、缺失索引与复核报告
```

构建辅助输入文件放在仓库工具或数据配置目录（例如 `pid-cad/tools/symbol-builder/`），不打包进前端运行资产：

- `i18n-zh.json`：目录名与符号名中英文词典及人工校准表；
- `ports-override.json`：少数连接点缺失或需手工修正流向的覆写清单；
- `role-override.json`：目录边界项的角色人工修正清单。

### 5.2 分类树、稳定 ID 与编码规范

1. **分类树模型**：`SymbolCategory` 支持递归嵌套（最多 4 层），字段约定如下。
   - `id`：ASCII 小写标识符 `[a-z0-9_]`（同父节点下唯一）。
   - `code`：分类编码（如 `EQ`、`EQ-VS`、`PP-VL-2WC`）。
   - `label_zh`：中文工程分类名。
   - `label_en`：SPPID 原始目录英文名。
   - `source_dir`：原始目录相对路径（如 `Piping/Valves/2 Way Common`）。
   - `order`：排序序号。
   - `children`：子分类数组。
   - `symbols`：直接挂在本分类下的符号数组。
2. **一级专业大类映射**：
   - `equipment`：工艺设备（对应 `Equipment`）
   - `equipment_components`：设备管口与附件（对应 `Equipment Components`）
   - `piping`：管道与阀门（对应 `Piping`）
   - `instrumentation`：仪表与自控（对应 `Instrumentation`）
   - `design`：图纸注释与图框（对应 `Design`）
3. **符号标识规范**：
   - `source_path`：原始相对路径（例如 `Piping/Valves/2 Way Common/Ball Valve Type 2.sym`），全库唯一，也是与 `.pid` 导入图例互通的权威键。
   - `id`：由 `source_path` 规范化生成稳定 ASCII `[a-z0-9_]` ID；清洗后若发生重名碰撞，自动追加 `source_path` 的 6 位 SHA-256 短哈希，确保重跑构建器 ID 永不变化。
   - `code`：展示用标准图例编码，格式 `SYM-<大类缩写>-<序号>`（例如 `SYM-PP-001`）。
   - `block_name`：CAD 块定义名，格式 `PID_SYM_<category_id>_<symbol_id>`（或受长度限制时做稳定缩短并校验全库无重名，同时不得包含任何项目名）。
   - `is_default_for_type`：布尔值，继承自 `CatalogIndex.xml` 的 `IsDefForType=True`，在选项板同类排序中置顶。

### 5.3 符号角色与平台消费契约

| `role` 枚举值 | 调色板可见 | 允许 `PIDINSERT` | 允许打断管线（`PIDFITTING`） | 下游归属模块 |
| --- | :---: | :---: | :---: | --- |
| `element` | 是 | 是 | 按连接点类型（2 端等径/异径可插管） | 元件选项板、BOM、属性与位号系统 |
| `connector` | 是（独立分组） | 是 | 否（绑定管段/信号线端点） | 跨页连接（`PIDCONNECTOR`）与管段分割 |
| `line_style` | 否 | 否 | 否 | `PIDPIPE` 管线与信号线线型选择器 |
| `label_template` | 否 | 否 | 否 | 后续属性自动标注与标签编辑器 |
| `annotation` | 否 | 否 | 否 | 图纸注释工具与管线交叉缺口规则 |

### 5.4 几何、单位、坐标系与样式规范

1. **单位与精度**：`.sym` 源坐标单位为米（`m`），提取时统一乘以 `1000.0` 转换为毫米（`mm`），坐标四舍五入保留 4 位小数（0.0001 mm，与 `SPEC-pid-symbol-block.md` 一致）。
2. **坐标原点**：严格保留 `.sym` 原始插入基准点 `(0, 0)`，严禁按几何包围盒重算居中偏移。原因：导入 `.pid` 图纸时插入点遵循 `.sym` 原始基准点，改变原点会导致管线端点和图面位置整体错位。
3. **视图裁剪口径**：只提取 `pid_parse::symbol_library::SymbolGeometry::displayed()` 返回的正常视图（Normal View）图元，自动剔除伴热、保温、施工辅助线和隐藏图层。
4. **图元类型与样式扩展**：
   - `Line`、`Polyline`、`Circle`、`Arc`、`Text`：补充可选样式字段 `color: Option<[u8; 3]>`（`None` 表示随图层/颜色规则）、`line_weight_mm: Option<f64>`、`line_type: Option<String>`。`Text` 补充 `alignment` 与 `rotation_deg`。
   - `Fill`（对应 `SymbolPrimitive::Boundary`）：保留外环与内孔多段线回路以及实心/填充标志，确保黑三角阀门、止回阀与仪表实心标记正确渲染。
   - `BSpline`：提取阶段按最大弦高误差（如 `0.05 mm`）采样为 `Polyline`（或增加原生 `Spline` 变体并在渲染与 DWG 导出两端同步支持）。推荐首版提取期采样为高精度闭合/开放 `Polyline` 并保留原始参数，降低渲染与 DWG 往返风险。
5. **`NULL` 占位文字处理**：`.sym` 中 `igTextBox` 经常存在内容为 `NULL` 或属性占位符的文本记录。禁止把 `NULL` 作为静态文字写入 `geometry`。改为在构建期剥离 `NULL` 文本，将其坐标与字高/对齐信息存入 `label_anchors` 字段，供后续自动标注系统使用。

### 5.5 连接点（Ports）与质量门禁规范

1. **连接点数据模型**（完全对齐 `REQ-SYM-005`）：
   - `index`：`u32`（从 `1` 起；设备管口固定以连接点 `1` 对接设备本体）。
   - `name`：端口角色名（如 `P1`、`P2`、`S1`）。
   - `at`：`[f64; 2]`（毫米坐标，与 `.sym` 原点同一坐标系）。
   - `type`：`PortKind` 扩展为 `equal`（等径）、`reducing`（异径）、`signal`（信号线）、`blind`（盲端，仅兼容用途）。
   - `direction`：`PortDir` 为 `in`（流入）、`out`（流出）、`bidir`（双向）。
   - `angle_deg`：`Option<f64>`（端口外法向角，供管线连接与流向箭头推导）。
2. **两级提取与校验策略**：
   - **一级解码（主路径）**：由 `pid-parse` 直接解码 `.sym` 中的连接点记录与 `ConnectPoints` 图层信息，输出真实坐标、序号与类型。
   - **二级校核与覆写**：直通管件与阀门校验双端口与原点共线对称（如 `y = 0`，角度 `0° / 180°`）；通过 `ports-override.json` 对少数二进制缺口或异常方向进行人工纠正，生成器每次执行自动合并覆写表。
3. **四档体检门禁**（基于 `pid_sym_census`）：
   - `Drawable`（完整解码且至少 1 条可画图元）：设为 `status = active`，进入对应角色列表。
   - `EmptyBody`、`Short`、`Failed`：全部标记为 `status = inactive`，保留在库元数据与 `census-report.json` 中供查核，不进入绘图选项板。

### 5.6 业务类型树（`types.json`）与映射规范

1. 以单一根节点 `PID_OBJECT`（P&ID 对象）重构 `types.json`，沿 `CatalogIndex.xml` 与 `SPPIDDataMap.xml` 展开四大主支，覆盖 17+ 真实业务类型：
   - `EQUIPMENT`（`VESSEL`、`EXCHANGER`、`MECHANICAL`、`EQUIPMENT_OTHER`、`NOZZLE`）
   - `PIPING`（`PIPE_LINE`、`PIPE_RUN`、`PIPING_COMP`、`VALVE`、`FITTING`、`SPECIALTY`、`FIRE_SAFETY`、`OPC_PIPE`）
   - `INSTRUMENTATION`（`INSTRUMENT`、`CONTROL_VALVE`、`INLINE_INSTRUMENT`、`DCS_FUNCTION`、`ACTUATOR`、`SIGNAL_RUN`、`INSTR_LOOP`、`OPC_INSTR`）
   - `ANNOTATION`（`ITEM_NOTE`、`LABEL`、`AREA_BREAK`、`PACKAGE`）
2. 每个类型节点预置基础属性分组与核心数据要素（来源参照 `Export.dmp` 中的 `SQPLANTPIDD` 与 `SPPIDDataMap.xml` 枚举项），本波次保持现有 `TagRule` 兜底规则正常生成位号，复杂多段格式引擎留待下一波次。
3. 每个 `element` 与 `connector` 符号在 `symbol-type-map.json` 中必须至少映射到一个合法的 `types.json` 类型编码，同时携带 `sppid_meta: { item_type, class, subclass, type }` 四元组以便跨格式互认。

---

## 6. 分阶段实施计划与验收门禁（Phase 0 ~ Phase 5）

工作必须按以下 6 个可验证单元顺序推进，前一阶段门禁未绿灯不得进入下一阶段。

### Phase 0：728 个 `.sym` 全量解码普查与连接点二进制探查

- **目标**：量清全部未知事实，确定连接点字节布局与高频元件清单。
- **核心任务**：
  1. 在 `pid-cad` 上对 `Copyof_SQPlant.zip` 的 `RefData~4~681.zip` 全部 728 个 `.sym` 运行 `pid_sym_census`，输出 `Drawable / EmptyBody / Short / Failed` 精确清单。
  2. 在 `pid-parse` 上抽取阀门、设备、管口、仪表、控制阀、OPC 各 5 个样本 `.sym`，分析 `ConnectPoints` 图层及连接点 PSM 记录的字节偏移、坐标、序号与工艺/信号区分字段。
  3. 扫描 `PlantData~2~711.zip` 全部 94 张 `.pid` 图纸，统计 728 个 `.sym` 的实际引用次数，输出高频元件清单（Top 100）。
- **验收门禁**：产出可复现的普查统计报告与连接点记录字节规格说明；解码失败项与空本体项 100% 定位到具体文件与原因。

### Phase 1：`pid-parse` 连接点与 `CatalogIndex.xml` 解码补齐

- **目标**：让转换库完整输出 `.sym` 的几何、样式、连接点与目录索引元数据。
- **核心任务**：
  1. 在 `pid-parse/src/symbol_library.rs` 新增 `SymbolConnectPoint` 结构体及连接点解码逻辑，挂入 `SymbolGeometry`。
  2. 在 `pid-parse/src/backup/` 新增 `CatalogIndex.xml` 解析器，输出 `ItemType`、`Class`、`Subclass`、`Type`、`CatalogItem`、`IsDefForType`。
- **验收门禁**：
  1. `pid-parse` 单元测试覆盖 2 通阀、3 通/4 通阀、设备管口、控制阀（含信号点）、仪表与 OPC 的连接点坐标与类型断言，全绿通过。
  2. 对 581 条 `CatalogIndex.xml` 记录解析零报错。

### Phase 2：`pid-cad` 数据模型升级与旧测试解耦

- **目标**：按第 5 节规范升级 `SymbolLibrary` 与 `TypeLib`，同步清除旧 7 符号示例的生产耦合。
- **核心任务**：
  1. 升级 `pid-cad/src/pid/symbols.rs`：引入 `SymbolStandardRegistry`（支持多标准加载、切换与 `LEGEND_STANDARD_LOCKED` 锁定）、递归 `SymbolCategory`、符号 `role` / `status` / `code` / `source_path` / `label_anchors`、`Geometry::Fill` 与样式字段、`PortKind::Signal` 与 `angle_deg` / `index`。
  2. 升级 `pid-cad/src/pid/type_lib.rs`（如有必要扩充父链与分类映射支持）。
  3. 处理仓库内 31 个引用 `PID_SYM_equipment_vessel` 等旧块名的 `.rs` 文件与协同指纹 `#97`：抽离最小测试专用夹具或切换为新默认库基准符号，彻底删掉生产资产中的旧示例标准。
- **验收门禁**：`cargo test` 全量通过（含 `src/app/collab/` 全部协同测试、DWG 往返测试、DRC 与 BOM 测试）；标准锁定返回 `LEGEND_STANDARD_LOCKED` 单测通过。

### Phase 3：开发确定性离线构建工具并生成默认资产包

- **目标**：通过工具链自动产出可审计、可重跑的默认元件库与类型库资产，禁止手工拼写 728 份 JSON。
- **核心任务**：
  1. 开发离线构建二进制或脚本（例如 `pid-cad/src/bin/build_default_symbols.rs`），读取备份包 `RefData~4~681.zip`、`RefData~4~804.zip`、`Export.dmp` 及人工词典/覆写表。
  2. 执行过滤与转换：米转毫米、剔除 `NULL` 占位文本、应用 `SymbolGeometry::displayed()`、按 `role` 分桶、生成稳定 ID 与图例编码、绑定业务类型并输出 `census-report.json`。
  3. 填充 `assets/symbol-standards/default_ansi_si/` 与 `assets/pid-types.json`。
- **验收门禁**：
  1. 连续两次运行生成器，输出的全部 JSON 文件逐字节一致（确定性）。
  2. 自洽校验脚本通过：所有 `active` 符号 `geometry` 非空、坐标全为有限数、块名与 ID 全局唯一、`symbol-type-map.json` 中 100% 类型编码命中 `types.json`、`element` 类高频元件端口数与对称性通过自动校验。

### Phase 4：选项板、绘图命令与标准图例界面适配

- **目标**：让用户在绘图工作区与「标准与模板」工作区中能够浏览、检索并正确放置全量默认元件。
- **核心任务**：
  1. 升级 `pid-cad/src/ui/window/pid_palette.rs`：支持多级分类树/级联导航、中英文名与编码即时过滤、仅显示 `element` + `connector`（隐藏 `label_template` / `line_style` / `annotation`）、图标渲染补齐 `Fill` 填充与样式颜色。
  2. 适配 `pid-cad/src/app/commands/pidpalette.rs` 与 `pidpipe.rs`：新符号正常执行 `PIDINSERT` 与 `PIDFITTING`（管段自动打断并吸附端口），支持 `Signal` 端口吸附信号线，`line_style` 接入管线线型选择。
  3. 适配 `pid-cad/src/app/pid_shell/assets_studio.rs` 与 `symbols.rs`：展示标准切换条（默认选中 `默认图例标准（ANSI/SI）`）、多级分类树、符号详情与类型映射。
- **验收门禁**：
  1. 使用真实 GUI 窗口（务必带 `--backend vulkan`）驱动验证：搜索球阀/立式容器/变送器 → 预览完整无 `NULL` 乱码 → 放置并打断管线 → 另存 DWG 后重新打开图块与属性完整。
  2. 抽取 94 张图纸中引用最高的 20 个元件，比对画布渲染图与 SPPID 导出图轮廓，肉眼与几何边界一致。

### Phase 5：中文化词典精修与规范收口

- **目标**：完成工程级中文命名校准，并固化维护文档。
- **核心任务**：
  1. 对照 `Export.dmp` 与 94 张实图，对 Top 100 高频元件及全部 73 个分类目录做人工中文名称校审（遵循中油与 `HG/T` 习惯，消除机翻痕迹）。
  2. 检查产品界面、资产文件名与对外文档，确认没有任何项目专有名词泄漏。
  3. 更新生成器说明文档，保证任意开发人员拿到新备份包即可一键重跑更新。
- **验收门禁**：Top 100 高频元件中英文与编码搜索准确；全量文档与构建脚本可在无口头交接下独立复现。

---

## 7. 移交清单与已知陷阱（Pitfalls）

接手工程师开展 Phase 0~4 时，请优先规避以下 6 个已实测确认的陷阱。

1. **陷阱 1：盲信 `CatalogIndex.xml` 会丢掉 150 个元件**。`CatalogIndex.xml` 最后更新于 2024-06-04，漏掉了 2026 年新增的 84 个符号及大量本地定制符号。必须扫描 zip 内全量 728 个 `.sym` 文件树，把 `CatalogIndex.xml` 仅作可选元数据增补。
2. **陷阱 2：直接渲染 `.sym` 文本会导致图面满屏 `NULL`**。SPPID 符号模板里的文字记录用 `NULL` 作为动态属性占位符，入库时必须剔除并转为 `label_anchors`。
3. **陷阱 3：擅自居中几何坐标会破坏导入互通与端口对齐**。必须保持 `.sym` 原始 `(0, 0)` 插入基准点不变，只做米到毫米的尺度换算（×1000）。
4. **陷阱 4：未解码连接点就猜中心或包围盒端点**。控制阀、偏心变径、三通、仪表和设备管口的连接点往往不在几何外框几何中心。必须在 Phase 1 解码 `.sym` 连接点记录，再用人工覆写表兜底。
5. **陷阱 5：直接删掉 `pid-symbols.json` 导致协同和回归测试大面积失败**。仓库 31 个 `.rs` 文件硬编码旧块名，且协同指纹 `#97` 依赖内置库哈希。必须在 Phase 2 把测试夹具与生产默认库拆开。
6. **陷阱 6：在 Windows DX12 后端下验收渲染结果**。根据本仓库实测记录（`2026-11-10-pid-backup-ui-coverage.md` §1.3），部分机器默认自动选用 DX12 时模型视口渲染为空白。Phase 4 进行真实窗口视觉验收时，请显式传入 `--backend vulkan`。
