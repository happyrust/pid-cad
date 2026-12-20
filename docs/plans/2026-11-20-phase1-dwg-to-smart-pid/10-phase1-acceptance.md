# 阶段一长期验收计划 · 从原图到工程接收

**执行中，未结项。** 由 [#106](https://github.com/happyrust/pid-cad/issues/106) 跟踪阶段一，[#195](https://github.com/happyrust/pid-cad/issues/195) 汇总进度。以现有 Issue 为主，跟踪本会话遗留问题。先核验图纸识别和导出，再验依赖它们的编辑和交付。每条线都保留本机复验材料，合格项可以单独扩测。

## 本轮起点与决策

| 范围 | 已有证据 | 不足以验收的部分 |
|---|---|---|
| 分幅 | 4 份输入共 104 幅，工艺候选 93 幅，另 11 幅单列。CLI 与桌面控件回放的清单、坐标和选中副本一致 | 预检拦截 34 幅，另 59 幅默认配置下的 295 件一致。项目符号配置的 465 件只算转换结果 |
| 图号 | 排除重复图号的 4 幅后两批各 89 幅，图号均正确，37 幅有版次。821 个页间端，194 个双向引用端，2 对同管号候选 | 缺流向和完整版本依据，已核连通 0。不能按文件名确认 |
| 首图 | 原图清单 89 项，历史裁决 57 符合、9 错识或不完整、12 漏识、11 待核。普通和审定分别检查 | 新增的 4 处管口是几何候选。7 项正式信号仍为 0。原有判定不能移签到新版本 |
| 版本 | 分幅转换器 278c5a7725ad，后续首图转换器 a116789880ff，均有本地修改 | 两组只作历史对照。合并验收要从统一源码清单重新构建，重新核验所有输出 |

## 先做什么，如何验收

| 顺序 | 责任与 Issue | 必须满足的可检验条件 |
|---|---|---|
| 1 | 集成与测试 [#201](https://github.com/happyrust/pid-cad/issues/201)、[#230](https://github.com/happyrust/pid-cad/issues/230)、[#231](https://github.com/happyrust/pid-cad/issues/231)、[#258](https://github.com/happyrust/pid-cad/issues/258) | 锁定源码、依赖、工具链、模板、字体、符号、映射与输入摘要。六项检查通过，8 个浏览器场景均实际执行，设计令牌同步。新告警逐项对照。浏览器与产品实窗各自留证 |
| 2 | 识别与预检 [#257](https://github.com/happyrust/pid-cad/issues/257)、[#250](https://github.com/happyrust/pid-cad/issues/250)、[#253](https://github.com/happyrust/pid-cad/issues/253) | 逐一核对 34 幅全部重号。按对象身份、源图元、位号归属区分同对象重复显示、误识、真实重号和证据不足。真冲突与待核持续阻断。每个修复要在原图重跑并验证相邻对象未被合并。预检通过数加排除数始终为 93，每幅名单唯一，排除项无残件 |
| 3 | 分幅与导出 [#240](https://github.com/happyrust/pid-cad/issues/240)、[#249](https://github.com/happyrust/pid-cad/issues/249)、[#250](https://github.com/happyrust/pid-cad/issues/250)、[#246](https://github.com/happyrust/pid-cad/issues/246)、[#247](https://github.com/happyrust/pid-cad/issues/247)、[#248](https://github.com/happyrust/pid-cad/issues/248) | 对齐 104 幅边界、共用、跨界、外参和异常文字。复测嵌套、重号、换版、取消、旧文件、容量恰好够与差一个。F04 61 框在耗时转换前提示分幅，逐幅重试不污染邻图。9 字图例中 4 个缺字须有核准字符或字体映射并实际出图。双命名、反序、同号多版及冷开后保持唯一候选身份，逐对核准方向、版次或排除依据 |
| 4 | 工艺与转换 [#241](https://github.com/happyrust/pid-cad/issues/241)、[#242](https://github.com/happyrust/pid-cad/issues/242)、[#243](https://github.com/happyrust/pid-cad/issues/243)、[#244](https://github.com/happyrust/pid-cad/issues/244)、[#251](https://github.com/happyrust/pid-cad/issues/251) | 12 阀 24 端逐端分为已接、合法开放、错接、漏接、待核。重点查现有 7 个记录端及 17 个无关系端、跨线球阀 DN100/DN150 侧、10 条重点管段、9 个管号、4 处管嘴和入口疑点。独立核对宿主、法兰、变径、三通和根部阀。6 处直出、5 处重导的网络分支分别核查实物依据。图集 8 项冲突先复核第 7 项 |
| 5 | 自控 [#245](https://github.com/happyrust/pid-cad/issues/245) | 7 项逐条列原图、逻辑端口、宿主、端序、回路和方向来源。参照 6 个分接与端点分列，拒绝跨域、孤立、重复及错向。零输出不通过。只有独立核实的关系可写出并在重开后复现 |
| 6 | 图面与实窗 [#252](https://github.com/happyrust/pid-cad/issues/252)、[#253](https://github.com/happyrust/pid-cad/issues/253)、[#254](https://github.com/happyrust/pid-cad/issues/254)、[#255](https://github.com/happyrust/pid-cad/issues/255)、[#256](https://github.com/happyrust/pid-cad/issues/256) | 复查 10 项跨格式差异、独立 PID 对象身份、类型、标注归属、切断阀位号、8 个视区、默认图形后端及空白画布。Windows 实窗走导入、分幅、选择、编辑、预检、导出、重开。取消重启、切图、同名、换版和写盘失败均有正反例。无窗口控件回放单列 |
| 7 | 交付与回退 [#183](https://github.com/happyrust/pid-cad/issues/183)、[#184](https://github.com/happyrust/pid-cad/issues/184)、[#192](https://github.com/happyrust/pid-cad/issues/192)、[#231](https://github.com/happyrust/pid-cad/issues/231) | 使用获准隔离项目完成原版打开、编辑、保存重开，另取 SPF 发布及目标接收回执。版本、文件、对象和关系逐一匹配，复跑回退。缺环境或授权记阻塞，不得把本地 XML 校验算成外部签收 |

图例映射 [#233](https://github.com/happyrust/pid-cad/issues/233)、[#239](https://github.com/happyrust/pid-cad/issues/239)、默认元件库 [#194](https://github.com/happyrust/pid-cad/issues/194)、[#208](https://github.com/happyrust/pid-cad/issues/208) 和图纸样式 [#232](https://github.com/happyrust/pid-cad/issues/232) 按原任务并行。相关规则变化触发受影响样本及首图回归。已关的首图基准与历史交付不重复建单。

## 每次运行与失败处理

1. 仅用非系统盘。每个独立命令检查临时路径、目录联接、可用空间和实际输出，记录提交、未提交文件摘要、程序版本、资源摘要、输入模式及退出码。并行工作树的结果分开记。原图、原始回执和路径只留本机。
2. 开始前锁定清单。原始 DWG 和原始 DXF 分开，派生 DXF 标明来源。首图普通、显式审定各双格式两轮共 40 件，升格重导另验。独立核验五件（PID、Data、Meta、PDF、Coverage）、图模绑定、双方端序、对象身份及同尺度像素。默认与项目符号资源分别对账，不能混用。
3. 先保存反例失败记录，再做单项修复和对应实图回归。检查对应门禁，重跑受影响批次，最终用同一候选连续两轮验证。失败保留日志，换独立输出目录，查明原因再试。缺文件、零用例、超时、只跑部分或版本变动均不能算通过。客观阻塞写明所缺输入、责任方、复验命令，继续其他独立项。
4. 每次结果变化回填相关 Issue，写明候选、样本分母、通过与失败、忽略与待核、回退依据、下一动作，回读核对。脱敏发布。修复后仍须保留历史失败和新增反例。只有该单所有必验条件满足且证据可重放才可结项，父单需核完所有子单。计划批注与工程签核分开。

## 首轮执行与接续

- [x] [#258 浏览器回归](https://github.com/happyrust/pid-cad/issues/258#issuecomment-7862945606) 已用本机测试浏览器复验并关闭。未修改系统浏览器，产品 Windows 实窗按 #253 单列。
- [x] [#257 取证](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7862944503) 对 93 幅做两轮清点，34 幅有冲突。145 组、306 个对象、161 次超额分别统计。[自动复跑脚本](../../../scripts/verify-phase1-tags.ps1) 的参数和退出码见[读数账本](readings.md)。
- [x] #257 同位圆实图复核已纠正 19 组重描。默认资源下 60 幅通过、33 幅阻断，双入口 300 件逐字节一致。见[当轮台账](readings.md)。
- [x] [#264 受阻图对照](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7868810015) 两幅图双格式双轮，未改号和非目标变动均为 0，单改号仅目标 1 处，原重号仍拒绝保存。
- [x] [#257 同版双轮](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7869951785) 重复升格后两种格式各 93 幅均无新增对象。默认与指定项目资源各两轮，同配置桌面控件与 CLI 每轮 300 件逐字节一致，33 幅拦截且零残件。详见[读数账本](readings.md)。
- [x] 对 126 组按来源和文字归属逐组核验，保留 7 组共标、7 组借用气泡、112 组独立来源。各项处置均为待核拦截，未用诊断副本补足通过数。
- [x] #257 散线阀门升格和选区批量改号双轮复核。54 幅完成阀门改号与重导，6 幅缺带位号阀门前提。双格式四份受阻对照的撤销和重做通过。详见[本轮台账](readings.md)。
- [x] [#257 工程复核表](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7872536809) 已绑定完整 93 幅范围，126 组中置顶 #264 受阻的 9 组。四份回执生成同表，7 项反例均拒绝，待核仍拦截。
- [x] [#230 候选来源复核](https://github.com/happyrust/pid-cad/issues/230#issuecomment-7874321338) 已核对 34 个第一父链提交和两轮测试名单，126 个默认忽略用例中 8 个有独立运行记录。
- [x] [#230 依赖核对工具](https://github.com/happyrust/pid-cad/issues/230#issuecomment-7875937014) 已核对默认 610 个输入，SPPID 两轮各 383 项通过。下次构建前后使用同一份清单，见[读数账本](readings.md)。
- [x] [合并后双轮复验及截图](../../evidence/2026-12-20-phase1-106/README.md) 已在 d5bc1ecde 验证默认路径依赖构建前后一致、两套符号库各 300 件对账及重号拦截。每配置每轮 CLI 回读 11,317 条绑定。
- [x] [#231 同版回执核对](https://github.com/happyrust/pid-cad/issues/231#issuecomment-7880783887) 已核对四组图集输出和两轮日志中 14 个保护场景，12 个回执反例全部拒绝。工程与外部验收仍单列。
- [ ] 后续跨工作线组合交付仍须按所选版本固定依赖、复验同版实窗和工程验收。
- [ ] 由项目工艺和仪控核准 126 组的实体身份、位号唯一性范围及必要改号，随后重跑正式名单和同版实窗。
- [ ] [#264 管路](https://github.com/happyrust/pid-cad/issues/264)、[#265 跨格式](https://github.com/happyrust/pid-cad/issues/265)、[#266 信号](https://github.com/happyrust/pid-cad/issues/266) 分别支撑 #251、#252、#245。核对候选和对应清单后再计入整体验收。

本机每两小时检查一次。任务正在运行时避免重启同一批次。仅在代码、工艺依据、授权环境或可复查结果变化时触发相应复验。全部结项后停止。只剩需要外部授权或专业裁决的事项时，列出负责人、缺失依据和复验条件并暂停。

## 统一检查清单

| 检查 | 通过口径 |
|---|---|
| Rust 库与双 Clippy | `cargo test --offline --locked --lib`、`cargo clippy --offline --locked --lib`、`cargo clippy --offline --locked --lib --profile test`。无失败，忽略逐项登记，新增警告按同工具链未改版本对照 |
| 格式与架构 | `scripts/fmt-newhunks.ps1` 对每个受影响 Rust 文件新增偏差为 0。运行 `python scripts/arch_check.py report` 并与基线比较，33 对、183 文件仅是旧读数，未分层 pid 另查 |
| SPPID、平台与实窗 | `python -m pytest scripts/sppid`、`python -m pytest scripts/pid-platform`、`python scripts/pid-platform/gen_pid_tokens.py --check`。必验用例不得跳过，实窗按 #253 留截图、回执和同版核验 |
| 桌面发布 | 只有获准发布时使用 `scripts/build-autopid.ps1` 更新唯一出口并核验 version.txt。未经指示不推送、发布、提交外部送测或改写原图 |

[阶段一台账](plan.md) · [实测记录](readings.md) · [工程关系专项](09-phase1-connection-and-sheet-recovery.md)
