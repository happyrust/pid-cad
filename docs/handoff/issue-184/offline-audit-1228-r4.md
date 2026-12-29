# #184 · 第四轮离线复算与 #190 映射复核

**P1-1228-R2 保持 OPEN。** [本轮接续](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8156459026) · [调度](https://github.com/happyrust/pid-cad/issues/195#issuecomment-8156439719) · [工具边界](https://github.com/happyrust/pid-cad/issues/195#issuecomment-8022802197) · [三轮合入](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8061842635) · [R3](offline-audit-1224-r3.md) · [#190 口径](../issue-190/offline-audit.md)

本轮完成定义、实际取值及历史实物的独立复算。指定版本的首图和 92 幅全量五件及配套回执尚未移交 B 线。当前能确定 112 个未解析目标、另 3 个列表目标和一组组件端点缺口。历史选样即使严格格式无违规，仍可见组件缺口和重复端位。离线结果不授权签发。

## 版本与分母

| 依据 | 本轮实际用途 |
| --- | --- |
| 项目集成头 `f0a141d70b34ceb079ffcc6072ce6ec2656d3a0f` | 远端、远踪与专树起点一致。沿用已合入的三轮对账。核 #285 两批逐图表、发布规范、类变体和阀型配置。主树 main 未用作候选 |
| pid-parse `b89a1ee862a4607422168d1a860b5a79b64d5147` | 核 `catalog.rs`、`codelist_values.rs` 和 `unit_values.rs` 的 Git 对象。只读同版源码与既有测试 |
| SQ4 交接的三件定义和 SQ5 中三份相同的 M1 | 每轮分别取一份 Map，第三份独立反查。三件定义的 Scope 为 Schema，版本 04.02.17.01、软件 10.00.00.0113。Map 为 ToolSchema 07.01.00.00、软件 10.00.36.0023。Data / Meta 头的软件版本为 10.00.31.0023。旧 04.02.10.02 留作错版反例 |
| R3 项目库 `b7dfaa312` | 复读封存的首图和 92 幅逐图记录，各 DWG、DXF 两轮。逐图回对当轮账本、三件摘要及图集 Coverage 摘要。未用本轮参照重新转换图集 |
| 旧首图原始五件 | 两格式各两轮，分别核 PID、Data、Meta、Coverage 及单页 PDF 可读性。缺新版独立回执和库本体清单，未作为新版 bundle 验收 |
| `1ea58e991` 旧入口 | R003、R010、R024 三组，默认、显式 v1、显式 v2 各两轮。v2 比对同轮独立单图输出。R024 仍为历史隔离例，不补认原件 |

原始输入、逐图表、来源索引、路径、摘要、命令参数和失败现场仅存 B 线本机按单按轮隔离目录。未使用留出、现场、数据库、受管发布或接收环境。

## 同版复算

- 三件定义与 Map 先核内容锁和版本。工具侧 31 类、1,818 属性、1 关系。694 条正向属性路径中 265 条有处理条件。沿所属工具类、属性、列表、来源值、正向目标和目标类或接口追溯，再查两套定义的 Realizes、Implies、Exposes 和 ScopedBy。反向关系不充当正向证据。
- `MapEnumToEnum` 有 1,921 条边，其中 189 条单位边。1,499 个不同目标中，112 个在两套定义均未命中。50 个能追到正向属性路径，62 个未找到。保留所有缺项，未在样本出现的目标仍须解释。
- **新增列表差异**　1,022 条 `MapPropertyMapEnumList` 引用中，6 个工具属性各有 1 条引用指向合计 3 个未声明列表。第三份 Map 与三件定义也未见这 3 个目标，所涉属性没有其他已声明列表。其正向属性名与当前 Data 允许字段无同名交集。与上述 112 个目标交集为 0，后续核启用扩展和处理条件。
- `catalog.rs` 的 PID 侧覆盖 21 类，数据库侧另有通用回退 PIDItem。核 237 个类变体、284 个类和接口组合、184 个字段组合，其中 41 个公共字段、13 个单位字段。单位字段分别核两侧作用域、默认 SI 和成员关系。未推出现场显示单位、换算或压力基准。
- 58 条内置层级链共 87 个不同节点、77 条相邻边，保留 EqType0 至 EqType6。分别核两套定义的根、唯一父级及相邻顺序。两项图纸文字常量只在 IDocument 对应字段精确匹配时单列，另核两项特殊件码。
- 15 种业务及表示关系的 58 组有序端点全局可达 58 组、PID 组件可达 57 组。`PipingPortComposition` 的 PIDPipingPort → PIDProcessEquipment 仍缺组件依据。端序、端位占用、端口归属和 Tap 分开复核。Meta 核 File → DocumentVersion、DocumentRevision → 文档、文档 → DocumentVersion 三条有向边。

### 实际取值

以下是单组读数。不同输入范围不累加。组合键为类、接口、字段和去掉前缀的枚举值。每次实际使用只计一类。

| 输入 | 使用次数 | 组合 / 不同值 | 有处理条件的字段路径 | 仅 Map 目标命中 | 仅类变体命中 |
| --- | ---: | ---: | ---: | ---: | ---: |
| R3 项目库首图 | 249 | 30 / 22 | 43 | 120 | 86 |
| R3 项目库 92 幅 | 78,101 | 65 / 42 | 15,209 | 36,049 | 26,843 |
| 旧 v2 三图 | 5,607 | 87 / 67 | 883 | 2,554 | 2,170 |

92 幅的三组组合数分别为 9、37、19。15,209 次带条件的路径分布在 PipingConnectorType 11,774、InstrumentLocation 2,298、ProcFunc 892、EqType0 245。42 个值中有 9 个在 Map 正向目标外，112 个未解析目标在本组使用 0 次。单值命中、变体声明、字段有处理条件都不足以确认插件实际选择。没有把这些次数列为通过数或错误数。

## 身份、端序和单位

- R3 每组 42,056 个业务对象、35,144 条有向业务关系、22,276 个图模绑定。三类阀 GV 101、GLV 779、BV 1,807，共 2,687 个，2,058 个带后缀。End1 / End2 / Tap 为 784 / 1,180 / 0。按端口反查宿主及角色，每轮连同两格式首图核 5,398 个阀实例、186 套 Meta。每组 55 项泄放压力保留 MPa 及宿主。XF00 工程对象名为 0。
- 每组 1,973 条阀直接口径有英寸单位，714 个缺直接口径，101 个型号空串。空接口、缺字段、空串、已写值和候选描述分列。以精确分数核英寸，未按邻管或类型描述填值。MPa 与 MPag 分开，无法判定的单位和宿主留待核实。
- R3 首图 145 个业务对象、129 条业务关系、75 个绑定，12 阀的 End1 / End2 / Tap 为 9 / 7 / 0。另核旧首图四套实物，每套 75 个绑定、45 次符号放置、15 个定义，逐图元回读 8 个球阀、4 个截止阀的视图。每套 75 条动态属性按小端读图元号和长度，分别反转这两个字段的 150 个内存反例全部拒绝。未改原件。
- 三图默认 / v1 / v2 每轮严格格式问题分别为 24 / 6 / 0。v2 有 2,269 个绑定，1,951 条信号端口归属。全对象公称直径 931 项 in、298 项 mm、713 项缺字段，泄放压力 2 项 MPa。R003、R010 分别命中 6、12 处组件端点缺口，R010 另有 1 处重复 End。R024 在本组无上述问题。路径为空和版次显示名不同单列，接收端如何定位另验。
- [历史入口](integration-handoff.md) 的原始可比 93 对、扩展 94 对、备份匹配 92 对分别保留。历史严格差异 19,026 项，匹配子集 18,180 项，按名归零不能放行。历史 12 幅补充样本及整批配置回归本轮未重跑。

### #285 复验次序

将 [第一批](../issue-285/sheet-counts.csv)、[第二批](../issue-285/batch-b.csv) 与 R3 前身、变更表按 92 幅代号对齐。逐幅核阀数净变化、拦截增量和图形总量。按下表从上到下只领一次，逐图保留所有风险标签。

| 优先项 | 命中幅数 | 去重后本项新增幅数 |
| --- | ---: | ---: |
| 同号异图前身 | 15 | 15 |
| R3 探针未续配、改绑或新增 | 14 | 14 |
| 第一批记录变化 | 18 | 4 |
| 第二批增加待核或补本体 | 48 | 29 |
| 带号数超过建议数 | 45 | 4 |
| 重号组 | 32 | 9 |
| 其余纳入全量对照 | 92 | 17 |

第一批探针跟踪 16 个未续配、12 个改绑、2 个新增。逐幅带号总数减建议总数合计 162，作为待核线索。需以实际五件逐个核候选、完整后缀、视图、图元、表示、模型和端口。15 幅前身风险中有 10 幅可过重号预检。相同 Meta 与局部图元号均不足以确认同一幅图。首图升格与直出 7 处阀端角色差异也待共同版本。

## 复跑入口

使用 Python 3.12 和 [独立对账工具](../../../scripts/sppid/owner_review_batch.py)。输入均为获准的本机普通文件，使用绝对路径，不跟随链接。按 [v2 配置示例](owner-v2.example.json) 指定三件定义，Map 单独指定。`--levels` 指向锁定的 `src/publish/codelist_values.rs`，同目录须有同版 `catalog.rs` 和 `unit_values.rs`。先独立锁定清单与来源，不能从待查件自行派生验收依据。

清单是 UTF-8 JSON，顶层仅含 `revision`、`parser_revision`、`mode`、`plant`、`sheets`。前两项用完整提交号，厂区与锁定 v2 配置一致。每轮、每种格式、每个入口单列，`sheets` 非空，文档号和名称不得重复。

1. `xml` 逐行只含 `data`、`data_sha256`、`meta_sha256`、`doc_uid`。由同目录同名前缀的 `_Data.xml` 定位 `_Meta.xml`。只记清单所列配对，历史 XML 的来源版本与本轮工具参照分列。
2. `bundle` 限本轮集成头。每行另加 `expected`、`observed`、`observed_sha256`、`receipt`、`receipt_sha256`、`catalogue`、`catalogue_sha256` 和 `version`。`expected` 含独立的 `source`、`frame`、`predecessor` 三个小写 SHA-256。`observed` 为独立核图记录路径，记录含这三项及 `revision`、`doc_uid`、`pid_sha256`、`data_sha256`、`meta_sha256`。`version` 含字符串 `revision`、`version`、`date`、`path`，末项仅记路径类别。工具核对外部记录的一致性，原图及前身判断须有独立来源。
3. `receipt` 为冻结批次回执，`catalogue` 为独立符号本体清单。复用 [三件和批次回读](../../../scripts/sppid/pid_candidate.py)，另核同名前缀 `.pid`、`_Coverage.json`、`.pidplot.pdf` 与 XML 对共五件。逐个图元对照 PID 视图与 Coverage，核变体、三级类型、型号和口径来源。零阀图可省略空数组，有阀漏报仍拒绝。回读全部所选文件及辅助摘要，禁止覆盖旧报告。清单子集的结果不能代表整个回执已复验。

~~~powershell
Get-PSDrive -Name D,E
python -B scripts/sppid/owner_review_batch.py --config $config --map $map --levels $levels --manifest $manifest --manifest-sha256 $independentPin --revision $sourceRevision --out $freshReport
~~~

退出 2 表示输入无效或复核失败。退出 1 保留待核差异。退出 0 仅表示离线范围未触发所列拦截。报告始终保留 `candidate_release=false` 和 `ready_for_external_submission=false`。真实新版整包尚未运行，bundle 联检使用合成资料和替代的原生读取结果，原始 PID 解析另以旧首图实测。

### 定向验证与复核

专树使用 Python 3.12.13、pytest 9.2.0、olefile 0.47、PyMuPDF 2.3、Ruff 0.17.8。设 `OCS_SPF_TEST_PID_PARSE` 为同版隔离源码目录。依赖在专用临时目录，测试禁用自动插件和缓存。对两轮分别采用全新临时目录及隔离输出。

~~~powershell
$cases = 'owner_observations','owner_schema_check','owner_resolution','owner_strict','owner_reconcile','owner_map_review','xml_spec_check','pid_candidate','forward_publish_review'
$tests = $cases | ForEach-Object { "scripts/sppid/test_$($_).py" }
Get-PSDrive -Name D,E
python -B -m pytest -p no:cacheprovider --basetemp $freshTemp -q --disable-warnings -ra @tests
~~~

每批前后复查 D、E。Ruff 对本轮四个 Python 文件执行 `check --no-cache` 和 `format --no-cache --check`。

- 先留失败。早期 7 个行为反例失败，补齐角色、单位和排除项。再加错厂、同族错视图、字段缺所属类、信号端位及同长换表，5 个失败。末批模型冲突和未声明列表计数先失败 2 项，修后新用例 96 项全过。早期 PDF 依赖缺失造成的 9 项跳过已补跑。最终九文件两轮均为 306 通过、0 失败、0 跳过，退出 0。Ruff 两项均退出 0。
- 本机 `P1-1228-R2` 的 `lockedA`、`lockedB` 双轮统计脚本均退出 0，三图 XML 命令均退出 1。两轮输入摘要表、复算结果和所选报告分别逐字节一致。独立复核以第三份 Map 逆查来源，再按正向边重算实际使用。首版查询多建 55 个空键，误报 1,976 条。改用只读查询并直接计原始 XML 边，确认为 1,921 条，字段分组无变化。保留失败记录。独立复核和两轮实物附查均退出 0。
- #195 负责同版共享六项门禁，本线未启动 Rust 构建、全批或现场流程。#230、#231 需对实际集成版本复验。#189 核真实启用的配置、插件和资源，#190 继续逐项解释映射，#281 核身份。#191 取得同一受管 PID 和实际定制发布件后核稳定差异，#192 在 #188 等前置满足后分别核独立首发、原样重发、升版及接收回执。未签收。
- 回退仅撤销本轮 #184 工具、测试、交接及账本增量。保留输入、原始证据、失败记录和此前三轮成果。若版本变化，重新锁定后双轮复验。
