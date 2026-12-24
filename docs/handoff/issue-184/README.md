# 业主发布历史基准与同图诊断

[R3 共同候选双格式双轮、原生差异与换号复验](offline-audit-1224-r3.md)

[12 月 24 日 R2 首图直出与升格、历史表示及新探针复验](offline-audit-1224-r2.md)

[12 月 24 日独立离线对账与同版复跑清单](offline-audit-1224.md)

## 本轮原图正向交付

[正向转换、文件复核与工程签发条件](forward-acceptance.md)涵盖原图输入、安全阀压力和手工复核范围。仅核对自主成果时不需要工程备份或历史位号表。

## 适用范围

两份不同格式的工程备份和对应业主历史发布物，输入目录只放要核对的独立资料集。输入只读。此工具不连接 SPPID、虚拟机、数据库或发布端。历史核对永远不授予送测权限。输出目录必须是未使用的新路径，保留各次历史结果。

## 准备

使用 Python 3.12 和本仓库固定版本的 assets。仅在获准的非系统盘工作目录中运行，先为每次运行准备独立目录并核实实际临时目录、缓存和输出路径。避免目录联接和网络盘，关闭字节码缓存。所有真实样本及生成的本地报告均禁止入库。

- 先核实两份备份的来源和摘要。每份外层 ZIP 都应含一个工程图 ZIP，模板集通过伴随的 IGR 区分。每个成员不超过 256 MiB，累计读取预算每包 1500 MiB。只在内存中读取所需成员，拒绝重复图名、不同工程图集合和不完整的 XML 对。
- 同一目录中按主名配对 Data / Meta，按两者的字节摘要去重。Meta 指向的 PID 应有唯一内容版本。DocUID 字面值检查只作筛查，不等价于解析二进制工程关系。文档、文件、版本和修订关系以及严格的 XML 规范分别核对。
- 指定两份备份可排除无关 ZIP。不要把其他项目的 XML 混入输入目录。若文件名是脱敏别名，先在受控副本中核实内部 DocName，避免仅凭外部新名称配对。

~~~powershell
python -B scripts/sppid/owner_baseline.py --inputs $inputs --backups $backupA $backupB --out $newFolder
python -B scripts/sppid/owner_case_compare.py --owner-data $ownerData --owner-meta $ownerMeta --candidate-data $candidateData --candidate-meta $candidateMeta --out $caseFolder
python -B -m pytest -p no:cacheprovider scripts/sppid/test_owner_baseline.py --basetemp $newTestDirectory -q
~~~

## 结果判读

- 基准脚本返回 0 表示所检查的历史输入没有触发脚本列出的阻断条件。返回 1 表示有隔离样本、映射来源或结构等项目待核。返回 2 表示输入或运行条件不足，不能签收输出。检查 summary.json、pairs.csv、relations.csv、fields.csv、alignment.csv 和 unit-patterns.csv。private.json 与 enum_values.private.csv 仅供授权本机核查。
- 直接映射按 MapClassToClass、MapClassMapProperties、MapPropertyToProperty 查找类和同名属性，不能证明发布时使用了该映射或命中了对应接口。没有直接路径的字段要再核插件派生、继承、层级或标识生成规则。带 @ 的值与本地变体表比对。数字和单位后缀按原文统计，不做单位换算。
- 对照脚本只用两边同时唯一的类别和非空名称选取候选。排除图签、表示、连接点、工艺点及关系的名称配对。UID 和名称不计入属性差异；空值、缺失、多值分别处理。返回 0 表示已生成诊断，差异见 shape.csv、attributes.csv 和 details.private.csv。相同名称不自动等于同一工程对象。不得把手绘图和自主建模图的差异归因于发布插件。
- 真正的发布对账要求在受管测试工程内登记同一自主候选，冻结备份和图纸身份，业主按批准流程还原与发布。核对实际生效配置、期间是否编辑或重存、Data 与 Meta 的身份和版本、关系引用及属性差异。原版受管试开、发布一致性及外部回执分开留证，见 #185、#189–192。

## 业主专用候选

双仓构建、原厂 Schema 校验、双文件严格对账、增量核对和现场发布证据见[候选复验说明](owner-candidate.md)。
