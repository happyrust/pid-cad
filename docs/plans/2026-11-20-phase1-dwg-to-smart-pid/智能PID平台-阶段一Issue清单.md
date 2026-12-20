# 智能 PID 平台 · 阶段一 Issue 清单

> 日期：2026-11-20（**2026-11-23 对账更新**：`#107`–`#176` 及关联单 `#115`–`#117` 均已合入 `main` 并推送至 `pid-cad/main` 关单；仅跟踪总单 `#106` 保持打开等待 `RES-06` 与 `RES-15`；**2026-12-01 同步**：阶段一后续专项 `.pid` 图面保真导出与散线存量图识别深化在本地分支 `fix/pid-export-geometry @ e9aeffcad` 推进，最新进度与未完成项已同步至 `#106` 跟踪评论与 `readings.md` §67）
> 所属目录：`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/`（跟踪总单：[happyrust/pid-cad#106](https://github.com/happyrust/pid-cad/issues/106)）
> 用途：把《智能PID平台-阶段一实施方案》按计划顺序拆成一张张问题单，并与线上 GitHub Issue 一一绑定。进行中与已完成的单子均在对应小节下维护**「状态与解决记录」**，实现全链路可回溯。
> 依据：本仓库基线 `main @ 6377fe233` 演进至 `2026-11-23` 最新 `main` 的代码、计划与读数；SPPID 样本（94 对 `.pid` + XML、11 对厂商参考样本、备份包、`.sym`）；解析库由初始 `pid-parse @ a85fa10` 同步升级至 `7cb03e48a`（见 `Cargo.toml`）。
> 编号规则：`ISSUE-<工作线><序号>`，与实施方案任务编号及线上 GitHub Issue 对应。
> 缺资料标记：**✖ 阻塞**（没有就做不了）／**⚠ 降级**（没有可先做，但要写"未验证"）／**✔ 已有**。

---

**2026-12-18 增补**　[#240 原始 DWG 全图集验证](https://github.com/happyrust/pid-cad/issues/240) 独立挂在 [#106](https://github.com/happyrust/pid-cad/issues/106)，列入 [#195](https://github.com/happyrust/pid-cad/issues/195)。计划基线 main@077c14d62，初盘 4 个原始 DWG、1 个原始 PDF 和 94 组手绘对照。按 #193 已通过项并行扩测，同级 SPPID 备份辅助核验导出。分幅 104 个候选图幅，90 个满足文件检查，14 个有差异、跳过或失败，整文件 OID 问题与工程核对仍待处理，详见[专项计划](08-phase1-full-set-validation.md)。

<!-- p240-1219-local -->
**2026-12-19 图集复核**　[#249 基线](https://github.com/happyrust/pid-cad/issues/249) 和 [#250 分幅与导出](https://github.com/happyrust/pid-cad/issues/250) 已验证 104 幅清单与 93 幅工艺队列。项目配置下按预检通过名单核了 59 幅、295 件。34 幅继续由 [#257](https://github.com/happyrust/pid-cad/issues/257) 拦截。#251 和 #252 分别接收 #264 与 #265 的差异定位。#253 单列实窗与同版复验。#246 缺字、#247 编号和 #248 页间关系分别跟踪，工程未放行。


## 目录

- [A. 阶段 0 基线与语料](#a-阶段-0-基线与语料)
- [B. 阶段 1 显示与 .sym](#b-阶段-1-显示与-sym)
- [C. 阶段 2 导出线（XML）](#c-阶段-2-导出线xml)
- [D. 阶段 2 导出线（.pid）](#d-阶段-2-导出线pid)
- [E. 阶段 2 外部验收](#e-阶段-2-外部验收)
- [F. 阶段 3 识别到导出走通](#f-阶段-3-识别到导出走通)
- [G. 阶段 4 准确率与界面](#g-阶段-4-准确率与界面)
- [H. 阶段 5 整合与总验收](#h-阶段-5-整合与总验收)
- [I. 汇总：缺资料对照表](#i-汇总缺资料对照表)

---

## A. 阶段 0 基线与语料

### ISSUE-L0-1 资料缺口没有登记，做决定时不知道"缺了会卡住什么"

**现状问题。**
- 现在能用的资料分散：94 对 SPPID 样本、两个备份包、728 个 `.sym`、12 个空白模板，但**没有一张表说明每项资料在哪、什么格式、缺了会阻塞哪个任务**。
- 解析库源码在本机没有（只有 cargo 缓存里的旧版本），也没有登记成"缺口"。
- 结果是：每次讨论"能不能开工"都要重新确认一遍资料状态。

**分析。**
- 资料缺口的性质不一样：有的缺了整条线停（解析库源码、外部平台信息），有的缺了只是降级（SPPID 截图、导出 DWG）。不区分就分不清优先级。
- 实施方案里已经定义了 17 项资料（RES-01…RES-17）和三种可得性标记，缺的只是核对与登记。

**解决方案。**
1. 按 RES-01…RES-17 逐项核对到"有 / 无 / 部分"。
2. 每项记录：路径（写进证据目录，不进仓库）、数量、格式、来源、日期、可得性标记。
3. 标 ⚠ 与 ✖ 的每项写清"缺了阻塞哪些任务"。

**执行路径。**
- 建一份 `资料现状表`（Markdown 表即可），放证据目录；仓库里只放不含客户路径的摘要。
- 表里每条与实施方案第 5 节的 RES 编号对齐，方便后续任务引用。

**验收。**
- 17 项都有状态。
- 每项标 ⚠/✖ 的都写明阻塞的任务编号。
- 摘要里不出现盘符、用户名、主机名。

**缺资料。** 无（本身就是清点资料）。

**对应任务。** L0-1（S）
**状态与解决记录。** **已完成（2026-11-20）**：已在同目录《智能PID平台-资料清单.md》完成 `RES-01`–`RES-17` 全量清点与状态标记（确认 `RES-01`–`RES-05`、`RES-07`、`RES-08` 已就位，明确标出 `RES-06` 受控环境与 `RES-15` 外部平台信息的阻塞与降级路径，全文零盘符/用户名）。

---

### ISSUE-L0-2 报告里的数字对不上具体文件，没法复现（GitHub [#107](https://github.com/happyrust/pid-cad/issues/107)）

**现状问题。**
- 仓库里已有读数文件（备份包计划那份），但那是针对备份包的；**阶段一的度量还没有"数字 ↔ 文件"的绑定**。
- 样本会更新（批次不同、图名会改），一旦换了文件，旧报告的数字就失去意义。

**分析。**
- 需要一层"语料清单"：每个逻辑名（`EXPORT_SET`、`SYMBOLS` 等）指向实际子目录，并记录每个文件的 SHA-256。
- 索引工具只用 Python 标准库，跨机器可用；未设置语料目录时跳过而不是失败，避免在没有样本的机器上把门禁弄红。

**解决方案。**
1. 定义 `corpus.manifest.json` 格式：逻辑名 → 实际子目录 → 文件清单 + SHA-256。
2. 写 `scripts/sppid/corpus_index.py`，两个子命令：`index`（生成）、`verify`（校验）。
3. 写 `scripts/sppid/corpus-layout.md` 说明约定布局。
4. 加一条"未设 `OCS_PID_CORPUS_DIR` 就跳过"的测试。

**执行路径。**
- 先定格式（一页），再写脚本（标准库，约 150 行），最后在真实语料上跑一遍生成清单。

**验收。**
- 对一个真实语料目录跑 `index` 生成清单，再跑 `verify` 通过。
- 故意改一个字节后 `verify` 失败并点名文件。
- 未设环境变量时退出码 0 且打印"未设置语料目录"。

**缺资料。** RES-02 ✔（导出样本集）。若样本尚未整理成约定布局，先用 `corpus.manifest.json` 写映射，不移动文件。

**对应任务。** L0-2（M）
**状态与解决记录。** **已完成（2026-11-20，提交 `538ec0112`，[#107](https://github.com/happyrust/pid-cad/issues/107)）**：落地 `scripts/sppid/corpus_index.py`、`scripts/sppid/corpus-layout.md`、`scripts/sppid/test_corpus_index.py`（先红 `8 failed` → 全绿 `167 passed`）；通过外置 `--manifest` 只读索引真实语料 `1,115` 个文件并通过校验、单字节篡改报错、未设环境变量退出码 `0` 与零绝对路径审计（详见同目录 `readings.md` §2）。

---

### ISSUE-L0-3 原始图与 SPPID 产出的对应关系没有建立（GitHub [#120](https://github.com/happyrust/pid-cad/issues/120)）

**现状问题。**
- 有 94 对 `.pid` + XML，有 94 个 DXF 和 94 个 PDF，但**没有一张表说明"哪个原始 DWG 对应哪几张图"**。
- 多页合并的原图拆分之后，图名与原始图名的对应关系也不明确。
- 数量上可能存在不一致（`.pid` 数与原图数不同），现在没人核对。

**分析。**
- 没有对应关系，"识别准确率"就没有分母：不知道哪些图该有、哪些是模板图或空图。
- 文件名前缀能解决大部分配对（`<图名>.pid` / `_Data.xml` / `_Meta.xml` 同名），DXF 与 PDF 也能按图名匹配；难点只在多页合并与改名。

**解决方案。**
1. 按文件名前缀做初配。
2. 用图名与 DXF/PDF 匹配，交叉验证。
3. 多页合并的原图：用拆分对照表（若有）或按图名与文字相似度做候选，人工确认。
4. 输出 `corpus.manifest.json` 的 `correspondence` 段 + 一份人可读 CSV。

**执行路径。**
- 先跑自动配对，把"自动确定"和"需要人工确认"分成两栏；人工只处理后者。

**验收。**
- 每张 `.pid` 都有 `_Data.xml` 与 `_Meta.xml`。
- 无法对应的项单列并写明原因。
- 数量不一致时（例如 `.pid` 多于原图）在报告里点名。

**缺资料。** RES-02 ✔；RES-16 ⚠（原始图对应关系）。缺 RES-16 则按相似度候选并标"待确认"，无法确认的不进识别度量的分母。

**对应任务。** L0-3（M）
**状态与解决记录。** **已完成（2026-11-20，[#120](https://github.com/happyrust/pid-cad/issues/120)）**：落地 `scripts/sppid/{corpus_correspondence,test_corpus_correspondence}.py`（先红后绿，`pytest` `179 passed`）；94 套三件套 100% 齐全，DXF/PDF 配对 `84` 精确 + `10` 近形字候选，自动检出剔除 `4` 份 `0` 字节空 DXF 锁定 `90` 张有效分母，详见 `readings.md` §9。

---

### ISSUE-L0-4 没有度量工具，"像不像"只能靠肉眼（GitHub [#108](https://github.com/happyrust/pid-cad/issues/108)）

**现状问题。**
- 现在判断导出对不对，靠看图和零散比对，没有可复现的数字。
- 仓库里有 PDF 比对脚本（备份包计划），但没有：① 两份 XML 的逐项比对；② 识别结果对参考 XML 的召回与精确。

**分析。**
- 三类度量对应三种验收：XML 对不对（结构 + 内容）、识别准不准（召回/精确/配对）、显示像不像（覆盖率/多画长度/文字对上条数）。
- 差异清单必须"一行一个差异、可解释"，否则没法进白名单门禁。

**解决方案。**
1. `scripts/sppid/xml_diff.py`：两份 `_Data.xml` 按对象 UID 对齐，比对类型、接口集、属性集与取值、关系集合；输出新增/缺失/属性不同/关系不同四类差异。
2. `scripts/sppid/legend_vs_xml.py`：识别结果（`PIDLEGEND EXPORT` 的 JSON）对参考 XML，算符号召回、精确、位号配对准确率。
3. `scripts/sppid/render_vs_pdf.py`：复用仓库已有的 PDF 比对方法（覆盖率、多画长度、文字对上条数）。

**执行路径。**
- 每个脚本先做"自己比自己 = 零差异"的自检，再做"故意改坏"的测试。

**验收。**
- 三类脚本各自有：同文件零差异、改一个属性/删一个对象/删一条关系各报一条预期差异。
- 输出格式固定（表头固定、一行一个差异）。
- 只用标准库；`python -m pytest scripts/sppid -q -p no:cacheprovider` 通过。

**缺资料。** RES-02 ✔。

**对应任务。** L0-4（M）
**状态与解决记录。** **已完成（2026-11-20，[#108](https://github.com/happyrust/pid-cad/issues/108)）**：落地 `scripts/sppid/{xml_diff,legend_vs_xml,render_vs_pdf,test_metrics_108}.py`（共用 TSV 固定表头，先红 `5 failed` → 全绿 `176 passed`）；合成管线支持按唯一 `Name` 对齐并预留 `--allowlist` 白名单；全量 `94` 套 XML/PDF 自检与 `11` 套厂商验收记录核对全部零差异通过（详见 `readings.md` §5）。

---

### ISSUE-L0-5 不知道现在有多准，缺口在哪（GitHub [#122](https://github.com/happyrust/pid-cad/issues/122)）

**现状问题。**
- 仓库里所有识别"数字"都是和**自己以前的记录**比，没有以 SPPID 导出数据为真值的召回与精确。
- 因此"改一条规则是变好还是变坏"，现在无法判断。

**分析。**
- 这是阶段一最关键的一块板：没有基线，后面每一步都无法证明进步。
- 样本已到位，度量工具（L0-4）也只需一天级工作量，具备立刻做的条件。

**解决方案。**
1. 对验收批次全量跑三类度量。
2. 出基线报告：符号召回/精确、位号配对准确率、类映射覆盖率、XML 逐项差异统计、显示对比三项指标。
3. 列 Top N 缺口（按影响对象数排序）。

**执行路径。**
- 先跑一遍拿数字，再按缺口排阶段 4 的顺序。

**验收。**
- 报告可复现（同批次重跑数字相同）。
- 每个数字带"分母是什么、哪批文件、清单摘要"。
- 未识别与未映射项逐条列出。

**缺资料。** RES-02 ✔、RES-03 ✔。若 RES-01（解析库源码）缺，XML 侧比对不受影响，但 `.pid` 侧的对象对应要推迟。

**对应任务。** L0-5（M）
**状态与解决记录。** **已完成（2026-11-20，[#122](https://github.com/happyrust/pid-cad/issues/122)，检查点 A 达成）**：落地 `scripts/sppid/{legend_baseline,test_legend_baseline}.py`（先红后绿，`pytest` `181 passed`）；对 `90` 张有效非空导出 DXF 实跑识别并连续两轮验证完全一致，查明 `17,185` 个检出块中块名主干与 `assets/pid-class-map.json` 的 `.sym` 文件名一一对应及 7 位序号差异，给出 Top 15 未登记块缺口表，详见 `readings.md` §11。

---

### ISSUE-L0-6 门禁基线没在当前 `main` 上量过（GitHub [#109](https://github.com/happyrust/pid-cad/issues/109)）

**现状问题。**
- 备份包计划的读数是在**去掉 e3d-model 之前**量的；当前 `main` 的测试条数、clippy 警告数没有重测。
- 编译器版本会改变 clippy 读数，旧读数不能直接当基线。

**分析。**
- 门禁规则是"失败条数不增加、警告数不超过改前同一编译器上的读数"，没有基线就没法判。

**解决方案。**
- 在当前 `main` 上量：`cargo test --offline --locked --lib`（过/忽略/失败条数）、`cargo clippy --offline --locked --lib` 与 `--profile test` 的警告数、`rustc -V`。

**验收。**
- 读数文件里有四组数字 + 日期 + 提交号。
- 后续任务按它判"不增加"。

**缺资料。** RES-08（运行时生成）。

**对应任务。** L0-6（S）
**状态与解决记录。** **已完成（2026-11-20，提交 `9b5faf294`，[#109](https://github.com/happyrust/pid-cad/issues/109)）**：在 `main @ 6377fe233`、`rustc 1.102.0-nightly (65ce8611f 2026-11-18)` 上实测库测试 `7,145` 条（`7,089` 过 / `55` 忽略 / `1` 本地未提交 `.pen` 字重测试），`clippy --lib` `656` 条，`clippy --lib --profile test` `1,051` 条，并逐项写明与 `2026-11-18` 旧基线的差异原因（详见同目录 `readings.md` §1）。

---

### ISSUE-L0-7 外部平台的验收口径没有落地成可执行流程（GitHub [#121](https://github.com/happyrust/pid-cad/issues/121)）

**现状问题。**
- 已知：外部平台是其他单位的数字化交付平台，我们没有它的代码；已知 SPPID 产出的 `.pid` 与配套 XML 能通过；**最低要求未知**。
- 已知：送测次数很少、一次反馈要几天。
- 但没有把这些变成"送什么、怎么送、怎么判、怎么回填"的流程。

**分析。**
- 因为无法本地复现平台检查，只能用"与已通过样本一致"作代理标准，再用 SPPID 做送测前预检。
- 次数少意味着不能逐个变量试；必须每轮送一组变体（每份只去掉一类内容，另带一份原样样本作对照），一轮摸多条要求。

**解决方案。**
1. 整理外部平台信息（交付规范、过往回执、已通过样本清单、收什么文件、一次送几份、是否逐份返回）。
2. 定义送测包结构：一组变体 + 一份原样对照 + 一份说明（每份改了什么）。
3. 设计"减法送测"变体清单，控制在两三轮内。

**执行路径。**
- 先按"去掉管线连通""去掉某类接口""只留符号与位号"三类设计第一轮。

**验收。**
- 口径写成一页。
- 每轮变体列出"去掉什么、期望暴露哪条要求"。
- 缺信息处明确标"待补"。

**缺资料。** RES-15 ✖（阻塞"精确口径"）。缺则按代理标准执行，所有报告写"最低要求未知"。

**对应任务。** L0-7（S）
**状态与解决记录。** **已完成（2026-11-20，[#121](https://github.com/happyrust/pid-cad/issues/121)）**：落盘同目录 `04-external-platform-protocol.md`（见 `readings.md` §10），明确「最低要求未知，按已通过样本一致代理标准执行」，列出 `RES-15` 五项待补信息、三轮单变量减法矩阵及 `receipt.json` 标准格式。

---

### ISSUE-L0-8 解析库能力没有核实，L4/L5 的路线选不出来（GitHub [#118](https://github.com/happyrust/pid-cad/issues/118)）

**现状问题。**
- 本机没有 `pid-parse` 的最新源码（cargo 缓存里是旧版本）。
- 因此"XML 怎么写"、"`.pid` 能不能从模型构造"、"管线 UID 怎么合成"这些决定路线的问题都没答案。
- 实施方案里已经列出 13 个问题（Q1–Q13），但还没有人对着源码回答。

**分析。**
- 这 13 个问题分两类：**决定路线**（Q1 写出能力、Q8 XML 输入结构）和**决定实现细节**（Q4 管线合成、Q5 名称规则、Q9 OID 分配）。
- 第一类必须先答，否则 L4-1 与 L5-4 是空想；第二类可以边做边答。

**解决方案。**
1. 在有源码的机器上按 Q1–Q13 逐条查源码与测试。
2. 每条答案带源码路径行号或复现命令，区分"源码明确有 / 测试证明 / 文档说有但没实现 / 不知道"。
3. 对 Q1、Q8 给出明确建议：扩现有写出器，还是新写。

**执行路径。**
- 先答 Q1、Q2、Q8（决定路线），再答 Q3、Q9（决定对应表与索引），最后答其余。

**验收。**
- 13 条都有结论与证据。
- 对 L4-1、L5-4 有明确建议。

**缺资料。** RES-01 ✔（`pid-parse @ a85fa10` 源码已就位）。

**对应任务。** L0-8（M）
**状态与解决记录。** **已完成（2026-11-20）**：已对照 `$OCS_PID_PARSE_SRC`（`pid-parse @ a85fa10`）源码、测试与原生 DLL 反编译文档逐条答完 Q1–Q13，附精确源码路径与行号落盘于同目录 `03-parse-answers.md`（读数与摘要记于 `readings.md` §4），正式锁定 `L4-1` 选方案 A（DTO 转换 + 严格字节包装）、`L5-4` 选基于 `PidPackage` 整流替换扩展记录链与索引同步层。

---

### ISSUE-L0-9 符号（图形）与 SPPID 类的对应关系没有建立（GitHub [#119](https://github.com/happyrust/pid-cad/issues/119)）

**现状问题。**
- 识别出的"类"是我们自己的名字，**挂不上 SPPID 的类型体系**。
- 因此 XML 写不出类型与码表值，`.pid` 也写不出对应的 `ModelItemType`。
- 样本分析已经算出"类变体"约 240 种（管件与管线段各 78 种，前 50 种覆盖 99%），但**变体与符号的对应还没建**。

**分析。**
- 这是 L3-1（图例映射）与 L4-2（类映射）的共同地基，必须先建。
- 需要 `pid-parse` 的连接方式（Q3）：XML 的 `GraphicOID` 与 `.pid` 属性行的 `DrawingID`/`ModelID` 怎么两跳连到实体。

**解决方案。**
1. 用 `pid-parse` 读 `.pid`，取图形记录与属性行。
2. 按 Q3 的连接方式，把 XML 每个对象连到 `.pid` 里的图形元素。
3. 对每类对象统计"接口集 + 码表值"变体，并与符号（`.sym` 路径或缓存本体）关联。
4. 输出变体目录初稿（只含结构，不含客户数据）。

**执行路径。**
- 先做一张图，验证连接方式；再扩到整批统计。

**验收。**
- 任取一对样本，能列出该图所有对象及其图形。
- 变体数与样本分析一致（管件、管线段各约 78 种）。
- 无法连接的项单列并写明原因。

**缺资料。** RES-01 ✔、RES-02 ✔。

**对应任务。** L0-9（L）
**状态与解决记录。** **已完成（2026-11-20，[#119](https://github.com/happyrust/pid-cad/issues/119)）**：落地 `src/io/pid_variant_map.rs` 并产出纯结构零客户数据的 `assets/pid-class-map.json`（先红后绿）；94 对样本共 `106,150` 个对象提取出 **`237` 种类变体**（管件 `78`、管线段 `78`、在线仪表 `15`、容器 `14`、机械设备 `10`、换热 `9`、管线 `7` 等与样本分析逐项吻合），未直连根图元项逐类归因清晰，详见 `readings.md` §8。

---

## B. 阶段 1 显示与 .sym

### ISSUE-L1-1 显示有五项已知偏差，图纸还不能"按正确方式显示"（GitHub [#112](https://github.com/happyrust/pid-cad/issues/112)）

**现状问题。**
- 备份包计划里已查明五项显示偏差，都还没修：
  - RD-7：面板开着时从面板开图，整张图幅不在画布里；
  - RD-11：文字没有按样式里的字宽比例画；
  - RD-8：文字框里的字没有靠边对齐；
  - RD-9：符号里的圆弧画得不对；
  - RD-13：图框没有按图纸里记的位置放。
- ACC-1（按四条验收走一遍）也没做。

**分析。**
- 这五项都属于"显示与参考出图不一致"，直接影响你定的首要目标（`.pid` 显示要正确）。
- 仓库已有对比工具与 11 张厂商图的读数，改前改后可以直接量化。

**解决方案。**
- 按 RD-7 → RD-11 → RD-8 → RD-9 → RD-13 的顺序逐项修，每项先红后绿；最后做 ACC-1。

**执行路径。**
- 每项：先写最小复现（合成 fixture 或抽一张真实图），看到断言失败；再改；再跑 11 张对比与 8 次走查。

**验收。**
- 每项有最小测试；11 张厂商图三项指标不退化；8 次走查全过；读数写进读数文件。

**缺资料。** RES-02 ✔（对比用）、RES-13 ⚠（SPPID 导出 DWG，缺则用 DXF/PDF 对照）。

**对应任务。** L1-1（L）
**状态与解决记录。** **已在基线完成（[#112](https://github.com/happyrust/pid-cad/issues/112)）**：`RD-7`、`RD-11`、`RD-8`、`RD-14`、`RD-9`、`RD-13` 与 `ACC-1` 总验收均已在本地 `main`（提交 `dd96a50f7..51b654a87`）完成，实测账本见 `docs/plans/2026-11-17-sppid-backup-publish/readings.md` §22–§29，线上单已标记本地完成避免重复接单。

---

### ISSUE-L1-2 显示对比只覆盖 11 张，扩不到整批就不知道还有多少偏差

**现状问题。**
- 现有对比只做了 11 张厂商图（10 张覆盖率 1.000）。
- 整批的偏差分布未知。

**分析。**
- 抽样 11 张能说明方法可行，但不能说明整批质量；扩面成本主要是跑批时间。

**解决方案。**
- 把"覆盖率、多画长度、文字对上条数"三项跑到整批；差异逐张列出并归因到读取/转换/画布哪一层。

**验收。**
- 整批都有读数；比基线差的图逐张点名并写原因；退化即失败。

**缺资料。** RES-02 ✔、RES-13 ⚠。

**对应任务。** L1-2（M）
**状态与解决记录。** **已完成（2026-11-21，[#131](https://github.com/happyrust/pid-cad/issues/131)）**：落地 `examples/pid_l1_bench.rs` 与 `scripts/sppid/{batch_l1_eval,test_batch_l1_eval}.py`（先红后绿）；对 `EXPORT_SET` 全部 `94` 张真实 `.pid` 渲染出图并对照 `EXPORT_PDF`（`84` 精确 + `10` 近似候选）全量比对：`94 / 94` 对位通过，覆盖率均值 `0.995949`、中位数 `1.000000`（`69` 张达 `1.000`、`20` 张 `[0.980, 1.000)`、`5` 张 `< 0.980` 全部脱敏归因），文字匹配 `27,062 / 27,300`（`99.13%`），详见 `readings.md` §20。

---

### ISSUE-L1-3 符号缺失没有清单，显示会退回标记点（GitHub [#113](https://github.com/happyrust/pid-cad/issues/113)）

**现状问题。**
- 图里引用的 `.sym` 不一定都在符号库里；缺失时显示退回标记点。
- 现在没有"缺哪些"的清单。

**分析。**
- 好消息：`.pid` 自带符号缓存本体，缺库也能画（样本里 107/107 个放置都能画）。所以缺库主要是编辑时的可用性问题。

**解决方案。**
- 扫全批 `.pid` 引用的 `.sym` 路径，对 `SYMBOLS` 求差集；输出缺失清单；对每项判断"能否用缓存本体代替"。

**验收。**
- 清单完整；每项标"有缓存本体/无"，无的写明补齐来源。

**缺资料。** RES-03 ✔。

**对应任务。** L1-3（S）
**状态与解决记录。** **已完成（2026-11-20，[#113](https://github.com/happyrust/pid-cad/issues/113)）**：落地 `src/io/pid_sym_missing.rs`（先红后绿）；全厂包 53 张图（不在库 `9` 种）与 94 张导出样本（对比 `644` 子集库差 `84` 种）中，全部不在库符号 100% 自带内嵌缓存本体（无缓存缺失 `0` 种），清单已脱敏落盘证据目录，详见 `readings.md` §6。

---

### ISSUE-L1-4 一段文字内不同 run 的样式没接通，文字宽度会变

**现状问题。**
- 一段文字里不同 run 有不同字高/字体的情况，绘制时没有按 run 取样式。
- 影响面已知：四图 155 条文字里 106 条的字高或字体会变（探针数）。

**分析。**
- 这是显示偏差里影响面最大的一项，但属于"文字渲染"局部改动。

**解决方案。**
- 先把"一段文字内多 run"的情况接通到绘制；用探针量化改前改后。

**验收。**
- 改前改后文字宽度逐段对比表；变的按样式列出；与参考 PDF 抽看一致。

**缺资料。** 无。

**对应任务。** L1-4（S，范围已核实缩窄）
**状态与解决记录。** **已完成（2026-11-21，[#131](https://github.com/happyrust/pid-cad/issues/131)）**：单样式字符 run 覆盖段落默认样式早已在 `src/io/pid/styles.rs:101-136` 接通；本次对 `EXPORT_SET` 全部 `94` 张真实 `.pid`（`27,148` 条文本记录）全量核查 `TextRunStatus`：`Uniform = 26,968`、`NoRuns = 180`、**`Flattened = 0`（`0 / 94` 张图）**，证实整批生产图纸无多样式展平字宽偏差，详见 `readings.md` §20。

---

### ISSUE-L1-5 批量打开性能没有基线

**现状问题。**
- 现有一个数字：53 张图导入 38.8 秒（备份包计划的读数）。整批与阶段一的目标批次没有单独测。

**分析。**
- 批量转换（L6-1）会反复打开图纸，性能差会放大成本。

**解决方案。**
- 量整批导入耗时；找热点；只做低风险优化。

**验收。**
- 整批耗时不超过基线的约定倍数；读数记录。

**缺资料。** RES-02 ✔。

**对应任务。** L1-5（S）
**状态与解决记录。** **已完成（2026-11-21，[#131](https://github.com/happyrust/pid-cad/issues/131)）**：实测 `EXPORT_SET` 全部 `94` 张真实 `.pid`（`275,542` 实体、`16,826` 内嵌缓存本体，`load_failures = 0`）：`release` 单图打开中位数 `536.5 ms`（纯导入中位数 `509.9 ms`，为 `732.1 ms` 基线的 `0.733x`）、本仓场景准备均值 `63.1 ms`；均值 `1,693.4 ms`（`P95 = 7,696.0 ms`）的长尾热点已定位至外部 `pid-parse` 对大型高密度图 `470–606` 个 `/JSite*` 子存储的 CFB 遍历，详见 `readings.md` §20。

---

### ISSUE-L1-6 `.sym` 解码没有全量普查（GitHub [#114](https://github.com/happyrust/pid-cad/issues/114)）

**现状问题。**
- 样本分析里引用了"618 个 `.sym` 零解析失败"的说法，但本机资料里的 `.sym` 数量不止这些（参考数据 728 个）。
- 没有全量普查表，不知道有没有版本差异、加密、非标准文件。

**分析。**
- 符号解析是显示与映射的基础；失败项要分类，才知道能不能补。

**解决方案。**
- 对 `SYMBOLS` 里每个 `.sym` 跑一遍解码，统计成功/失败/部分；失败项分类。

**验收。**
- 全量普查表；失败项逐条带原因；与"618 个零失败"的口径对齐并说明差异。

**缺资料。** RES-03 ✔。

**对应任务。** L1-6（M）
**状态与解决记录。** **已完成（2026-11-20，[#114](https://github.com/happyrust/pid-cad/issues/114)）**：落地 `src/io/pid_sym_census.rs` 与 `scripts/sppid/sym-census.ps1`（先红后绿）；对 `plant644`（`643` 可画 + `1` 空本体 / `0` 失败）与 `full618`（`618` 可画 / `0` 失败）连续执行两轮结果完全一致，并书面对齐 `618` / `644` / `728` 三套来源口径，详见 `readings.md` §7。

---

## C. 阶段 2 导出线（XML）

### ISSUE-L4-0 XML 没有校验器，格式错了没人拦（GitHub [#111](https://github.com/happyrust/pid-cad/issues/111)）

**现状问题。**
- 样本归纳出的格式细节很严（UTF-8 带 BOM、CRLF、`version` 后带空格的声明、3 空格缩进、容器属性固定、`PIDDrawing` 排第一、UID 写法固定、关系 UID 由两端派生）。
- 现在**没有任何工具检查我们写出的 XML 是否满足这些**。

**分析。**
- 这是最便宜的防线：只依赖样本，不依赖解析库源码，可以立刻做。
- 校验器同时是"送测前预检第一关"的实现。

**解决方案。**
1. 把规格写进 `assets/pid-publish-spec.json`（类型、必需接口、属性名、关系类型与两端类型、UID 前缀映射），只含结构。
2. 写 `src/io/pid_publish_check.rs`，校验：编码、换行、声明形式、缩进、容器属性、首元素、UID 写法（32 位大写十六进制 / `.序号` / `.BPT` / `.PPT`）、关系 UID 由两端派生、关系两端类型合法。

**执行路径。**
- 先写"对已通过样本零违规"，再写"故意改坏各报一条"。

**验收。**
- 已通过样本零违规。
- 故意改坏（去 BOM、改 LF、错 UID、错前缀、关系两端类型不符）各报一条明确错误。
- 测试先红后绿。

**缺资料。** RES-02 ✔。

**对应任务。** L4-0（M）
**状态与解决记录。** **已完成（2026-11-20，提交 `6fd58799c`，[#111](https://github.com/happyrust/pid-cad/issues/111)）**：已落地纯结构零客户数据的 `assets/pid-publish-spec.json`、`src/io/pid_publish_check.rs`、`scripts/sppid/xml_spec_check.py` 与 `scripts/sppid/test_xml_spec_check.py`；支持 `StrictVendor`（UTF-8 BOM、CRLF、`version ="1.0"`、`0/3/6/3/2` 空格缩进、属性顺序 + 全量结构语义）与 `SchemaOnly` 双模式且 `Plant` 可配；全量 110 对（`220` 份）真实 SPPID XML 样本实测 `0` 违规，7 类故意改坏全部精确检出（详见同目录 `readings.md` §3）。

---

### ISSUE-L4-1 没有"从我们自己的模型导出 XML"这条路（GitHub [#123](https://github.com/happyrust/pid-cad/issues/123)）

**现状问题。**
- 仓库里的 EXP-1（`src/io/pid_backup_export.rs`）只是"备份包 → publish 文件"的外壳，**输入是 SPPID 备份包**。
- 从识别出来的模型导出 XML，仓库里没有这条路径。

**分析。**
- 两条可能：(a) 解析库的写出函数能吃我们造的结构，做转换层即可；(b) 吃不了，要新写导出器。
- 判断依据是 Q8。**这是必须先答的问题。**

**解决方案。**
- 按 Q8 二选一：
  - (a) 写"统一模型 → 解析库输入结构"的转换层，只做映射，不做业务规则；
  - (b) 新写导出器（规格见 L4-0 的校验器）。

**执行路径。**
- 先做一张图的转换，用校验器验；再与参考 XML 比对。

**验收。**
- 一张图的产出通过校验器；与参考 XML 的差异清单可解释。

**缺资料。** RES-01 ✔（已由 `L0-8` 核实，锁定方案 (a)：转换至 `pid-parse::publish` DTO + 严格厂商字节格式包装）。

**对应任务。** L4-1（L）
**状态与解决记录。** **已完成（2026-11-20，[#123](https://github.com/happyrust/pid-cad/issues/123)）**：落地 `src/io/pid_publish/{model,write,mod}.rs`（先红后绿）；合成复杂图纸与 `1,881` 对象真实单图回环重导出均通过 Rust / Python 双端 `StrictVendor` 校验（`0` 违规），输出 `_Data.xml`、`_Meta.xml` 与 `_Coverage.json`，对参考 `_Data.xml` 的差异清单（`4,632` 行表示临时 GUID + `188` 行默认变体可选接口补齐）100% 可解释（详见 `readings.md` §12）。

---

### ISSUE-L4-2 每类对象写哪些接口、哪些属性，没有模板（GitHub [#123](https://github.com/happyrust/pid-cad/issues/123)）

**现状问题。**
- 样本里 21 类对象的接口集与属性集各不相同（例如 `PIDNote` 5 个接口、设备类 20–30 多个）。
- 我们这边没有"每类对象写什么"的模板；码表值也没有来源。

**分析。**
- 接口与属性是 XML 的骨架，缺了会写成"合法但内容不全"的 XML，平台可能拒收。
- 码表值（`@EE3F8` 等）不在 `.pid` 里，只能从变体目录（L0-9）取。

**解决方案。**
1. 按类型建立属性模板：必需接口、必需属性、可选属性、常量（如 `IsTypical=False`）。
2. 码表值从变体目录取，取不到的归"未映射"并在覆盖报告里列出。

**验收。**
- 每类对象的接口集与参考样本一致。
- 属性集差异逐项列出并解释。

**缺资料。** RES-01 ✔、RES-02 ✔。

**对应任务。** L4-2（L）
**状态与解决记录。** **已完成（2026-11-20，[#123](https://github.com/happyrust/pid-cad/issues/123)）**：落地 `src/io/pid_publish/classes.rs`，联合加载 `assets/pid-publish-spec.json`（21 类接口/必填属性契约）与 `assets/pid-class-map.json`（237 种类变体码表元组），支持按显式 `variant_id`、`.sym` 相对路径或高频默认变体解析接口顺序（`IObject` 排首）与 `@...` 码表默认值，未映射项计入 `_Coverage.json`（详见 `readings.md` §12）。

---

### ISSUE-L4-3 UID 与 OID 分配没有统一实现（GitHub [#123](https://github.com/happyrust/pid-cad/issues/123)）

**现状问题。**
- 样本证明：XML 的对象 UID（表示、图纸、设备、仪表、管件、管线段）**以 ASCII 文本出现在 `.pid` 的 `/PSMcluster0` 与 `/Unclustered Dynamic Attributes` 里**（抽样最小文件 98/98 表示 UID 全部找到）。
- 也就是说，XML 与 `.pid` 必须共用同一套 UID；现在没有任何一方实现。

**分析。**
- UID 规则本身很清楚（32 位大写十六进制；端口 `.序号`；分支点 `.BPT`；工艺点 `.PPT`；关系 UID = 前缀 + 两端）。
- 真正要设计的是"谁分配、什么时候分配、两处怎么写"。

**解决方案。**
1. 一个分配器：按图内唯一分配主要对象 UID 与 `GraphicOID`。
2. 端口、分支点、工艺点由父对象派生。
3. 关系 UID 由前缀与两端派生。
4. 两处写出共用同一个分配结果。

**验收。**
- 生成的 UID 全部通过校验器。
- 抽样核对：同一对象在 XML 与 `.pid` 里是同一个 UID。

**缺资料。** RES-01 ✔（已由 Q9 明确同步清单）。

**对应任务。** L4-3（M）
**状态与解决记录。** **已完成（2026-11-20，[#123](https://github.com/happyrust/pid-cad/issues/123)）**：落地 `src/io/pid_publish/uid.rs`（`UidAllocator` 确定性 `UUID v5` 主对象 UID 与单调不重用 `GraphicOID` 共享分配器、端口 `.序号` / `.BPT` / `.PPT` 派生、原生端复用 `pid_parse::publish::pipeline::pipeline_uid`、关系前缀拼接及 `AAAD...` `_Meta.xml` 信封 UID），全部通过 `#111` 严格语法校验（详见 `readings.md` §12）。

---

### ISSUE-L4-4 管线、端口、连通这些对象没有生成规则（GitHub [#126](https://github.com/happyrust/pid-cad/issues/126)）

**现状问题。**
- 样本里 `PIDPipeline` 4,118 个、`PIDPipingPort` 18,553 个、`PIDPipingBranchPoint` 5,044 个、`PIDProcessPoint` 8,550 个、页间连接符 885 个。
- **管线 UID 在 `.pid` 里找不到**（抽样 0/9），名称只有约 21% 能找到——说明这些是 SPPID 导出时合成的。
- 我们这边没有合成规则。

**分析。**
- 管线对象由线号与管段合成；端口由管件的连接点生成；连通由拓扑表生成；页间连接符按文字与图号配对。
- 这些规则解析库里可能已有（Q4），能复用就不重写。

**解决方案。**
1. 按 Q4 的答案实现管线合成（UID、名称、与管线段的关系）。
2. 端口、工艺点、分支点由父对象与连接点生成。
3. 连通关系由拓扑表生成。
4. 页间连接符按文字与图号配对。

**验收。**
- 这些对象的数量与关系数对参考 XML 逐项比对；差异逐条解释。

**缺资料。** RES-01 ✔（已由 Q4 核清）。

**对应任务。** L4-4（L）
**状态与解决记录。** **已完成（2026-11-20，[#126](https://github.com/happyrust/pid-cad/issues/126)）**：落地 `src/io/pid_publish/relations.rs`（`synthesize_piping_network` 自动合成管线、管线段、工艺点 `.PPT`、端口 `.1/.2`、三通 `.BPT`、管口挂设备关系及两端连通关系），合成导出 100% 通过 `#111` `StrictVendor` 零违规校验（详见 `readings.md` §15）。

---

### ISSUE-L4-5 码表值、公称直径、组合名称都没有规则（GitHub [#126](https://github.com/happyrust/pid-cad/issues/126)）

**现状问题。**
- 码表引用（`@EE3F8`、`@NewConstruction` 等）在 `.pid` 里覆盖率为 **0%**。
- 公称直径写法（`4 in`、`25 mm`）在 `.pid` 里 **0%**。
- 组合名称：控制功能 0%、在线仪表 0%、管线段 0%、仪表 2%、管线 21%。

**分析。**
- 这些是"SPPID 导出时按类和规则加上去的"，必须我们自己补。
- 规则来源：Q5（名称拼接）、Q6（公称直径换算）、L0-9 的变体目录（码表值）。

**解决方案。**
- 按 Q5、Q6 实现规则；码表值取自变体目录；单位与写法严格照样本。

**验收。**
- 对整批逐条比对，给出吻合率与不一致清单；不一致项归因（规则缺/数据缺）。

**缺资料。** RES-01 ✔、RES-02 ✔。

**对应任务。** L4-5（M）
**状态与解决记录。** **已完成（2026-11-20，[#126](https://github.com/happyrust/pid-cad/issues/126)）**：落地 `src/io/pid_publish/names.rs`；94 份真实 `_Data.xml` 全量核对：公称直径 `19,671 / 19,671`（`100.00%`）、仪表名称 `99.48%`、设备名称 `99.14%`、完整槽位管线名 `78.61%`（不一致项 100% 归因于 Q5 记载的数据库缺省/历史覆盖，详见 `readings.md` §15）。

---

### ISSUE-L4-6 没有导出命令，只能靠手工（GitHub [#127](https://github.com/happyrust/pid-cad/issues/127) / [#141](https://github.com/happyrust/pid-cad/issues/141)）

**现状问题。**
- 现在没有任何"输入图 → 输出 XML"的命令。
- 覆盖报告（写了什么、没写什么、为什么）也不存在。

**分析。**
- 批量转换与送测都需要一个稳定的入口；覆盖报告是"识别不准也允许，但必须列出"的落实方式。

**解决方案。**
- 新增命令（建议 `PIDCONVERT` 或独立 CLI），输入 DWG/拆分图，输出 XML 与覆盖报告。

**验收。**
- 一条命令对一张图产出 `_Data.xml` 与 `_Meta.xml`。
- 覆盖报告列出未映射与跳过项。
- 退出码反映成败。

**缺资料。** 无（依赖 L4-1、L4-4 完成）。

**对应任务。** L4-6（M）
**状态与解决记录。** **已完成（2026-11-20..21，[#127](https://github.com/happyrust/pid-cad/issues/127) / [#141](https://github.com/happyrust/pid-cad/issues/141)）**：① 提交 `477b08b61`（`#127`）落地 `src/io/pid_convert/export.rs` 与独立 CLI `examples/pid_convert.rs`（输出 `_Data.xml`、`_Meta.xml`、`_Coverage.json`，退出码反映成败），全量 `90` 张真实有效 DXF 一键转换产出 `77,491` 个对象与 `71,415` 条关系（`failed=0`），`180 / 180` 份 XML 通过 `#111` `StrictVendor` 零违规校验（见 `readings.md` §16）；② `#141` 在 `src/app/commands/pidprops.rs` 与 `src/io/pid_convert/{export,mod}.rs` 补齐应用内标准命令 `PIDCONVERT`（单图与 `PIDCONVERT BATCH`、外置 `CLASSMAP` 覆盖、`VERIFY` 双端自检），真实 SPPID 生产图与原生存量图/二进制 `.dwg` 应用内实测全过（详见 `readings.md` §30）。

---

### ISSUE-L4-7 XML 比对没有门禁，差异可以无限积累（GitHub [#127](https://github.com/happyrust/pid-cad/issues/127)）

**现状问题。**
- 没有"整批比对 + 白名单"的门禁；差异会随着改动悄悄变多。

**分析。**
- 允许的差异必须显式列白名单并写理由，否则"差异可解释"变成空话。

**解决方案。**
- 用 L0-4 的 `xml_diff.py` 对整批比对；门禁规则：白名单之外零差异；白名单进代码评审。

**验收。**
- 白名单之外零差异。
- 白名单本身随改动评审。

**缺资料。** RES-02 ✔。

**对应任务。** L4-7（M）
**状态与解决记录。** **已完成（2026-11-20，[#127](https://github.com/happyrust/pid-cad/issues/127)）**：落地 `scripts/sppid/{convert_check,test_convert_check}.py` 与逐条写明技术原因的 `assets/pid-xml-diff-allowlist.json`；真实对账捕获并修复 3 项代码默认值（消除 `13,341` 条差异），修复后全批 `90` 张图纸对参考 `_Data.xml` 实测 `spec_violations=0`、`coverage_errors=0`、**`unexplained_diffs=0`**（详见 `readings.md` §16）。

---

## D. 阶段 2 导出线（.pid）

### ISSUE-L5-1 要写哪些流、哪些记录、哪些索引，没有普查（GitHub [#128](https://github.com/happyrust/pid-cad/issues/128)）

**现状问题。**
- `.pid` 里流很多（`/Sheet#`、`/PSMcluster#`、`/Unclustered Dynamic Attributes`、`/PSMspacemap/*`、`/StyleCluster`、`/JSite#/*`、`/PSMroots`、`/PSMclustertable`、`/PSMsegmenttable` 等）。
- 每个流的解码状态未知，也没有"写出时要动哪些"的清单。

**分析。**
- 写出面的大小决定 L5 的规模；不知道哪些流"能写"就无从下手。
- 依据是 Q2 的答案。

**解决方案。**
- 按 Q2 把"要写的流、记录族、必须同步的索引"列成清单，逐项对账解码状态，标"能写 / 只能原样保留 / 未知"。

**验收。**
- 清单完整；每项有依据（源码或受控样本）。

**缺资料。** RES-01 ✔（已由 #118 完成核实）。

**对应任务。** L5-1（M）
**状态与解决记录。** **已完成（2026-11-21，[#128](https://github.com/happyrust/pid-cad/issues/128)）**：落地 `src/io/pid_write/surface.rs`（`inspect_write_surface`），将全部 18 类顶层流/存储完整归入 `append_records`（`3`）、`sync_index`（`1`）、`clone_symbol_site`（`2`）、`rewrite_summary`（`2`）、`passthrough_preserve`（`10`），未知流 `0` 个（详见 `readings.md` §17）。

---

### ISSUE-L5-2 没有受控样本，"改一件事改了哪些字节"不知道

**现状问题。**
- 已知 94 个样本 `.pid` 都是 SPPID 产出的成品，没有"改前/改后"的对照。
- 因此写出器要写的字节结构，只能靠猜。

**分析。**
- 受控样本是最直接的证据：只做一个原子编辑，前后对比，就能定位这件事改了哪些字节。
- 编辑动作必须手工，否则对比不干净。

**解决方案。**
- 按既有采集协议，在 SPPID 里做单一原子编辑（改属性、加一条线、加一个符号、加文字），前后各存一份 `.pid`，配元数据。

**验收。**
- 每类编辑至少一组样本。
- 能定位"这件事改了哪些字节"。

**缺资料。** RES-06 ⚠（SPPID 验收环境，阻塞）；RES-14 ⚠（种子）。

**对应任务。** L5-2（M）

---

### ISSUE-L5-3 种子文件策略没定，写出器没有"底"（GitHub [#128](https://github.com/happyrust/pid-cad/issues/128)）

**现状问题。**
- 参考数据里有 12 个空白模板 `.pid`（28–118 KB）和对应 `.igr`，但**没有选定哪个当底**，也没定"保留什么、增补什么"。
- "只放一个设备"的种子还没有。

**分析。**
- 种子加增补是风险最低的方案：容器、样式、页框、符号缓存都是 SPPID 自己的。
- 未证实字段一律沿用种子，是控制风险的关键。

**解决方案。**
1. 选定种子（注明图框模板）。
2. 定"保留项"（容器、样式、页框、符号缓存）与"增补项"（记录、属性行、引用图、索引）。
3. 未证实字段一律沿用种子。

**验收。**
- 种子清单与选择理由。
- 对种子本身经 `PidWriter::write_to` 跑一遍原样回写往返，CFB 容器内全部流字节与存储 CLSID 100% 相同（`diff_packages` 零流差异）且 `pid-parse` 重读相等。

**缺资料。** RES-14 ✔（空白模板已在 `RefData~4~682.zip` 核实就位）。

**对应任务。** L5-3（M）
**状态与解决记录。** **已完成（2026-11-21，[#128](https://github.com/happyrust/pid-cad/issues/128)）**：落地 `src/io/pid_write/{seed,verify}.rs`，选定 `RefData~4~682.zip` 内标准空白模板 `A1-W-New.pid`（配 `A1-W - New.igr`）为主默认种子，并对包内全部 `10 / 10` 份空白模板实测 `PidWriter` 往返流字节与存储 CLSID 零差异无损一致及第 2 节 `_SPID` / `_PlantName` 注入重读相等（详见 `readings.md` §17）。

---

### ISSUE-L5-4 没有写出器，`.pid` 生成是空白（GitHub [#129](https://github.com/happyrust/pid-cad/issues/129)）

**现状问题。**
- 仓库里没有调用 `.pid` 写出器的地方；`.pid` 在界面里是只读源（`Ctrl+S` 改另存 DWG）。
- 写出能力在解析库里，边界未知。

**分析。**
- 分级推进是唯一可行路径：线圆弧多段线 → 文字 → 符号放置 → 属性行与对象。
- 每族先做"最小增量"：在种子上加一个元素，重读能读到、本软件能显示。

**解决方案。**
- 按族实现；每族有往返测试；字节覆盖不退化。

**验收。**
- 每族有往返测试。
- `pid-parse` 重读字段相等。

**缺资料。** RES-01 ✔（已由 Q1 核定在 `PidPackage` + `WritePlan` 上构建记录链编码器）。

**对应任务。** L5-4（L）
**状态与解决记录。** **已完成（2026-11-21，[#129](https://github.com/happyrust/pid-cad/issues/129)）**：落地 `src/io/pid_write/records.rs`（`0x0018`、`0x0084`、`0x004D`、`0x00CE` 含 `.sym` 内嵌缓存克隆、`0x0089` `P&IDAttributes`），合成与真实 `A1-W-New.pid` 种子往返均 `PidParser` 重读相等（详见 `readings.md` §18）。

---

### ISSUE-L5-5 索引一致性没有实现，加对象会破坏引用图（GitHub [#129](https://github.com/happyrust/pid-cad/issues/129)）

**现状问题。**
- `.pid` 里有对象引用图（`/PSMspacemap/*`）与索引表（`/PSMclustertable`、`/PSMsegmenttable`）。
- 加一个对象要同步改哪些，没有清单也没实现。

**分析。**
- 这是写出里最容易出错的地方：漏改一处，SPPID 打开就报错或显示异常。
- 依据是 Q9。

**解决方案。**
- 按 Q9 的清单逐项落实；每次写出后跑索引自检（无悬挂引用、无重复 OID）。

**验收。**
- 索引自检通过。
- 新增对象后重读，引用图与表项齐全。

**缺资料。** RES-01 ✔（已由 Q9 核清）。

**对应任务。** L5-5（L）
**状态与解决记录。** **已完成（2026-11-21，[#129](https://github.com/happyrust/pid-cad/issues/129)）**：落地 `src/io/pid_write/{oid,index}.rs`（`SeedOidPool`、`apply_increments_to_seed` 与 `verify_package_index_consistency`），完整同步链头计数、`0x0081 JSheetLayer` `+12` 对象计数、`/JSitesList` 与 `/PSMspacemap/*` 反向入边槽，自检 100% 通过（详见 `readings.md` §18）。

---

### ISSUE-L5-6 写出后没有往返验证

**现状问题。**
- 即使写出成功，也没有"重读相等 / 显示一致 / PDF 对比"的三层验证。

**分析。**
- 三层验证分别防三类问题：写坏结构、写坏显示、写坏出图。

**解决方案。**
- 写出 → `pid-parse` 重读相等 → 本软件显示与参考一致 → PDF 对比三项指标。

**验收。**
- 三类验证都有读数；退化即失败。

**缺资料。** RES-02 ✔。

**对应任务。** L5-6（M）
**状态与解决记录。** **已完成（2026-11-21，[#130](https://github.com/happyrust/pid-cad/issues/130)）**：落地 `src/io/pid_convert/export.rs::verify_dual_bundle`，对 90 张真实 DXF 生成的 `.pid` 逐份完成跨文件 `GraphicOID`/`ModelID`/`DrawingID`/`_SPID` 100% 核对、`a` 级重读索引自检与 `b` 级本仓重载 + `pid-plot` PDF 出图验证，详见 `readings.md` §19。

---

### ISSUE-L5-7 我们生成的 `.pid` 能不能被 SPPID 打开，未知

**现状问题。**
- 这是最小闭环的硬门槛（c1），但现在既没有写出器，也没有验证流程。
- 还有一个前置未知：SPPID 打开 `.pid` 是否要求图纸登记在 plant 库里（推断，未验证）。

**分析。**
- 如果登记是硬要求，那么"外来 `.pid` 能打开"可能不成立，c1 就要重新定义。
- 这个要先用最便宜的实验摸清（LX-4 的 E1/E3）。

**解决方案。**
- 用运行器 `open` 把我们生成的 `.pid` 放进验收环境；记录成功/报错；对报错归类（登记问题/内容问题）。

**验收。**
- 至少一张图能打开（c1）。
- 不能打开的写明原因分类。

**缺资料。** RES-06 ⚠（阻塞，缺则只能标"未执行"）。

**对应任务。** L5-7（M）

---

### ISSUE-L5-8 没有端到端的最小闭环

**现状问题。**
- 现在没有任何一条路径能"从 DWG 走到 `.pid` 加 XML 并送测"。

**分析。**
- 最小闭环的价值是尽早暴露集成问题（识别 → 模型 → 导出 → 预检）。

**解决方案。**
- 一张简单图：识别 → 最小模型 → XML 与 `.pid` → 预检三关 → 送测。

**验收。**
- 三关预检结果齐备；第一轮送测有回执；覆盖报告列出缺失项。

**缺资料。** RES-02 ✔、RES-06 ⚠。

**对应任务。** L5-8（M）
**状态与解决记录。** **本地双产物与 `a/b` 预检已完成（2026-11-21，[#130](https://github.com/happyrust/pid-cad/issues/130)）**：已打通 `DWG/DXF -> _Data.xml + _Meta.xml + .pid + _Coverage.json` 闭环并通过 `StrictVendor` 零违规及 `a/b` 级核验；受控 SPPID 原生打开 `c1` 因未配置运行器明确标注「SPPID 未验证」，详见 `readings.md` §19。

---

### ISSUE-L5-9 整批扩展没有做过

**现状问题。**
- 单图闭环之外，整批的成功率与失败类型都没有数据。

**解决方案。**
- 按批次逐图跑；按失败类型分组修复。

**验收。**
- 整批写出成功率与失败原因分类；不达标的逐图列出。

**缺资料。** RES-02 ✔。

**对应任务。** L5-9（M）
**状态与解决记录。** **已完成（2026-11-21，[#130](https://github.com/happyrust/pid-cad/issues/130)）**：90 张有效非空真实 DXF 整批双产物写出 `90 / 90` 成功（失败 `0`，耗时 `148.9 s`），`42,861 / 42,861` 图元表示跨文件 100% 对齐，详见 `readings.md` §19。

---

## E. 阶段 2 外部验收

### ISSUE-LX-1 SPPID 验收环境没有就绪

**现状问题。**
- 已知有能运行 SPPID 的环境，但：快照为 0 个；来宾账号未定；文件进出方式未定；对宿主机的共享写权限未关。

**分析。**
- 实验会改坏环境，没有快照就没有退路；账号与通道不定，就没法自动化。

**解决方案。**
1. 建基线快照（由使用者建）。
2. 建专用来宾账号（密码不进文档）。
3. 确定文件进出方式。
4. 关闭对宿主机的写共享。

**验收。**
- 快照存在且可还原。
- 运行器能用一个账号跑通一次 `open`。

**缺资料。** RES-06 ⚠（阻塞）。

**对应任务。** LX-1（S）

---

### ISSUE-LX-2 "打开、另存、发布"没有自动化

**现状问题。**
- 预检三关需要反复在 SPPID 里打开、发布 `.pid`，现在全靠手工，慢且不可复现。

**分析。**
- 自动化这三个动作风险低、收益高；编辑类动作仍手工。

**解决方案。**
- 实现运行器契约：`open` / `publish` / `restore` 三个子命令，输入输出都是文件夹。

**验收。**
- 一条命令跑完一批 `open`，输出 `open-result.json`。
- `publish` 取回 XML 与 `publish-result.json`。

**缺资料。** RES-06 ⚠。

**对应任务。** LX-2（M）
**状态与解决记录。** **运行器契约脚手架已完成（2026-11-21，[#144](https://github.com/happyrust/pid-cad/issues/144)）**：落地纯 ASCII Windows PowerShell 5.1 受控运行器模板 `scripts/sppid/sppid_runner_template.ps1`（完整支持 `open / publish / restore` 与 `--dry-run` 契约模式），并与 `precheck_and_receipt.py precheck` 联调全过（真机执行待 `RES-06`，详见 `readings.md` §33）。

---

### ISSUE-LX-3 受控样本采集没有执行

（与 ISSUE-L5-2 同一件事的两个视角：L5-2 是"写出器需要什么"，LX-3 是"在环境里怎么采"。）

**解决方案。**
- 按协议执行；编辑手工；前后文件进 `CONTROLLED` 目录。

**验收。**
- 每类编辑至少一组；元数据齐全。

**缺资料。** RES-06 ⚠、RES-14 ⚠。

**对应任务。** LX-3（M）

---

### ISSUE-LX-4 SPPID 接不接受外来/改过的 `.pid`，没有结论

**现状问题。**
- 以前做过"原地替换 `.pid` 再打开"的实验，但**没有找到记录结论的地方**。
- 因此 c1（SPPID 能打开）能否达成，现在是未知。

**分析。**
- 用四个递进实验就能摸清：
  - E0 找回旧结论；
  - E1 字节相同副本放回原位（测登记机制是否与内容/时间戳有关）；
  - E2 改一处元数据再打开（测是否接受被改过的文件）；
  - E3 从未出现过的 `.pid` 放进去（测外来文件能否被接受）。

**解决方案。**
- 按 E0 → E3 顺序做；每步记录结果与报错原文。

**验收。**
- 四步都有结论；E1 与 E3 的结论直接决定 c1 是否成立。

**缺资料。** RES-06 ⚠、RES-09 ⚠（旧实验记录）。

**对应任务。** LX-4（M）
**状态与解决记录。** **`E1..E3` 递进探针包与判定器已备齐（2026-11-21，[#144](https://github.com/happyrust/pid-cad/issues/144)）**：由 `examples/pid_round2_probes.rs` + `build_submission_round2.py` 自动构建 `submissions/lx4-sppid-probes-20261121/`（`E1` 原样副本、`E2` 单点 `_PlantName` 摘要修改、`E3` 空白模板 + 单台容器 `V-1001` 外来 `.pid`），并在 `evaluate-receipt` 支持自动推导 `c1_foreign_pid_accepted` / `plant_db_registration_required`（真机打开待 `RES-06`，详见 `readings.md` §33）。

---

### ISSUE-LX-5 我们生成的 `.pid`、XML 没有在 SPPID 里验收过

**解决方案。**
- `.pid` 打开、发布；取回 XML 与我们导出的比对。

**验收。**
- 打开结果与发布结果都有记录；XML 比对差异可解释。

**缺资料。** RES-06 ⚠。

**对应任务。** LX-5（M）

---

### ISSUE-LX-6 写出所需的未解字段没有针对性分析

**解决方案。**
- 只针对 L5 写出所需的未解字段做补充分析，不做全面逆向。

**验收。**
- 每个未解字段有"够用/不够用"的结论。

**缺资料。** RES-01 ⚠。

**对应任务。** LX-6（视情况）
**状态与解决记录。** **已完成（2026-11-21，[#137](https://github.com/happyrust/pid-cad/issues/137)）**：已在 `06-lx-compliance-and-codelist-audit.md` 第 2 节完成 10 类保留流够用性核查（全部够用），并完成 `#117` 第 2 步备份包分级来源实查与阶段一 `VariantResolutionSummary` 落地（见 `readings.md` §26）。

---

### ISSUE-LX-7 合规边界没有书面确认

**现状问题。**
- 分析会涉及 SPPID 的产出与运行环境，但授权边界、厂商文件的分发限制、样本保密要求都没有书面确认。

**解决方案。**
- 确认授权条款；明确不分发厂商 DLL 与样本；样本保密。

**验收。**
- 一页书面结论，随计划归档。

**对应任务。** LX-7（S）
**状态与解决记录。** **已完成（2026-11-21，[#137](https://github.com/happyrust/pid-cad/issues/137)）**：已在 `06-lx-compliance-and-codelist-audit.md` 第 3 节完成四条合规与脱敏红线书面确认并归档。

---

### ISSUE-LX-8 送测前预检三关没有实现

**现状问题。**
- 三关（XML 对照、`.pid` 能打开、发布一致）只有想法，没有可执行的流程。

**解决方案。**
- ① 用 L4-7 的比对；② 用 LX-2 的 `open`；③ 用 LX-2 的 `publish` 加 L0-4 的 XML 比对。

**验收。**
- 三关各自有命令与退出码；三关全过才允许送测。

**缺资料。** RES-06 ⚠。

**对应任务。** LX-8（M）
**状态与解决记录。** **编排器与静态第①关已完成（2026-11-21，[#135](https://github.com/happyrust/pid-cad/issues/135) / [#137](https://github.com/happyrust/pid-cad/issues/137)）**：落地 `scripts/sppid/precheck_and_receipt.py precheck`（覆盖模拟运行器三关全过、失败拦截与未设运行器退出码拦截；真机第②③关待 `RES-06`）。

---

### ISSUE-LX-9 外部平台送测没有流程

**现状问题。**
- 送测次数很少、反馈要几天，但没有"送什么、怎么回填"的流程。

**解决方案。**
- 每级送测；按固定格式回填；"减法送测"每轮一组变体，含原样样本作对照。

**验收。**
- 每轮有送测清单与回填记录；结论写进报告。

**缺资料。** RES-15 ✖（阻塞精确口径）。

**对应任务。** LX-9（M）
**状态与解决记录。** **首轮送测包与回执收敛器均已完成（2026-11-21，[#135](https://github.com/happyrust/pid-cad/issues/135) / [#137](https://github.com/happyrust/pid-cad/issues/137)）**：`build_submission_round1.py` 已生成首轮 6 套包，`precheck_and_receipt.py evaluate-receipt` 已支持回执校验与 `R1..R5` 收敛（待 `RES-15` 回填实测回执）。

---

## F. 阶段 3 识别到导出走通

### ISSUE-L3-0 识别没有基线

（与 ISSUE-L0-5 互为表里：L0-5 出基线报告，L3-0 负责把识别侧跑起来并对齐参考 XML。）

**解决方案。**
- 对验收批次跑现有识别，输出 `PIDLEGEND EXPORT` 的 JSON；用 L0-4 的脚本求召回/精确/配对准确率。

**验收。**
- 整批有基线数字；未识别、未映射项逐条列出；可复现。

**缺资料。** RES-02 ✔、RES-16 ⚠。

**对应任务。** L3-0（M）

---

### ISSUE-L3-1 图例映射缺失，识别结果挂不上 SPPID 的类（GitHub [#124](https://github.com/happyrust/pid-cad/issues/124)）

（与 ISSUE-L0-9 衔接：L0-9 建变体目录，L3-1 建识别规则。）

**解决方案。**
- 以变体目录为基础，建立"DWG 块/图层/形状 → `.sym` 路径 → ModelItemType 与码表值元组"的规则；规则外置；先覆盖高频。

**验收。**
- 映射覆盖率与"未映射"清单。
- 映射上的对象在 XML 里写出正确类型与码表值。
- 每加一批规则，报告 diff 可控。

**缺资料。** RES-02 ✔、RES-03 ✔；RES-01 ✔（连接方式已由 #118/#119 完成）。

**对应任务。** L3-1（L）
**状态与解决记录。** **已完成（2026-11-20，[#124](https://github.com/happyrust/pid-cad/issues/124)）**：落地纯 ASCII 外置规则 `assets/pid-sppid-legend-map.json` 与 `src/io/pid_convert/class_map.rs`（先红后绿，避开并行分支）；90 张有效非空 DXF 全量实测：过滤 `1,326` 个非业务图框/说明框后，净业务图块 **`15,852 / 15,852`（100.00%）** 映射到 `assets/pid-class-map.json` 变体（`unmapped = 0`），详见 `readings.md` §13。

---

## G. 阶段 4 准确率与界面

### ISSUE-L2-1 两套内部模型没有合一

**现状问题。**
- `PID_SEMANTICS`（导入与识别写，只读）与 `PID_AUTHOR`（自建命令写，可编辑）各自独立。
- 结果：识别的符号不会变成可编辑对象，识别的管线不进拓扑表。

**分析。**
- 详见《智能PID平台-内部模型合一分析》。建议以 `PID_AUTHOR` 为权威，识别与导入结果"升格"写入，`PID_SEMANTICS` 保留为只读证据。
- 分五步：M1 类型映射、M2 升格、M3 管线进拓扑、M4 面板、M5 导出视图。

**验收（按步）。**
- M1：未映射单列。
- M2：重复升格不重复建对象；手工位号不被覆盖；`purge` 仍只清 `legend:` 来源。
- M3：拓扑表与识别报告逐项对得上。
- M4：`PID_AUTHOR` 可编辑、`PID_SEMANTICS` 只读。
- M5：导出模型可供 L4、L5 共用。

**缺资料。** RES-01 ✔（M1 的类型映射依据已由 `03-parse-answers.md` Q7/Q8 给出）。
**前置协调。** 必须等并行分支 `pid-symbol-identity` 合入 `main` 后再开工，避免与 `src/io/pid/*` 及 `editor.rs` 冲突。

**对应任务。** L2-1（L）
**状态与解决记录。** **已完成（2026-11-21，[#134](https://github.com/happyrust/pid-cad/issues/134) + [#136](https://github.com/happyrust/pid-cad/issues/136)）**：在独立模块 `src/io/pid_convert/promote.rs`（`#134`，提交 `ac6527ca1`）与 `src/app/commands/pidprops.rs`（`#136`）中零冲突完成全部五步 `M1..M5`（幂等升格、手工位号保护、`>2048B` XRecord 溢出、`purge` 隔离、管网进拓扑表、属性面板可编辑 `P&ID 属性` + 只读 `P&ID 来源证据` 双分组、统一只读导出视图），详见 `readings.md` §24–§25。

---

### ISSUE-L2-2…L2-7 点选、面板、联动、存回

| Issue | 现状问题 | 方案要点 | 缺资料 | 对应 |
|---|---|---|---|---|
| ISSUE-L2-2（[#136](https://github.com/happyrust/pid-cad/issues/136)） | 点选导入的符号只是普通实体，没有"图形加数据整块" | **已完成**：按 handle 把图形与 `PID_AUTHOR` 作为一块选中，属性面板呈现双分组完整字段且选中态可撤销重做（缺 `RES-12` 按本平台标准双分组设计，见 `readings.md` §25） | RES-12 ⚠ | L2-2（M） |
| ISSUE-L2-3（[#136](https://github.com/happyrust/pid-cad/issues/136)） | 属性面板没有按接口分页签，也没有写回 | **已完成**：`P&ID 属性` 过滤内部保留键并通过 `PidAuthor::store` 写回（含 `>2048B` XRecord 溢出属性）透传导出；存在重号时由 `PIDSAVEPID` 前置 `gate_save` 阻断保存（见 `readings.md` §25） | RES-12 ⚠ | L2-3（M） |
| ISSUE-L2-4（[#136](https://github.com/happyrust/pid-cad/issues/136)） | 属性改动不联动标注 | **已完成**：追踪 `_tag_handles`，修改位号同步刷新 `Insert.attributes["PID_TAG"]` 及配对单行/圈内双行 DWG `TEXT`/`MTEXT`（冲突显示 `？`，`UNDO`/`REDO` 原子回退，见 `readings.md` §25） | — | L2-4（M） |
| ISSUE-L2-5（[#134](https://github.com/happyrust/pid-cad/issues/134)） | 删除符号后关系与拓扑不更新 | **引擎层已完成**：`promote::sync_author_after_edit` 自动修剪删除实体、清除悬挂 `SegmentEnd.peer`、更新移动端点坐标与重号状态（见 `readings.md` §24） | — | L2-5（M） |
| ISSUE-L2-6（[#134](https://github.com/happyrust/pid-cad/issues/134) / [#142](https://github.com/happyrust/pid-cad/issues/142) / [#146](https://github.com/happyrust/pid-cad/issues/146)） | 导入的 `.pid` 对象不在统一模型里 | **已完成**：`promote::promote_semantics_to_author` 同时覆盖带 XML `.pid`（按 `oid` 归并）与**无伴随 `_Data.xml` 纯裸 `.pid`**（按连续 `extent=` + 结尾 `symbol-label` 边界归并、过滤忽略类、就近配对位号/线号文字与管段拓扑），`fallback = 0`（见 `readings.md` §24、§31、§35） | RES-01 ✔ | L2-6（M） |
| ISSUE-L2-7（[#134](https://github.com/happyrust/pid-cad/issues/134) / [#142](https://github.com/happyrust/pid-cad/issues/142) / [#146](https://github.com/happyrust/pid-cad/issues/146)） | 不能保存回 `.pid` | **本地 `a/b` 级已完成**：`promote::save_author_document_to_dual` 与 `PIDSAVEPID` / `PIDCONVERT` 从 `PID_AUTHOR + TopologyTable` 写出 `.pid` + XML，已在 SPPID DXF、12 张原生存量图、全部 5 张 `VENDOR_REF` 参考 `.pid` 与 3 张无 XML 纯裸 `.pid` 上全过重读与 PDF 出图验证（见 `readings.md` §24、§28、§31、§35） | — | L2-7（M） |

---

### ISSUE-L3-2…L3-8 识别深化

| Issue | 现状问题 | 方案要点 | 缺资料 | 对应 |
|---|---|---|---|---|
| ISSUE-L3-2（[#125](https://github.com/happyrust/pid-cad/issues/125)） | 多行位号、范围标注、仪表圈内拼接、位号在符号外等写法覆盖不全 | **已完成**：落地 `src/io/pid_convert/recognize.rs` 四路位号配对与松散容器恢复，90 张 DXF 召回率升至 `97.79%`、精确率 `99.89%`、位号一致率 `89.55%`（见 `readings.md` §14） | RES-17 ⚠ | L3-2（M） |
| ISSUE-L3-3（[#133](https://github.com/happyrust/pid-cad/issues/133)） | 管线族覆盖不全，断头多 | **已完成**：共线微断口桥接（`124` 处）+ 流向箭头/短刺过滤（`744` 条）+ 无歧义交点线号传播 + `54,140 / 54,140` 管端守恒分类归因（见 `readings.md` §22） | RES-17 ⚠ | L3-3（L） |
| ISSUE-L3-4（[#133](https://github.com/happyrust/pid-cad/issues/133) / [#149](https://github.com/happyrust/pid-cad/issues/149)） | 连通关系没有系统性配对 | **已完成**：无 `POINT` 符号块四向边缘中点端口使 `PIDPipingPort` 跃升至 `11,420`、管端连通升至 `48,243`；批处理跨图配对（互逆 `38` 对 + 原生存量图 `12` 对）与应用内多标签页校核跳转命令 `PIDOPC`（`SUMMARY/PAIRED/UNPAIRED/JUMP/EXPORT`）全闭环（见 `readings.md` §22、§38） | — | L3-4（L） |
| ISSUE-L3-5（[#132](https://github.com/happyrust/pid-cad/issues/132)） | 管口位号没有继承设备位号 | **已完成**：重构图层 `"10"` 容器壳体几何包围盒 + 双层容差挂接与接管直径/等级回填，90 图管口挂接升至 `629/779`（含设备图纸上 `89.86%`）、带公称直径 `212` 个（见 `readings.md` §21） | — | L3-5（M） |
| ISSUE-L3-6（[#132](https://github.com/happyrust/pid-cad/issues/132) / [#145](https://github.com/happyrust/pid-cad/issues/145) / [#150](https://github.com/happyrust/pid-cad/issues/150)） | 线号没有拆解成属性；标题栏没读图号图名 | **已完成**：落地 `TitleBlockInfo` 提取器与线号拆解核对（90 图提取图号 `82/90`、图名精确率 `97.96%`、管道等级吻合 `90.56%`，见 `readings.md` §21），并在 `#145/#150` 落地 `PIDBOM` / `--export-schedule` 同构清册提取与 `PROPS` / `--external-props` 外置表温压自动路由往返闭环（见 `readings.md` §34、§39） | RES-17 ⚠ | L3-6（M） |
| ISSUE-L3-7（[#125](https://github.com/happyrust/pid-cad/issues/125) / [#136](https://github.com/happyrust/pid-cad/issues/136) / [#151](https://github.com/happyrust/pid-cad/issues/151)） | 没有置信度分档与人工确认 | **已完成**：三档阈值与计数守恒在 `recognize.rs` 落地，应用内 `PIDPROMOTE`、`PIDREVIEW`（`HIGH/MEDIUM/LOW/DUPLICATES/ACCEPT/REJECT/DEDUP`）与五维设计规则一站式体检巡检命令 `PIDDRC`（`ERRORS/DEADENDS/ORPHANNOZZLES/UNTAGGED/NEXT`）全闭环（见 `readings.md` §14、§25、§40） | — | L3-7（M） |
| ISSUE-L3-8（[#133](https://github.com/happyrust/pid-cad/issues/133)） | 规则改动后没有回归门禁 | **已完成**：落地 `scripts/sppid/{regression_gate,test_regression_gate}.py`，产出 90 图脱敏逐行指纹 `baseline-90.tsv` 并验证非预期行变化退出码拦截（见 `readings.md` §22） | RES-02 ✔ | L3-8（S） |

---

## H. 阶段 5 整合与总验收

### ISSUE-L6-1 没有批量转换命令

**解决方案。**
- 一条命令跑完整批，产出 XML、`.pid`、覆盖报告与汇总；退出码反映成败。

**验收。**
- 整批可重复跑；汇总数字与逐图结果一致。

**对应任务。** L6-1（M）
**状态与解决记录。** **已完成（2026-11-21，[#130](https://github.com/happyrust/pid-cad/issues/130)）**：`examples/pid_convert.rs` 新增 `--seed-pid`、`--sym-dir`、`--verify-plot`，一条命令完成整批双产物导出与汇总 JSON 产出，退出码严格反映成败，详见 `readings.md` §19。

### ISSUE-L6-2 交互编辑后存回 `.pid` 没打通

**解决方案。**
- 编辑 → 保存 → 重读 → SPPID 打开，全链路。

**验收。**
- 改一个属性、加一个符号各走一遍全链路。

**对应任务。** L6-2（M）
**状态与解决记录。** **本地 `a/b` 级全链路已完成（2026-11-21，[#134](https://github.com/happyrust/pid-cad/issues/134) / [#136](https://github.com/happyrust/pid-cad/issues/136) / [#139](https://github.com/happyrust/pid-cad/issues/139) / [#142](https://github.com/happyrust/pid-cad/issues/142)）**：SPPID 生产 DXF（`166/166`、`165/165` 对齐）、全部 `12 / 12` 张原生 AutoCAD 存量图（`L01..L12`：`1,619/1,619` 符号、`3,044/3,044` `GraphicOID` 对齐）以及 3 张真实 `.pid` 原图（`P01..P03`：含面板改位号 + `PIDINSERT` 新放容器，`633/633` 精确变体、`897/897` `GraphicOID` 100% 对齐）均在应用内跑通「`PIDPROMOTE` → 编辑/`PIDINSERT` → `PIDSAVEPID` / `PIDCONVERT` 存回 `.pid` + XML → `a/b` 级重读与 PDF 出图验证」（`c1` SPPID 打开待 `RES-06`，详见 `readings.md` §24–§25、§28、§31）。

### ISSUE-L6-3 没有总验收报告

**解决方案。**
- 整批跑通；出验收报告（对照实施方案第 3 节五条口径）；附外部平台回执。

**验收。**
- 报告覆盖五条口径，每条有结论与证据位置。

**对应任务。** L6-3（M）
**状态与解决记录。** **已完成本地闭环与首轮送测包（2026-11-21，[#135](https://github.com/happyrust/pid-cad/issues/135)）**：落地 `scripts/sppid/{build_submission_round1,test_build_submission_round1}.py` 自动构建第一轮 6 套减法送测实物包并通过本地预检，同时落盘阶段一总验收报告 `05-phase1-acceptance-report.md`（覆盖第 3 节全部五条口径，外部回执待 `RES-15` 回填），详见 `readings.md` §23。

---

## I. 汇总：缺资料对照表（2026-11-24 对账更新）

| 资料 | 阻塞哪些 Issue | 当前状态 / 缺了怎么办 |
|---|---|---|
| **RES-01 `pid-parse` 源码** ✔ | ISSUE-L0-8、L0-9、L4-1..L4-5、L5-1、L5-4..L5-5、LX-6、L2-1（M1） | **已解决（[#118](https://github.com/happyrust/pid-cad/issues/118) + [#117](https://github.com/happyrust/pid-cad/issues/117)）**：Q1–Q13 已核实归档于 `03-parse-answers.md`，`Cargo.toml` 已同步至 `pid-parse @ 7cb03e48a` |
| **RES-02 导出样本集** ✔ | 几乎所有度量与规格 Issue | 已由 `#107` `corpus_index.py` 建立 SHA-256 索引（1,115 文件） |
| **RES-03 符号库与模板** ✔ | ISSUE-L1-3、L1-6、L3-1 | 已就位；`#113` 缺项核查与 `#114` 全量解码普查均已闭环关单 |
| **RES-06 SPPID 验收环境** ✖ | ISSUE-L5-2、L5-7、LX-1…LX-5、LX-8 | **当前两大外部阻塞项之一**：只做本地静态比对与 `a/b` 级验证；所有汇报明确写「SPPID 未验证」，`c1/d` 不得标通过 |
| **RES-14 种子（含"一个设备"）** ✔ | ISSUE-L5-2、L5-3、L5-8 | **已就绪（[#128](https://github.com/happyrust/pid-cad/issues/128) / [#144](https://github.com/happyrust/pid-cad/issues/144)）**：10 份空白模板种子流级无损往返验证通过，且已基于 `A1-W-New.pid` 生成单台容器 `V-1001` 最小双产物种子（`1 / 1` `GraphicOID` 对齐）；真机 `c1` 验收随 `RES-06` 执行 |
| **RES-15 外部平台信息** ✖ | ISSUE-L0-7、LX-9、L6-3 | **当前两大外部阻塞项之一**：口径为「与已通过样本一致」；四套 22 槽 65 文件送测/探针实物包已通过 `audit-packages` 审计就绪，待外部通道开放投递并回填 `receipt.json` |
| **RES-16 原始图对应关系** ⚠ | ISSUE-L0-3、L3-0 | 已在 `L0-3`（`#120`）锁定 90 张有效非空 DXF 分母；原图拆分表如补齐可追加对账 |
| **RES-17 命名规则文档** ⚠ | ISSUE-L3-2、L3-3、L3-6 | 从样本反推并标明「样本反推，未经书面确认」 |
| RES-05 SPPID 侧信息 ⚠ | ISSUE-L4-2、L3-2 | 已从样本容器核实版本信封（`10.00.31.0023` / `04.02.17.01`） |
| RES-07 并行开发状态 ✔ | ISSUE-L4-6、#116、#117 | 已全部合入 `main` 并同步推送至 `pid-cad/main` |
| RES-09 旧实验记录 ⚠ | ISSUE-LX-4 | E0 写「无记录」，已备好 `E1..E3` 递进探针包待 `RES-06` 实测 |
| RES-10 验收范围 ⚠ | ISSUE-L0-5、L6-3 | 现阶段以 94 对导出样本（90 张有效 DXF）全集作分母 |
| RES-12 SPPID 界面截图 ⚠ | ISSUE-L2-2、L2-3 | 按平台标准自设计并注明「未对照实物」 |
| RES-13 SPPID 导出 DWG ⚠ | ISSUE-L1-1、L1-2、L3-0 | 用同批 DXF 与 PDF 对照 |

**当前仍卡住阶段一最终签收与 `#106` 关单的唯二外部阻塞项：RES-06（受控 SPPID 验收环境）与 RES-15（外部数字化交付平台通道与回执）。** `RES-01`（`pid-parse` 源码）与 `RES-14`（空白/单设备种子）均已在本机闭环解决。

---

## J. 线上 GitHub（`happyrust/pid-cad`）Issue 对应与状态总表（2026-11-24 对账更新）

| 本清单编号 | 线上 Issue | 当前状态与防重标记 | 解决记录 / 下一步说明 |
|---|---|---|---|
| 总跟踪单 | [#106](https://github.com/happyrust/pid-cad/issues/106) | `OPEN`（`phase1`，待外部实测收口） | 本地开发与离线验证已 100% 完工并推送至 `pid-cad/main`；因仍缺 `RES-06`（SPPID 真机验收环境）与 `RES-15`（外部平台送测回执），本单保持打开 |
| `ISSUE-L0-6` | [#109](https://github.com/happyrust/pid-cad/issues/109) | `CLOSED` / `done-local` | 提交 `9b5faf294`，读数见 `readings.md` §1 |
| `ISSUE-L0-2` | [#107](https://github.com/happyrust/pid-cad/issues/107) | `CLOSED` / `done-local` | 提交 `538ec0112`，`corpus_index.py` 1,115 文件索引校验通过，见 `readings.md` §2 |
| `ISSUE-L4-0` | [#111](https://github.com/happyrust/pid-cad/issues/111) | `CLOSED` / `done-local` | 提交 `6fd58799c`：`pid-publish-spec.json` + `pid_publish_check.rs` + `xml_spec_check.py`，220 份真实样本零违规，见 `readings.md` §3 |
| `ISSUE-L0-8` | [#118](https://github.com/happyrust/pid-cad/issues/118) | `CLOSED` / `done-local` | 提交 `79aa6ed5b`：对照 `pid-parse @ a85fa10` 完成 Q1–Q13 核实，见 `03-parse-answers.md` 与 `readings.md` §4 |
| `ISSUE-L1-1` | [#112](https://github.com/happyrust/pid-cad/issues/112) | `CLOSED`（已在基线完成） | `RD-7/11/8/14/9/13` + `ACC-1` 已在 `main`（`dd96a50f7..51b654a87`）完成 |
| 备份包新界面（关联） | [#115](https://github.com/happyrust/pid-cad/issues/115) | `CLOSED`（已在基线完成） | 检查点 C `UI-1..UI-9` + 审核加固 `6377fe233` 已在 `main` 完成 |
| `ISSUE-L0-4` | [#108](https://github.com/happyrust/pid-cad/issues/108) | `CLOSED` / `done-local` | 提交 `52fbf5130`：落地三款纯标准库度量脚本，`pytest` 176/176 过，94 套 XML/PDF 自检零差异，见 `readings.md` §5 |
| `ISSUE-L1-3` | [#113](https://github.com/happyrust/pid-cad/issues/113) | `CLOSED` / `done-local` | 提交 `11c8c784b`：落地 `src/io/pid_sym_missing.rs`，53 图与 94 图全量扫描无缓存缺失均为 `0`，见 `readings.md` §6 |
| `ISSUE-L1-6` | [#114](https://github.com/happyrust/pid-cad/issues/114) | `CLOSED` / `done-local` | 提交 `336b7b362`：落地 `src/io/pid_sym_census.rs` + `sym-census.ps1`，`plant644` 与 `full618` 全量零失败，见 `readings.md` §7 |
| `ISSUE-L0-9` | [#119](https://github.com/happyrust/pid-cad/issues/119) | `CLOSED` / `done-local` | 提交 `9ac724b12`：落地 `src/io/pid_variant_map.rs` + `assets/pid-class-map.json`（237 种类变体，零客户数据），见 `readings.md` §8 |
| `ISSUE-L0-3` | [#120](https://github.com/happyrust/pid-cad/issues/120) | `CLOSED` / `done-local` | 提交 `d3fc99080`：落地 `corpus_correspondence.py`，94 套三件套齐全，剔除 4 份空 DXF 锁定 90 张有效分母，见 `readings.md` §9 |
| `ISSUE-L0-7` | [#121](https://github.com/happyrust/pid-cad/issues/121) | `CLOSED` / `done-local` | 提交 `849133af1`：落盘 `04-external-platform-protocol.md`，固化代理标准、三轮减法变体与回执模板，见 `readings.md` §10 |
| `ISSUE-L0-5` / `L3-0` | [#122](https://github.com/happyrust/pid-cad/issues/122) | `CLOSED` / `done-local`（检查点 A） | 提交 `833eb92e9`：落地 `legend_baseline.py`，90 张有效 DXF 实跑基线与 Top 15 块名缺口已出，见 `readings.md` §11 |
| `ISSUE-L4-1..3` | [#123](https://github.com/happyrust/pid-cad/issues/123) | `CLOSED` / `done-local` | 提交 `b49ed5274`：落地 `src/io/pid_publish/` 自有模型导出底座，1,881 对象单图回环双端严格校验零违规，见 `readings.md` §12 |
| `ISSUE-L3-1` | [#124](https://github.com/happyrust/pid-cad/issues/124) | `CLOSED` / `done-local` | 提交 `1bb06191e`：落地 `assets/pid-sppid-legend-map.json` + `src/io/pid_convert/class_map.rs`，90 张 DXF `15,852 / 15,852`（100%）映射，见 `readings.md` §13 |
| `ISSUE-L3-2 / L3-7` | [#125](https://github.com/happyrust/pid-cad/issues/125) | `CLOSED` / `done-local` | 提交 `76d734140`：落地 `src/io/pid_convert/recognize.rs`；90 张 DXF 召回 `97.79%`、精确 `99.89%`、位号一致率 `89.55%`、三档置信度守恒，见 `readings.md` §14 |
| `ISSUE-L4-4 / L4-5` | [#126](https://github.com/happyrust/pid-cad/issues/126) | `CLOSED` / `done-local` | 提交 `1afee04eb`：落地 `src/io/pid_publish/{names,relations}.rs`，公称直径 `100%`、仪表 `99.48%`、设备 `99.14%`，管网拓扑合成零违规，见 `readings.md` §15 |
| `ISSUE-L4-6 / L4-7` | [#127](https://github.com/happyrust/pid-cad/issues/127) | `CLOSED` / `done-local`（L4 全线收官） | 提交 `477b08b61`：落地 `src/io/pid_convert/export.rs`、`examples/pid_convert.rs`、`assets/pid-xml-diff-allowlist.json` 与 `convert_check.py`；90 图整批转换 `180` 份 XML 零违规、白名单外零未解释差异，见 `readings.md` §16 |
| `ISSUE-L5-1 / L5-3` | [#128](https://github.com/happyrust/pid-cad/issues/128) | `CLOSED` / `done-local` | 提交 `c851fa214`：落地 `src/io/pid_write/{mod,surface,seed,verify}.rs`，10 份空白模板种子流级零差异往返 + 第 2 节 `_SPID` 同步，见 `readings.md` §17 |
| `ISSUE-L5-4 / L5-5` | [#129](https://github.com/happyrust/pid-cad/issues/129) | `CLOSED` / `done-local` | 提交 `4e115a2f8`：落地 `src/io/pid_write/{oid,records,index}.rs`，五族记录编码 + Q9 五步索引同步自检全过，见 `readings.md` §18 |
| `ISSUE-L5-6 / L5-8 / L5-9 / L6-1` | [#130](https://github.com/happyrust/pid-cad/issues/130) | `CLOSED` / `done-local` | 提交 `53ea94d76`：扩展 `src/io/pid_publish/uid.rs`、`src/io/pid_convert/export.rs` 与 `examples/pid_convert.rs`；90 图双产物 `42,861/42,861` 100% 对齐、全过 `a/b` 级验证，见 `readings.md` §19 |
| `ISSUE-L1-2 / L1-4 / L1-5` | [#131](https://github.com/happyrust/pid-cad/issues/131) | `CLOSED` / `done-local`（L1 全线收官） | 提交 `e2f43b91c`：落地 `examples/pid_l1_bench.rs` 与 `scripts/sppid/{batch_l1_eval,test_batch_l1_eval}.py`；94 图零故障打开与出图（release 打开中位数 `536.5 ms`、`Flattened=0`、覆盖率均值 `0.995949`、`69` 张达 `1.000`），见 `readings.md` §20 |
| `ISSUE-L3-5 / L3-6` | [#132](https://github.com/happyrust/pid-cad/issues/132) | `CLOSED` / `done-local` | 提交 `c2b0c35f2`：扩展 `src/io/pid_convert/{mod,recognize,export}.rs` 与 `src/io/pid_publish/relations.rs`；90 图管口挂接升至 `629/779`（含设备图 `89.86%`），标题栏图号 `82/90`、图名精确率 `97.96%`，`unexplained_diffs=0`，见 `readings.md` §21 |
| `ISSUE-L3-3 / L3-4 / L3-8` | [#133](https://github.com/happyrust/pid-cad/issues/133) | `CLOSED` / `done-local`（L3 全线收官） | 提交 `dd5a498d8`：扩展 `src/io/pid_convert/{mod,recognize,export}.rs` 并落地 `scripts/sppid/regression_gate.py`；90 图 `PIDPipingPort` 跃升至 `11,420`、管端连通 `48,243`、断头 100% 守恒、跨图连接符互逆配对 `38` 对，`unexplained_diffs=0`，见 `readings.md` §22 |
| `ISSUE-L2-1 / L2-5 / L2-6 / L2-7 / L6-2` | [#134](https://github.com/happyrust/pid-cad/issues/134) | `CLOSED` / `done-local`（引擎全链路） | 提交 `ac6527ca1`：落地 `src/io/pid_convert/promote.rs`（零冲突）；真实生产图升格 `115` 符号 + `50` 管段、编辑并存回 `.pid` `166/166` 100% 对齐过 `a/b` 验证，见 `readings.md` §24 |
| `ISSUE-LX-8 / LX-9 / L6-3` | [#135](https://github.com/happyrust/pid-cad/issues/135) | `CLOSED` / `done-local`（首轮送测就绪） | 提交 `3ba5c3c2e`：落地 `scripts/sppid/build_submission_round1.py` 与 `05-phase1-acceptance-report.md`；生成 `round-01-20261121` 6 槽 17 文件（`precheck_passed=true`），见 `readings.md` §23 |
| `ISSUE-L2-1 M4 / L2-2..L2-4 / L3-7` | [#136](https://github.com/happyrust/pid-cad/issues/136) | `CLOSED` / `done-local`（交互面板与校核全线收官） | 提交 `13635d1f1`：扩展 `src/app/commands/pidprops.rs` 与 `src/io/pid_convert/{recognize,promote,mod}.rs`；实现属性面板双分组、DWG 图面标注联动及 `PIDPROMOTE` / `PIDREVIEW` / `PIDSAVEPID`，真实生产图应用内闭环 `165/165` 对齐过 `a/b` 验证，见 `readings.md` §25 |
| `ISSUE-LX-6..LX-9 / L4-2` | [#137](https://github.com/happyrust/pid-cad/issues/137) | `CLOSED` / `done-local`（三关编排器与兜底可观测性收官） | 提交 `1b1495c37`：落地 `precheck_and_receipt.py`、`VariantResolutionSummary` + `--class-map` 热替换（90 图 `exact=15,910`、`fallback=0`）与 `06-lx-compliance-and-codelist-audit.md`，见 `readings.md` §26 |
| `ISSUE-L3-1..L3-4 / L4-5 / L6-1`（原生存量图多模态融合） | [#138](https://github.com/happyrust/pid-cad/issues/138) | `CLOSED` / `done-local`（两套原生存量标准闭环） | 提交 `b152958c1`：扩展 `pid-sppid-legend-map.json`、`pid_convert/{class_map,recognize,export}.rs` 与 `pid_publish/names.rs`；12 张原生 AutoCAD 存量图（`L01..L12`）精确变体映射由 `0` 升至 `1,619`（`fallback=0`），`12/12` 双产物 `3,454/3,454` `GraphicOID` 对齐过 `a/b` 验证且 90 图 `baseline-90.tsv` 零回归，见 `readings.md` §27 |
| `ISSUE-L2-1..L2-7 / L3-7 / L6-2`（原生存量图交互升格存回闭环） | [#139](https://github.com/happyrust/pid-cad/issues/139) | `CLOSED` / `done-local`（12 图应用内闭环） | 提交 `5c8fdbe65`：扩展 `pid_write/{oid,index}.rs`、`pid_convert/{recognize,promote,mod}.rs` 与 `pidprops.rs`；`L01..L12` 全部 `12/12` 张原生存量图在应用内跑通 `PIDPROMOTE → PIDREVIEW → PIDSAVEPID`（`1,619/1,619` 符号保真、`3,044/3,044` `GraphicOID` 对齐全过 `a/b` 验证），见 `readings.md` §28 |
| `ISSUE-LX-8 / LX-9 / L6-1 / L6-3`（五槽转换试点送测包与二进制 `.dwg` 直转） | [#140](https://github.com/happyrust/pid-cad/issues/140) | `CLOSED` / `done-local`（双包送测就绪） | 提交 `6e0037a59`：落地 `build_submission_converted.py`、扩展 `precheck_and_receipt.py` 与 `save_cad_file_as_binary_dwg`；核实二进制 `AC1032` `.dwg` 直转与 `.dxf` 100% 相等，构建 `round-01b-converted-20261121`（5 槽 15 文件，`precheck_passed=true`），见 `readings.md` §29 |
| `ISSUE-L4-6 / L5-8 / L6-1`（应用内标准转换命令 `PIDCONVERT` 闭环） | [#141](https://github.com/happyrust/pid-cad/issues/141) | `CLOSED` / `done-local`（应用内直转与批处理闭环） | 提交 `b6ade3c73`：扩展 `pid_convert/{export,mod}.rs` 与 `pidprops.rs`；补齐应用内 `PIDCONVERT`（单图与 `BATCH` 混合 `.dxf`/`.dwg`、`CLASSMAP`、`VERIFY`、`SUMMARY`），真实 SPPID 图单图 `302/302` 与 4 类真实图纸 `BATCH` `879/879` `GraphicOID` 对齐全过 `StrictVendor` 与 `a/b` 验证，见 `readings.md` §30 |
| `ISSUE-L2-2 / L2-6 / L2-7 / L6-2`（真实 `.pid` 原图应用内升格编辑存回闭环） | [#142](https://github.com/happyrust/pid-cad/issues/142) | `CLOSED` / `done-local`（真实 `.pid` 交互闭环） | 提交 `39f6bd939`：扩展 `pid_convert/{promote,export,mod}.rs` 与 `pidprops.rs`；修复真实 `.pid` 多笔画按 `oid` 归并、精确变体映射、成员笔画面板点选、`LwPolyline` 管段保真与 `PIDCONVERT` 已校核模型优先导出，3 张真实 `.pid` 原图（`633/633` 精确变体、`fallback=0`、`897/897` `GraphicOID` 对齐）全过 `StrictVendor` 与 `a/b` 验证，见 `readings.md` §31 |
| `ISSUE-LX-8 / LX-9 / L6-2 / L6-3`（六槽全原型转换与编辑存回试点送测包 `CONV-01..06`） | [#143](https://github.com/happyrust/pid-cad/issues/143) | `CLOSED` / `done-local`（六槽 18 文件送测就绪） | 提交 `2098e5ff8`：扩展 `build_submission_converted.py`（新增 `06-pid-inapp-edit-save` / `CONV-06`）与 `precheck_and_receipt.py`（`C1..C6` 收敛 + 双形态回执兼容）；重建 `round-01b-converted-20261121`（6 槽 18 文件，`manifest_sha256=bb39b67f93d8c64d...`，`precheck_passed=true`），见 `readings.md` §32 |
| `ISSUE-LX-2 / LX-4 / LX-9 / L6-3`（第二轮二分包 `V2-01..04`、运行器脚手架与 `LX-4` `E1..E3` 探针闭环） | [#144](https://github.com/happyrust/pid-cad/issues/144) | `CLOSED` / `done-local`（三套送测/探针包全备齐） | 提交 `f3b2c556a`：扩展 `pid_write/{verify,mod}.rs`、新增 `examples/pid_round2_probes.rs`、`build_submission_round2.py` 与纯 ASCII `sppid_runner_template.ps1`；预构建 `round-02-bisect-20261121`（5 槽 15 文件，`precheck_passed=true`）与 `lx4-sppid-probes-20261121`（`E1..E3` 3 槽 9 文件）并接入 `B1..B4` / `E1..E3` 回执收敛，见 `readings.md` §33 |
| `ISSUE-L3-6 / RES-11 / V1-03`（外置设备表/线表多格式属性回填与 `.PPT` 温压自动路由） | [#145](https://github.com/happyrust/pid-cad/issues/145) | `CLOSED` / `done-local`（外置工程表全入口闭环） | 提交 `d3de3b0cd`：落地 `src/io/pid_convert/external_props.rs`、扩展 CLI `--external-props` 与应用内 `PIDCONVERT` / `PIDSAVEPID` `PROPS`；支持 `.xlsx/.xlsm/.xls/.csv/.tsv/.json` 与 `<conn_uid>.PPT` 温压自动路由，真实生产图 + 双工作表 `.xlsx` 注入 `153` 项属性、更新 `59` 个 `.PPT` 且保持 `StrictVendor` 零违规与 `baseline-90.tsv` 零回归，见 `readings.md` §34 |
| `ISSUE-L2-6 / L2-7 / L6-2`（无伴随 XML 纯裸 `.pid` 放置边界归并与 `VENDOR_REF` + `BACKUP_ORACLE` 8 图全批闭环） | [#146](https://github.com/happyrust/pid-cad/issues/146) | `CLOSED` / `done-local`（纯裸 `.pid` 与全集参考 `.pid` 全闭环） | 提交 `f7ad35999`：扩展 `src/io/pid_convert/promote.rs` 与 `src/app/commands/pidprops.rs`；打通无伴随 `_Data.xml` 纯裸 `.pid` 放置边界归并、忽略过滤、邻近位号/线号配对与逆向拓扑重建，全部 `5/5` 张 `VENDOR_REF` 参考 `.pid`（`V01..V05`）+ `3/3` 张 `BACKUP_ORACLE` 纯裸 `.pid`（`B01..B03`）共 8 图（`929/929` 精确变体、`fallback=0`、`2,732/2,732` `GraphicOID` 对齐）全过 `StrictVendor` 与 `a/b` 验证，见 `readings.md` §35 |
| `ISSUE-LX-8 / LX-9 / L3-6 / L2-6 / L6-3`（八槽全原型转换试点送测包 `CONV-01..08` 与跨槽诊断收敛） | [#147](https://github.com/happyrust/pid-cad/issues/147) | `CLOSED` / `done-local`（八槽 24 文件全形态送测就绪） | 提交 `2672a54d6`：扩展 `build_submission_converted.py`（新增 `07-sppid-dxf-external-props` / `CONV-07` 与 `08-bare-pid-inapp-rebuild` / `CONV-08`）及 `precheck_and_receipt.py`（`C1..C8` 收敛 + 跨槽对比 `diagnostic_hints`）；重建 `round-01b-converted-20261121`（8 槽 24 文件，`manifest_sha256=325551c26454b781...`，`precheck_passed=true`，`2,242/2,242` `GraphicOID` 对齐），见 `readings.md` §36 |
| `ISSUE-LX-8 / LX-9 / L6-3`（四套实物包一键密码学哈希与脱敏零泄漏总审计 CLI `audit-packages`） | [#148](https://github.com/happyrust/pid-cad/issues/148) | `CLOSED` / `done-local`（22 槽 65 文件总审计通过） | 提交 `0fbe04710`：扩展 `precheck_and_receipt.py` 新增 `audit-packages`；对 `submissions/` 全部 4 套实物包（22 槽 65 文件 `16,186,606` B）完成规范化 `manifest_sha256`、逐文件字节/哈希、路径零泄漏与 Gate 1 XML 规格独立复验，产出 `delivery-readiness-summary.json`（`audit_passed=true`），见 `readings.md` §37 |
| `ISSUE-L3-4 / L2-2 / L6-2`（应用内多标签页跨图页间连接符互逆校核与一键跳转命令 `PIDOPC`） | [#149](https://github.com/happyrust/pid-cad/issues/149) | `CLOSED` / `done-local`（多标签页跨图跳转闭环） | 提交 `0fdad0d35`：新增 `src/io/pid_convert/opc.rs` 并扩展 `pidprops.rs` 注册 `PIDOPC`（`SUMMARY/ALL/PAIRED/UNPAIRED/JUMP/EXPORT`）；4 张真实双标准成对图纸同开识别 `43` 个连接符、锁定 `8` 对互逆连接符并跑通正反向 `PIDOPC JUMP` 跨标签页跳转与相机聚焦，见 `readings.md` §38 |
| `ISSUE-L3-6 / L4-6 / L6-1 / L6-2`（应用内设备/仪表/管线清册提取导出命令 `PIDBOM` 与同构 `PROPS` 往返闭环） | [#150](https://github.com/happyrust/pid-cad/issues/150) | `CLOSED` / `done-local`（同构清册提取与回填闭环） | 提交 `f0c7199f0`：新增 `src/io/pid_convert/bom.rs`、应用内 `PIDBOM`（单图与 `ALLTABS`）及 CLI `--export-schedule`；导出 14 列 UTF-8 BOM `.csv/.tsv/.json` 同构清册，真实双源图纸提取 `122` 条清册、补填 `25` 条管线温压后经 `PIDCONVERT ... PROPS ... VERIFY` 更新 `59` 个 `.PPT`、注入 `103` 项属性并全过 `StrictVendor` 与 `302/302` `GraphicOID` 对齐，见 `readings.md` §39 |
| `ISSUE-L3-3 / L3-5 / L3-7 / L6-2`（应用内交付前五维设计规则一键体检与逐项巡检命令 `PIDDRC`） | [#151](https://github.com/happyrust/pid-cad/issues/151) | `CLOSED` / `done-local`（五维规则体检与视口巡检闭环） | 提交 `7ac42d319`：新增 `src/io/pid_convert/drc.rs` 并扩展 `pidprops.rs` 注册 `PIDDRC`（`SUMMARY/ERRORS/DEADENDS/ORPHANNOZZLES/UNTAGGED/NEXT/EXPORT`）；真实双源工程图与消重/人工确认修复归零全过，见 `readings.md` §40 |
| `ISSUE-L2-2 / L3-2 / L3-3 / L6-2`（应用内跨标签页按位号/线号智能检索与整条管线全段定位命令 `PIDFIND`） | [#152](https://github.com/happyrust/pid-cad/issues/152) | `CLOSED` / `done-local`（跨标签页位号与整条管线检索闭环） | 提交 `c12f5e348`：新增 `src/io/pid_convert/find.rs` 并扩展 `pidprops.rs` 注册 `PIDFIND`（支持 `ALLTABS`、英制/公制管线号双向匹配与连通管段 BFS 全段聚拢高亮）；3 张真实异构工程图纸跨标签页秒级跳转与聚焦全过，见 `readings.md` §41 |
| `ISSUE-L3-3 / L3-4 / L2-2 / L6-2`（应用内跨符号/跨标签页工艺流路拓扑连通追踪与最短寻径命令 `PIDTRACE`） | [#153](https://github.com/happyrust/pid-cad/issues/153) | `CLOSED` / `done-local`（跨图流路连通追踪与寻径闭环） | 提交 `ea4d276ea`：新增 `src/io/pid_convert/trace.rs` 并扩展 `pidprops.rs` 注册 `PIDTRACE`（支持单起点连通子网隔离审查、双位号跨图互逆 `OPC` 最短流路寻径与 `EXPORT`）；4 张真实双标准成对图纸跨标签页实测全过，见 `readings.md` §42 |
| `ISSUE-L3-8 / L2-2 / L3-6 / L6-2`（应用内新旧版次图纸语义级差异比对、分类巡检与变更清册命令 `PIDDIFF` 及 CLI `--diff-with`） | [#154](https://github.com/happyrust/pid-cad/issues/154) | `CLOSED` / `done-local`（版次语义差异比对与变更单闭环） | 提交 `f1c34a0d5`：新增 `src/io/pid_convert/diff.rs`、应用内 `PIDDIFF` 与 CLI `--diff-with` / `--diff-out`；真实双源图纸纯排版微移零误报与模拟升版校审全过，见 `readings.md` §43 |
| `ISSUE-L3-3 / L3-4 / L2-2 / L6-2`（应用内设备检修能量隔离边界 LOTO 关断阀清单与无阀直连预警命令 `PIDISOLATE`） | [#155](https://github.com/happyrust/pid-cad/issues/155) | `CLOSED` / `done-local`（跨图能量隔离边界与挂牌单闭环） | 提交 `38b905764`：新增 `src/io/pid_convert/isolate.rs` 并扩展 `pidprops.rs` 注册 `PIDISOLATE`（`SUMMARY/VALVES/ENVELOPE/HAZARDS/ALL/NEXT/EXPORT`）；4 张真实双标准成对图纸跨标签页隔离审查全过，见 `readings.md` §44 |
| `ISSUE-L3-2 / L3-6 / L2-2 / L6-2`（应用内 ISA-5.1 自控仪表回路跨标签页聚合、信号链校核与回路索引表命令 `PIDLOOP` 及 CLI `--export-loops`） | [#156](https://github.com/happyrust/pid-cad/issues/156) | `CLOSED` / `done-local`（自控仪表回路与索引表闭环） | 提交 `0df907b00`：新增 `src/io/pid_convert/loops.rs`、应用内 `PIDLOOP` 与 CLI `--export-loops`；4 张真实双标准成对图纸聚合 `177` 台仪表共 `45` 个回路全过，见 `readings.md` §45 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内管道等级分界、异径变径器与跨图 OPC 规格一致性校核命令 `PIDSPEC`） | [#157](https://github.com/happyrust/pid-cad/issues/157) | `CLOSED` / `done-local`（配管规格与管径对账闭环） | 提交 `10647f8ba`：新增 `src/io/pid_convert/spec_check.rs` 并扩展 `pidprops.rs` 注册 `PIDSPEC`（`SUMMARY/ALL/REDUCERS/SPECBREAKS/OPCMISMATCH/NEXT/EXPORT`）；4 张真实成对图纸扫描 `672` 段带线号管段全过，见 `readings.md` §46 |
| `ISSUE-L6-1 / L6-2 / L6-3 / L3-7 / L4-6`（应用内多标签页/整批一键数字化交付成套打包命令 `PIDPACKAGE` 及 CLI `--export-package`） | [#158](https://github.com/happyrust/pid-cad/issues/158) | `CLOSED` / `done-local`（一站式数字化交付成套打包闭环） | 提交 `2e9e8604d`：新增 `src/io/pid_convert/package.rs`、应用内 `PIDPACKAGE` 与 CLI `--export-package` / `--strict-gate`；4 张真实成对图纸产出 `26` 文件 `4,109,985` B 全过 SHA-256 自检，见 `readings.md` §47 |
| `ISSUE-L2-3 / L2-4 / L3-6 / L6-2`（应用内模块化多系列复制批量智能位号/线号重编号与单步可撤销命令 `PIDRENUM`） | [#159](https://github.com/happyrust/pid-cad/issues/159) | `CLOSED` / `done-local`（多系列复制批量智能重编号闭环） | 提交 `522066c87`：新增 `src/io/pid_convert/renumber.rs` 并扩展 `pidprops.rs` 注册 `PIDRENUM`（`DRYRUN/SELECTED/ALLTABS/FORCE/EXPORT`）；真实双源图纸重编号 `68 + 36` 个符号全过 `StrictVendor` 与单步 `UNDO` 回退，见 `readings.md` §48 |
| `ISSUE-L3-3 / L3-4 / L3-5 / L3-6 / L6-2`（应用内自动 HAZOP 审查节点划界、保护层聚合与底稿命令 `PIDHAZOP` 及 CLI `--export-hazop`） | [#160](https://github.com/happyrust/pid-cad/issues/160) | `CLOSED` / `done-local`（自动 HAZOP 节点与保护层底稿闭环） | 提交 `4d759eca2`：新增 `src/io/pid_convert/hazop.rs`、应用内 `PIDHAZOP`（`SUMMARY/ALL/UNPROTECTED/PROTECTED/NODE/NEXT/EXPORT`）及 CLI `--export-hazop`；4 张真实成对图纸划定 `22` 个节点、关联 `147` 台保护仪表全过，见 `readings.md` §49 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内公用工程介质分类汇总与装置界区外接接口条件表命令 `PIDUTILITY` 及 CLI `--export-utilities`） | [#161](https://github.com/happyrust/pid-cad/issues/161) | `CLOSED` / `done-local`（公用工程统计与界区接口闭环） | 提交 `2b7b92b81`：新增 `src/io/pid_convert/utility.rs`、应用内 `PIDUTILITY`（`SUMMARY/ALL/UTILITIES/BATTERYLIMIT/SERVICE/NEXT/EXPORT`）及 CLI `--export-utilities`；4 张真实成对图纸识别 `7` 类介质与 `27` 个界区外接接口全过，见 `readings.md` §50 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内阀门专业材料统计表 Valve MTO、规格自动继承与缺规格巡检命令 `PIDVALVE` 及 CLI `--export-valves`） | [#162](https://github.com/happyrust/pid-cad/issues/162) | `CLOSED` / `done-local`（阀门规格继承与采购料表闭环） | 提交 `ed334c4ea`：新增 `src/io/pid_convert/valve_mto.rs`、应用内 `PIDVALVE`（`SUMMARY/ALL/MANUAL/ACTUATED/RELIEF/UNRESOLVED/TYPE/NEXT/EXPORT`）及 CLI `--export-valves`；4 张真实成对图纸提取 `210` 台阀门（自动继承规格 `210` 台）全过，见 `readings.md` §51 |
| `ISSUE-L6-1 / L6-2 / L6-3 / L3-6 / L4-6`（升级一站式数字化交付打包命令 `PIDPACKAGE` 全专业五维清册/审计集成与密码学门禁闭环） | [#163](https://github.com/happyrust/pid-cad/issues/163) | `CLOSED` / `done-local`（五维全清册 32 文件移交包闭环） | 提交 `962a34c5c`：升级 `src/io/pid_convert/package.rs`（`schema_version = 2`）集成 `03_valve_mto`、`04_utility_and_battery_limits` 与 `05_hazop_worksheet`；4 张真实成对图纸产出 `32` 文件 `4,266,407` B 全过 SHA-256 自检，见 `readings.md` §52 |
| `ISSUE-L3-5 / L3-6 / L2-2 / L6-2`（应用内设备管口条件表提取、接管规格自动继承与备用/孤立管口巡检命令 `PIDNOZZLE` 及 CLI `--export-nozzles`） | [#164](https://github.com/happyrust/pid-cad/issues/164) | `CLOSED` / `done-local`（显隐式设备管口条件表闭环） | 提交 `0f503a30a`：新增 `src/io/pid_convert/nozzle.rs`、应用内 `PIDNOZZLE`（`SUMMARY/ALL/CONNECTED/SPARE/ORPHAN/EQUIPMENT/NEXT/EXPORT`）及 CLI `--export-nozzles`；4 张真实成对图纸提取 `136` 个管口（已接管 `136` 个）全过，见 `readings.md` §53 |
| `ISSUE-L3-6 / L4-6 / L6-1 / L6-2`（应用内多图纸总目录与标题栏元数据对账、缺号/重号校核及跨图跳转命令 `PIDINDEX` 与 CLI `--export-index`） | [#165](https://github.com/happyrust/pid-cad/issues/165) | `CLOSED` / `done-local`（多图纸标题栏总目录闭环） | 提交 `0abc0f41e`：新增 `src/io/pid_convert/drawing_index.rs`、应用内 `PIDINDEX`（`SUMMARY/ALL/ISSUES/JUMP/NEXT/EXPORT`）及 CLI `--export-index`；4 张真实成对图纸统计 `22` 台设备 / `210` 台阀门与 `JUMP` 跳转全过，见 `readings.md` §54 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内管道特殊件与异径管件清册、大小头双管径提取及巡检命令 `PIDSPECIALTY` 与 CLI `--export-specialties`） | [#166](https://github.com/happyrust/pid-cad/issues/166) | `CLOSED` / `done-local`（管道特殊件与大小头双管径清册闭环） | 提交 `64bb06648`：新增 `src/io/pid_convert/specialty.rs`、应用内 `PIDSPECIALTY`（`SUMMARY/ALL/SPECIALTIES/REDUCERS/FITTINGS/TYPE/NEXT/EXPORT`）及 CLI `--export-specialties`；4 张真实成对图纸提取 `49` 件非阀组件（自动继承规格 `49` 件）全过，见 `readings.md` §55 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内管线一览表 Master Line List、跨图 `From → To` 起止端追踪与巡检命令 `PIDLINELIST` 及 CLI `--export-lines`） | [#167](https://github.com/happyrust/pid-cad/issues/167) | `CLOSED` / `done-local`（跨图管线命名表与起止端追踪闭环） | 提交 `af5aedf9d`：新增 `src/io/pid_convert/line_list.rs`、应用内 `PIDLINELIST`（`SUMMARY/ALL/UNTERMINATED/SERVICE/LINE/NEXT/EXPORT`）及 CLI `--export-lines`；4 张真实成对图纸提取 `48` 条管线（双端闭环 `48` 条）全过，见 `readings.md` §56 |
| `ISSUE-L6-1 / L6-2 / L6-3 / L3-6 / L4-6`（升级一站式数字化移交总打包命令 `PIDPACKAGE v3` 八表三审 40 文件全套 EPC 交付与密码学门禁闭环） | [#168](https://github.com/happyrust/pid-cad/issues/168) | `CLOSED` / `done-local`（八表三审 40 文件 EPC 移交包闭环） | 提交 `daf6dcbe8`：升级 `src/io/pid_convert/{package,nozzle,line_list}.rs`（`schema_version = 3`）齐备 `00..07` 八大清册与三项校审底稿；4 张真实成对图纸一次产出 `40` 文件 `4,382,335` B 全过 SHA-256 自检，见 `readings.md` §57 |
| `ISSUE-L3-5 / L3-6 / L2-2 / L6-2`（应用内核心静/动/换热设备数据一览表 Master Equipment Schedule、跨图重号校核与巡检命令 `PIDEQUIP` 及 CLI `--export-equipment`） | [#169](https://github.com/happyrust/pid-cad/issues/169) | `CLOSED` / `done-local`（核心设备数据一览表闭环） | 提交 `083905fb6`：新增 `src/io/pid_convert/equipment.rs`、应用内 `PIDEQUIP`（`SUMMARY/ALL/VESSELS/ROTATING/EXCHANGERS/TANKS/UNTAGGED/DUPLICATES/TAG/NEXT/EXPORT`）及 CLI `--export-equipment`；4 张真实成对图纸提取 `22` 台设备（关联管口 `136` 个）全过，见 `readings.md` §58 |
| `ISSUE-L3-2 / L3-3 / L3-6 / L6-2`（应用内超压泄放保护装置清册 API 520/521、泄放去向与铅封开 CSO/LO 合规校核及巡检命令 `PIDRELIEF` 与 CLI `--export-relief`） | [#170](https://github.com/happyrust/pid-cad/issues/170) | `CLOSED` / `done-local`（超压泄放保护清册与 CSO 合规闭环） | 提交 `53ad02bce`：新增 `src/io/pid_convert/relief.rs`、应用内 `PIDRELIEF`（`SUMMARY/ALL/VIOLATIONS/FLARE/ATMOSPHERE/TAG/NEXT/EXPORT`）及 CLI `--export-relief`；真实双标准生产图组提取 `16` 台泄放保护装置全过，见 `readings.md` §59 |
| `ISSUE-L6-1 / L6-2 / L6-3 / L3-6 / L4-6`（升级一站式数字化移交总打包命令 `PIDPACKAGE v4` 十表三审 44 文件全套 EPC 交付与 `API 520` 安全红线门禁闭环） | [#171](https://github.com/happyrust/pid-cad/issues/171) | `CLOSED` / `done-local`（十表三审 44 文件 EPC 移交包闭环） | 提交 `f1dd519fb`：升级 `src/io/pid_convert/package.rs`（`schema_version = 4`）齐备 `00..09` 十套清册与 `CSO` 安全准入门禁；4 张真实成对图纸一次产出 `44` 文件 `4,408,764` B 全过 SHA-256 自检，见 `readings.md` §60 |
| `ISSUE-L3-2 / L3-6 / L6-2`（应用内 SIS/ESD 安全联锁因果矩阵 IEC 61511 提取、执行链完整性校核与巡检命令 `PIDCAUSE` 及 CLI `--export-cause-effect`） | [#172](https://github.com/happyrust/pid-cad/issues/172) | `CLOSED` / `done-local`（安全联锁因果矩阵闭环） | 提交 `013d01da8`：新增 `src/io/pid_convert/cause_effect.rs`、应用内 `PIDCAUSE`（`SUMMARY/ALL/COMPLETE/INCOMPLETE/TAG/NEXT/EXPORT`）及 CLI `--export-cause-effect`；4 张真实成对图纸提取 `18` 条安全联锁（完整闭环 `18` 条）全过，见 `readings.md` §61 |
| `ISSUE-L3-2 / L3-6 / L6-2`（应用内自控仪表索引与 DCS/SIS 硬件 I/O 点数统计清册、20% 裕量核算与巡检命令 `PIDIO` 及 CLI `--export-io`） | [#173](https://github.com/happyrust/pid-cad/issues/173) | `CLOSED` / `done-local`（仪表索引与 DCS/SIS I/O 点数核算闭环） | 提交 `0d2ac68a4`：新增 `src/io/pid_convert/io_list.rs`、应用内 `PIDIO`（`SUMMARY/ALL/DCS/SIS/LOCAL/UNCONNECTED/CHANNEL/TAG/NEXT/EXPORT`）及 CLI `--export-io`；4 张真实成对图纸索引 `177` 台仪表/执行元件（净硬点 `95` 点）全过，见 `readings.md` §62 |
| `ISSUE-L6-1 / L6-2 / L6-3 / L3-6 / L4-6`（升级一站式数字化移交总打包命令 `PIDPACKAGE v5` 十一表四审 48 文件全套 EPC 交付与 `IEC 61511` 安全联锁门禁闭环） | [#174](https://github.com/happyrust/pid-cad/issues/174) | `CLOSED` / `done-local`（十一表四审 48 文件 EPC 移交包闭环） | 提交 `f3f867945`：升级 `src/io/pid_convert/package.rs`（`schema_version = 5`）齐备 `00..10` 十一套清册、四项校审安全底稿与 SIS 残缺阻断门禁；4 张真实成对图纸一次产出 `48` 文件 `4,528,922` B 全过 SHA-256 自检，见 `readings.md` §63 |
| `ISSUE-L3-3 / L3-4 / L3-6 / L6-2`（应用内改扩建碰头接点与装置界区交接清册 Tie-In Schedule、正隔离分级与巡检命令 `PIDTIEIN` 及 CLI `--export-tieins`） | [#175](https://github.com/happyrust/pid-cad/issues/175) | `CLOSED` / `done-local`（碰头接点与正隔离分级闭环） | 提交 `d1df0e35c`：新增 `src/io/pid_convert/tie_in.rs`、应用内 `PIDTIEIN`（`SUMMARY/ALL/READY/SINGLE/HAZARDS/SERVICE/TAG/NEXT/EXPORT`）及 CLI `--export-tieins`；4 张真实成对图纸提取 `27` 个交接点（带阀/盲板隔离 `19` 个）全过，见 `readings.md` §64 |
| `ISSUE-L3-3 / L3-6 / L6-2`（应用内绝热与伴热管线分级统计清册 SH/T 3022、厚度拆解与材料汇总及巡检命令 `PIDINSUL` 与 CLI `--export-insulation`） | [#176](https://github.com/happyrust/pid-cad/issues/176) | `CLOSED` / `done-local`（已合入 `main`） | 提交 `71d0d24d6`：新增 `src/io/pid_convert/insulation.rs`、应用内 `PIDINSUL`（`SUMMARY/ALL/TRACED/HOT/COLD/PERSONAL/ANOMALIES/CODE/NEXT/EXPORT`）及 CLI `--export-insulation`；4 张真实成对图纸提取 `29` 条绝热/伴热管线全过，见 `readings.md` §65 |
| `.sym` 预览（关联） | [#116](https://github.com/happyrust/pid-cad/issues/116) | `CLOSED` / `done-local`（已合入 `main`） | 合并提交 `32ac241dd`（2026-11-23 推送 `pid-cad/main`）：`pid-symbol-on-main` 已完整合入，支持备份面板单击 `.sym` 缩略图、双击只读标签页及搜索框查找参考数据 |
| 分级表可观测性（关联） | [#117](https://github.com/happyrust/pid-cad/issues/117) | `CLOSED`（第 1 步与第 2 步均已闭环） | 2026-11-23 提交 `7a43bf4bf` + `pid-parse @ 7cb03e48a` 完成备份包导出侧三项缺口计数恒定展示（含全零）；阶段一导出侧已落地 `VariantResolutionSummary` 与 `--class-map` 热替换；第 2 步全包实查归档于 `06-lx-compliance-and-codelist-audit.md` |
