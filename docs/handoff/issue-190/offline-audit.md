# #190 同版发布定义的离线复算

以 [#189 离线交接](https://github.com/happyrust/pid-cad/issues/189#issuecomment-7891835003) 和 [#184 候选操作说明](../issue-184/owner-candidate.md) 为输入约束。命令只在获准的本地目录生成诊断。工程标识、映射明细、摘要、原始文件、路径及日志均留本机。

## 输入和复跑

使用 Python 3.12。在 B-184 工作树设置 `OCS_SPF_TEST_PID_PARSE` 为锁定依赖的干净源码目录。私有配置按 `owner-v2.example.json` 填写，三件发布定义来自 SQ4 目标组件。工具 Map 取两份 SQ3 备份的正式主映射，和 SQ5 工程候选独立核对。不要用安装包的基础 Map、工作站件、HF32 同名件或手绘参考反填写出器。

~~~powershell
$levels = Join-Path $env:OCS_SPF_TEST_PID_PARSE 'src/publish/codelist_values.rs'
python -B scripts/sppid/owner_schema_check.py --config $config --levels $levels --backups $backupA $backupB --reference $reference --out $newSchema
python -B scripts/sppid/owner_map_review.py --inputs $historyView --backups $viewBackupA $viewBackupB --out $newReview
python -B -m pytest -p no:cacheprovider -q scripts/sppid/test_owner_schema_check.py scripts/sppid/test_owner_resolution.py
~~~

第一条以独立目录中的历史 Data / Meta 为参照。第二条需要两个 ZIP 和同批 XML、PID 都位于同一个输入目录内。若来源分散，在受控目录单独建字节一致的核验副本，核对每一件摘要。每次输出必须使用新目录。退出码 2 表示输入无效或执行失败，不能签收部分文件。Schema 审计返回 1 时查看具体差异。返回 0 仅表示该离线范围的检查未发现所列阻断项。属性复核返回 0 仅表示诊断完成。两者均无权签发原厂验收。

## 核查路径

- `enum-edges.private.csv` 按工具来源和发布目标各列一条正向关系。来源重复指向不同目标、错类型、缺全局或组件定义分别留证。分别计数映射边和不同目标。经工具枚举列表反查所属字段、类及属性正向路径数。没有直接属性路径不能解释为从未使用。
- `map-definitions.private.csv` 和 `property-routes.private.csv` 保留工具类、属性、关系端序、处理条件和当前边指定的目标。按 Realizes 和 Implies 展开候选接口，再查 Exposes。无直接接口时保留空列，不依据名称猜测处理器结果。
- `class-variants.private.csv`、`class-interfaces.private.csv`、`required-interfaces.private.csv` 和 `class-fields.private.csv` 分开验证类变体、继承可达、定义必需项、属性声明与单位。IObject 必须可达。其 UID、Name、Description 是公共字段，单独计数。SI 默认值必须属于对应单位集合，不据此推定现场换算。
- `chains.csv` 在全局和 PID 组件内分别沿 ScopedBy、BaseEnumListForEnumLevel 和 Contains 检查所有已声明层级。相邻层必须直接相连。作用域内多父、循环、空链、根节点自用和歧义作用域均拒绝。不同列表中不相关的父级独立处理。保留 EqType0 至 EqType6。
- `endpoints.csv` 按两端次序核对全局和组件。组件单独缺失必须保留。有效图中未观察到的枚举目标不能从差异清单剔除。原始图、扩展图和匹配备份子集的分母分别记账。

## 本轮读数与边界

平台 `1ea58e991`，依赖 `b89a1ee86`。两轮 Schema 报告各 10 件、历史属性复核各 16 件，逐件原始字节一致。94 对历史样本的 114 个枚举值在两份定义中均存在。独立读 XML 复查 107,313 次枚举取值、6,891 次特殊件属性和两项各 94 次的图纸常量。码表链 58 条、87 个不同节点、77 条相邻边。全局端点 58 组，单组件仍缺 1 组。

工具侧有 31 项类定义、1,818 项属性定义和 1 项关系定义。694 条正向属性路径中 637 条直接指向类映射目标、57 条另指目标，265 条含处理条件。按当前关系和属性名有 218 条未直接命中全局 Exposes，另有 1 条全局可见而组件不可见。待以有效配置、属性处理器和独立发布行为核实。它们与下表枚举目标的计数单位不同。

| 目标状态 | 数量 | 处理 |
|---|---:|---|
| 同版全局与组件均有匹配类型 | 1,809 条边 | 继续按属性上下文核验 |
| 两份定义均无目标，能追至正向属性路径 | 50 个目标 | 调查项目扩展与运行条件，禁止猜补 |
| 两份定义均无目标，当前无可追溯正向属性路径 | 62 个目标 | 核对工具侧用途与加载版本，不豁免 |
| 全部正向枚举和单位映射 | 1,921 条边、1,499 个目标 | 112 个待核目标未在本批发布值中直接出现 |

21 类 Data、15 种关系、237 个变体、284 组接口、131 项必需接口无缺项。184 组字段含 41 组公共字段、13 组单位字段。92 对备份匹配子集上 8,203 组工艺点和挂接、9,534 次类型组合未发现方向、端点、工艺点身份或组合异常。其余两对仅诊断。

Schema 审计两轮均返回 1。#189 的实际资源路径、启用定义、加载模块和站点发布配置仍需核准。收到新配置先留存版本差异，再补合成反例和同版复算。未取得可验证证据前保留未知项，默认和两个显式配置的输出行为均不改动。
