# AutoPID 软件安装与原厂互操作指引

**软件安装已结项。** 2026-12-24 在开发宿主机上用自建 C 与 C# 样例验证了两条命令行路径。原生模块优先用 [Ghidra](https://github.com/NationalSecurityAgency/ghidra/releases/tag/Ghidra_12.2_build) 和 PyGhidra，托管组件用 [ILSpy](https://github.com/icsharpcode/ILSpy/releases/tag/v11.3) 与 [ILSpyCmd](https://www.nuget.org/packages/ilspycmd/11.3.0.10298)。这些本地工具无需 Hex-Rays 账号。IDA Pro 未安装，ida-bridge 仅完成本机服务启停测试。

## 使用与验证

本机安装目录为主工作树下的 `.local-tools/interop/`。并行工作树复用主工作树的入口。仓库只记录用法，克隆不会带上软件、配置、许可证或分析样本。

| 用途 | 本机入口 | 已验证范围 |
| --- | --- | --- |
| 原生程序 | `Ghidra-Headless.cmd`、`Ghidra-Python.cmd` | Ghidra 12.2 配项目专用 Java 25，PyGhidra 3.2.0 配 JPype 1.7.1。无界面导入后重开项目，正确还原自建函数的乘法和加法 |
| .NET 程序 | `ILSpy-CLI.cmd` | ILSpyCmd 11.3.0.10298 正确还原自建类的方法，复用本机 .NET 环境 |
| 图形界面 | `Ghidra.cmd`、`ILSpy.cmd` | 已核入口与程序文件。未做图形界面交互验收 |

样例输入前后摘要一致。未使用厂商程序或客户图纸进行本次安装测试。后续分析由相应专项在授权范围内开展，按 [#195 工具指引](https://github.com/happyrust/pid-cad/issues/195#issuecomment-8022802197) 回填。历史任务中的「IDA 互操作」说明问题和验法，工具按目标类型选择。软件安装完成不改变阶段一调度和验收状态。

以下案例按 [阶段一集成版 097216f3e](https://github.com/happyrust/pid-cad/commit/097216f3eccf8660815d623423a0c8bbe7666618) 和截至 2026-12-24 的记录整理。各读数仅适用于对应候选。

## 工作站和虚拟机各做什么

| 环境 | 用途 |
| --- | --- |
| 开发宿主机或获准的独立分析环境 | 先确认许可、目标类型、版本和副本使用范围。使用本地入口，按需启动。只在另有授权的 IDA 环境使用对应桥接。 |
| SPPID 验收虚拟机 | 用远程桌面操作原厂系统，保留既有配置。依 [#185](https://github.com/happyrust/pid-cad/issues/185) 核实受控条件后，采集正常件、原样重存和只改一项的对照，用于试开、编辑、保存和冷开。发布及接收沿用 [#192](https://github.com/happyrust/pid-cad/issues/192)。 |

远程桌面只提供操作入口。无须在验收机安装分析器、开放桥接端口或启用写共享。如果文件不能离开现场，使用边界内获准的独立分析环境。分析只提炼可验证的互操作行为。厂商程序、反编译文本、分析库、专有图形和客户数据留在获准范围内。

## 新单与接手记录

新建相关任务时，写明哪个操作出现了差异、先用什么证据排查、何时查原生行为、如何独立复验。回填沿用原单，公开只写脱敏结果。

> 原厂互操作｜采用、已有证据足够、不适用或待核｜版本和样本代号｜预期和实测｜采用的规则｜独立验证与反例｜下一项待核

以 [#269](https://github.com/happyrust/pid-cad/issues/269) 为例，先用一对异常件与同族正常件判断选页、原点和点号。若同版对照仍有歧义，查原厂读取行为。用未参与推断的偏心件分别测试旋转、镜像和反向画管，记录各端坐标、编号、宿主与口径。按 [#275](https://github.com/happyrust/pid-cad/issues/275) 做接管、编辑、撤销和冷开，按 [#278](https://github.com/happyrust/pid-cad/issues/278) 做转换映射和再次导出。

[#279 整库验收](https://github.com/happyrust/pid-cad/issues/279) 分别核对 296 项实图与 431 项标准补样。727 项按用途记录能否查找、绘制、放置、接管和导出，另 1 项空占位排除。各维度写明适用范围和未验原因。只有满足原单全部条件才认定首库完整。

## 哪些任务值得投入

| 任务 | 先用什么查 | 原生分析能增加什么证据 |
| --- | --- | --- |
| DWG、DXF 转智能图 | 对照原图、图例和位号规则，按实体与两端位置查断口、跨线、误挂和重号。见 [#264 集成记录](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/handoff/issue-264/integration-20261223.md) | **低**。原生软件的读写规则无法决定一条原图线究竟接到哪台设备。 |
| 写出原生 `.pid` | 用 olefile 或 7-Zip 看复合文档流，用 pid-parse 检查对象、记录及索引，用 pid-plot 和图面局部对照检查渲染。最终在获准的 SPPID 工程中试开、编辑、保存、退出重开。见 [读写清单](03-parse-answers.md)、[#186](https://github.com/happyrust/pid-cad/issues/186) 和 [#188](https://github.com/happyrust/pid-cad/issues/188) | **高，有条件**。自家程序能读而原厂拒收或丢图时，查原生读取器对记录类型、显示标志、对象归属和索引的要求。 |
| SPF 发布的 `_Data.xml` 和 `_Meta.xml` | 先核实际使用的 [Schema 与 Map](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/handoff/issue-189/file-mode.md)、工程库、同版原厂输出和 [严格差异](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/handoff/issue-191/README.md)。托管 .NET 组件优先用 ILSpy 查证。 | **中，有条件**。若差异仅能追到原生发布组件，再核对空属性输出、单位格式、关系建模和版本行为。见 [#191](https://github.com/happyrust/pid-cad/issues/191)。 |
| 绘图和编辑 | 用现有编辑器做插阀断管、三通分支、撤销、保存、冷开、再导出，逐侧验证关系。见 [#259](https://github.com/happyrust/pid-cad/issues/259#issuecomment-7885189846) | **日常低，兼容性问题高**。如果自研编辑器改错管段，直接查本项目源码。如果同一份图在原厂重开后端口变化，再查持久化规则和工程库同步。 |
| 元件映射与校核 | 结合 [图例映射](https://github.com/happyrust/pid-cad/issues/233#issuecomment-7863815305)、项目目录、属性字典、规则、源符号和实例，核对类别、规格、方向和接管。 | **文件字段较高，工程裁决低**。可帮助查明视图、原点与端口记录如何关联。阀型选定、同号许可和工艺流向还要回到工程证据。见 [元件库验收](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/evidence/2026-12-19-issue-267/README.md)。 |

## 现有案例说明了什么

- **IDA 和桥接工具已经为 XML 导出提供过规则。** 配套解析器使用 IDA 9.2 和 ida-bridge 调查 EFAdapter，留下[端口和关系标识](https://github.com/happyrust/pid-parse/blob/b89a1ee862a4607422168d1a860b5a79b64d5147/docs/analysis/n2a-port-relation-filter.md)、[名称、公称直径、码表与 Meta](https://github.com/happyrust/pid-parse/blob/b89a1ee862a4607422168d1a860b5a79b64d5147/docs/analysis/n2a-name-diameter-codelist-meta.md)两份分析。[第 7 节实跑记录](https://github.com/happyrust/pid-parse/blob/b89a1ee862a4607422168d1a860b5a79b64d5147/docs/plans/2026-10-11-publish-native-evidence-via-ida-bridge.md)中，历史样本的 878 项公称直径格式核对无误。五图导出复核中，工艺点 341/341、分支点 199/199 与参考吻合。此前假定的管线命名模板则在 172 项上全部不符。
- **知道关系如何编码，还得知道两端是谁。** 同一份[实跑记录的 N4-4](https://github.com/happyrust/pid-parse/blob/b89a1ee862a4607422168d1a860b5a79b64d5147/docs/plans/2026-10-11-publish-native-evidence-via-ida-bridge.md)明确写明，当时五图的端点对无法同时解析出两端的图纸对象标识，因此那组连通关系没有输出。这是当时从原生 PID 单独取数的限制，不能外推到当前从 DWG 建模的流程。重查前先按 [#189 组件清单](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/handoff/issue-189/README.md) 核对现场版本和实际使用的映射，再查工程库中的对象和关系。
- **原生格式曾经卡住显示。** [#187](https://github.com/happyrust/pid-cad/issues/187) 记录过 160 条文字全部不可见。对照 56 张原生图及反编译资料后，团队确认文字记录的一个字段表示尾块类型，另有显示标志错误。集成版已在[文字写出器](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/src/io/pid_write/records.rs#L214)中写入尾块类型，并有[对应回归用例](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/src/io/pid_write/records.rs#L447)。原厂受管验证仍须单独进行。另一次 [Line2 调查](../2026-10-10-the-line2-hairline-draws-half-an-inch-low.md) 中，IDA 排除了错误的原点假设，最终靠重新标定参考图消除了表观偏移。
- **XML 一致也可能画错。** [#231](https://github.com/happyrust/pid-cad/issues/231#issuecomment-7994776253) 在集成版对照了默认资源和指定项目库。[#183](https://github.com/happyrust/pid-cad/issues/183#issuecomment-7996112943) 本地候选从根记录流恢复指定项目库的符号图形，每批 28 幅内的 30 处已知占位降至 0，修复前后 744 份 XML 均未变化。图形与位号文字接触仍需复核。默认资源、共同候选和原厂受管验收仍需分开验证。
- **当前有更直接的放行障碍。** [#257](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7984918326) 的常规队列共 91 幅，59 幅通过预检、32 幅因 125 组重号被拦截，另 1 幅单列。[#264](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7984916276) 关注的 10 条流程共 20 侧，12 侧缺端接记录。缺记录本身不能说明实际断管。[#281](https://github.com/happyrust/pid-cad/issues/281#issuecomment-8021247773) 的跨版复核另发现 15 幅文档身份与原同号异图冲突。先查图框前身、源对象和工程归属。
- **关系身份要和连接内容分开查。** [#191 历史对照](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/handoff/issue-191/README.md) 中，94 对历史件的 5,395 项挂接按管段定位后，成员与附加属性差异为 0，关系 UID 全部不同。不能据此认定漏接 5,395 次，也不能忽略标识差异。先用同一受管图做首次发布、原样重发与升版，比较哪些标识该复用、哪些会变化。这组历史件与当前 92 幅正向转换分列。

## 后续工作归属

1. 优先把指定项目库修复纳入同一候选，按 [#230](https://github.com/happyrust/pid-cad/issues/230)、[#231](https://github.com/happyrust/pid-cad/issues/231) 复查实际放置、文字遮挡、默认资源和双入口。同步按 [#257](https://github.com/happyrust/pid-cad/issues/257) 先核两图 10 组重号，按 [#264](https://github.com/happyrust/pid-cad/issues/264) 逐端核查，按 [#281](https://github.com/happyrust/pid-cad/issues/281) 追溯换版身份。[#185](https://github.com/happyrust/pid-cad/issues/185#issuecomment-7990219792) 的站点隔离、恢复和受管登记条件独立推进。
2. 用 [#269](https://github.com/happyrust/pid-cad/issues/269#issuecomment-7868250632) 的 6 项疑点作小试。按 [元件库记录](https://github.com/happyrust/pid-cad/blob/097216f3eccf8660815d623423a0c8bbe7666618/docs/evidence/2026-12-19-issue-267/README.md)，其中 5 项缺原点证据、1 项声明与记录不符。选 1 个异常件和 1 个已知正常的同族件，核对版本、视图、原点、旋转、镜像和端点。现有解析与原厂样本能解释就直接补回归。仍有歧义时，在授权范围内只查相应原生读写逻辑，用未参与推断的样本验证。
3. 记录两种方法各自耗时、解决的独立疑点和误判数。以新规则能预测留出样本、回归用例先失败再通过、原厂复验一致为采用依据。只有反复查询成为主要耗时时，再试桥接，比较同一任务的总耗时、可复现性和维护成本。工具分析无法代替原厂受管试开、SPF 发布与 [实际接收](https://github.com/happyrust/pid-cad/issues/192)。

## IDA 历史调查与可选方案

[主仓的 10 月调查](../2026-10-10-the-line2-hairline-draws-half-an-inch-low.md)使用 IDA Pro 9.2 批处理。当时无界面入口遇到 Windows 缺少 fcntl 的问题，界面插件曾报 NameError。[配套解析器的另一轮调查](https://github.com/happyrust/pid-parse/blob/b89a1ee862a4607422168d1a860b5a79b64d5147/docs/plans/2026-10-11-publish-native-evidence-via-ida-bridge.md)记载 10 月 11 日已用 ida-bridge 建立 5 个分析库，最初缺少 EFAdapter。10 月 12 日已取得该组件并用 IDA 9.2 做了专项分析。两次记录的环境和版本不能直接套用到今天。

## IDA 与自动化接口

| 工具与一手来源 | 可核实的能力 | 对项目的含义 |
| --- | --- | --- |
| [IDA 反汇编器](https://docs.hex-rays.com/core/disassembler/overview) | 检查程序指令和代码引用 | 可为某项格式差异提出解释。程序中的引用关系和图纸上的管线连接关系是两种不同的数据。 |
| [Hex-Rays 反编译器](https://docs.hex-rays.com/core/decompiler/overview) | 生成伪代码。[官方故障说明](https://docs.hex-rays.com/core/decompiler/failures)列出反编译失败的情形。 | 伪代码只能作为推断依据，不能直接当作厂商格式规范。 |
| [IDAPython SDK](https://docs.hex-rays.com/developer/idapython)与[API 参考](https://python.docs.hex-rays.com/) | 可用脚本遍历函数、查询交叉引用并调用反编译器 | IDA 自带脚本接口。重复查询无需绑定某个第三方桥。 |

## 同名命令的来源

- [cellebrite-labs/ida-bridge](https://github.com/cellebrite-labs/ida-bridge/blob/c957ed4205ea91613aecdfa456d4141a6343b86c/README.md) 支持通过界面插件或无界面的 idalib 对 IDA 分析数据库执行 IDAPython 和 SQL 查询。该版 README 要求 IDA Pro 9.4 及以上、Python 3.12 及以上。
- [TsingShui/ida-agent-bridge](https://github.com/TsingShui/ida-agent-bridge/blob/016b928f2ca180efeab96363e746f110de98b39a/README.md) 也提供 `ida-bridge` 命令，以无界面服务提供文本查询，可导出函数索引和伪代码。该版 README 要求 IDA Pro 9.1 及以上、Python 3.13 及以上和 uv。

[Hex-Rays 官方 IDA MCP](https://docs.hex-rays.com/add-ons/mcp)也是独立产品。本机备用的桥是 cellebrite-labs/ida-bridge 0.7.1。桥接服务能启动只说明进程可以运行，尚未验证与 IDA Pro 的连接。

如需复用旧版 IDA 的分析，先核对许可、工具版本和适用范围。只用获授权的隔离副本做互操作分析。桥接工具若支持执行脚本，应限制对分析环境和数据的访问，遵守[项目保密约定](06-lx-compliance-and-codelist-audit.md)。
