# 项目元件库 · #267

## 使用

1. 使用标准与模板工作区打开已保存图纸所在项目。选择项目库，指定经核对的 catalog.json，先核对版本，再点确认选用。已有实例的图例标准保持锁定。
2. 打开完整目录，用中文、英文、目录或编码筛选。只读条目可查看连接点和标签。可放置规格单独列出，缺证条目不进入命令与自动接管。
3. 在图例映射中复核来源和用途。确认后检查属性、口径和拓扑。遇到缺件、歧义或旧版绑定，保留原图和例外，按项目分别处理。
4. 同标准升级前保留旧版本。回退预览后确认才生效。缺失或被改写的版本必须恢复后重新加载。工程校审和交付仍执行原有预检。

## 授权环境离线重建

在独立非系统盘工作树按仓库约定检查盘符映射、联接、可写性、空间和工具的实际目录。每次命令先设置 TEMP、TMP、TMPDIR、Cargo 目录、用户配置及缓存，检查有效临时目录。生成结果保存在非系统盘的仓库外私有目录。所有命令使用同一输入版本。读取器由当前检出构建；不执行资料中的程序、宏或脚本。

~~~powershell
cargo test --offline --locked --lib
cargo build --offline --locked --example source194
$inputs = @('--media', $media, '--primary', $primary, '--alternate', $alternate)
python -B scripts/issue194/engineering.py @inputs --reader $reader --out $delivery
python -B scripts/issue194/engineering.py @inputs --reader $reader --out $repeat
python -B scripts/issue194/verify_engineering.py @inputs --delivery $delivery --repeat $repeat --comparison $comparison
python -B -m pytest scripts/issue194/test_engineering.py scripts/issue194/test_verify_engineering.py -q
$env:PID_TEST_CATALOGUE = Join-Path $delivery 'catalog.json'
$env:AUTOPID_MAPPING_CASE = $pair
cargo test --offline --locked --lib library_ -- --include-ignored --test-threads=1
~~~

主备份包含 SavePlant 明文表，另一份包含数据库导出。比较集为独立手绘对照。首图用 #233 已冻结的双格式输入与人工选择，具体结构见原验收说明。不要向公开仓库提交输入、生成资源、截图、原始读数及其摘要。

## 证据边界

- 目录和原始视图用于复核。保留原图元、原生样式、填充和锚点，目录缩略图只用于辨认。未能核实原点、点号或适用视图的条目显示待核。
- 样图用于独立复核。自动回读数量、单位、连接点和文件身份不授予工程准入。按具体用途补工程审批和实窗回执。
- 图纸身份、库存、引用次数和几何数量分别统计。依据 S1、S2、D2、P1、M1 核对资源；参照图不输入原图识别。R1 中的关系和复制值保留原始字段，解析成功不等于业务规则已启用。
- 接管继续限已验收的两型五组。未验证多通、仪表、跨页和方向组合不得借用直通件准入。原厂版本、真实试开、发布及接收另由相关工作线验收。

## 逐件复核与完整重建

先打开 [逐件核验表](review/index.html)，按用途或证据状态筛选。可从每条补样打开 DXF，使用 [核验表格](review/review.csv) 的副本填写独立结论、复核人和证据编号。另见 [关系清单](review/rules/relations.csv) 与 [一致性条件](review/rules/conditions.csv)。规则编号用于对照两表，原始状态值不授予自动复制或接管权限。上述链接从生成包打开时有效。

在已核验的非系统盘环境使用下面的命令，一次生成目录、补样、两类核验表和复核结果。目标的父目录必须已存在，目标本身需为新的仓库外目录。工具在同盘的临时目录分别建两份，比较结果并独立核对后才交付。失败保留上次交付。请勿把业务原件或本机证据加入版本控制。

~~~powershell
python -B scripts/issue194/package_engineering.py --media $media --primary $primary --alternate $alternate --reader $reader --comparison $comparison --out $newDelivery
~~~

每次迭代用新目录重建，旧的人工复核表单独保留。项目库变更后按条目身份和来源重新核验。候选库存量和自动测试结果不代替工程批准。

## 默认图例标准（ANSI/SI）校审

在完整包内打开 [高频 100 项](review/terms/top100.csv) 和 [全量分批清单](review/terms/all.csv)。在副本核对中文候选、原名、别名、编码、用途和规格，填写工程定名、复核人及证据编号。按标准与原路径复核身份，库版本或原件版本变化时重新核对。编码可缺失或共用，别名只用于搜索。空格是路径的一部分。未签字项保留待核，表格不会改变软件权限。

已有同版目录可单独生成表格，输出须指向仓库外新目录。用图纸身份排除库存，按在图次数降序、原路径升序排名。缺失项保留在引用总数中，另见 counts.json。映射列仅描述当前候选筛选，放置和接管列仅提示既有两型五组的复核范围，实际仍由项目库加载器核验。导出另按实例和交付版本验收。

~~~powershell
python -B scripts/issue194/terms.py --catalog $catalog --primary $primary --alternate $alternate --out $newFolder
~~~

## 回填高频术语并校验

保留原始 `top100.csv`。在副本中把各列作为文本导入，尤其保留原名、原路径中的前导空格。逐项填写 **工程定名、复核人、证据编号**。证据编号指向获准环境内可查的签字依据。未审条目三栏留空。其余列包括术语状态均保留。允许调整行序、列序，保存为 UTF-8 CSV。

用已核实的同版目录和回填副本运行下列只读检查。校验器从目录重算高频清单，以完整身份对齐 100 项，逐项对照来源、库版本、原件版本和适用范围。不得以回填人随附的未核目录替代已冻结版本。

~~~powershell
python -B scripts/issue194/check_terms.py --catalog $catalog --receipt $returnedCsv
~~~

| 退出码 | 处理 |
|---|---|
| 0 | 100 项字段齐全。仍需人工查签字、授权、依据和定名是否相符。 |
| 1 | 有未填写项。按 `pending_ranks` 对照原排名继续校审。 |
| 2 | 身份重复、缺行、错版、改动固定字段、输入损坏或回填不完整。按 `error` 或 `problems` 核查后重验。 |

校验器只报告字段完整性和异常位置。它无法验证签名真伪和证据内容，始终返回 `approved=false`。它不会更新原表、授予权限、启用图例或改写项目锁版。
