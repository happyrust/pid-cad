# #189 · 工厂注册和本地文件发布验收

**两轮离线复核通过。恢复后的工厂注册待查，原厂首发和重发 0/2，#189 保持 OPEN。** 本记录补充[版本清单](README.md)与[阶段一复验读数](../../plans/2026-11-20-phase1-dwg-to-smart-pid/readings.md#b1-189-20261221)，保留 E1–E4、#184 和 #192 的验收条件。

操作者确认曾在本机绘图并备份，在获准的另一环境还原工程，最初注册时连接 SPF，随后在 Publish 中选择文件夹并取得 XML。操作与文件模式相符。当前没有当时的网络记录，不能据此认定发布全程无网络请求或本地还原后仍然有效。

## 备份实测

依据 [#281 的交接](https://github.com/happyrust/pid-cad/issues/281#issuecomment-7910181205)核对 SQ3 的 SavePlant XML 和传统 EXP 两包。工程、工厂的身份键对应。未连接 Oracle，未执行导入或恢复。下表中的“空串”和“NULL”保留了两种格式的不同表达。

| 检查对象 | SavePlant XML | 传统 EXP | 结论 |
| --- | --- | --- | --- |
| SPFURL、SPFPlantName、SPFPLANTSignature、SPFPIDSignature、SPFELSignature | 五项均为空串 | 五项均为 NULL | 无可用的站点、工厂与 P&ID 注册值。电气签名只作观察 |
| SPFMapFile | 空串 | 指向 SPEMDataMap.xml | 工程管理映射的位置不能证明 P&ID 已注册 |
| Framework Resource Path | 有值 | 相同 | 网络共享引用，未解析或访问原位置，恢复后须核实实际资源 |
| 项目 SP_EFUID 和应用 SP_LastEFRetrievalTime | 均为空 | 均为空 | 仅作辅助观察，不据此推断过去未注册或未发布 |
| 工程管理映射 | 与采集件同内容 | 与左列同内容 | SPEMDataMap.xml 的 SchemaVersion 为 `07.02.00` |
| P&ID 工具映射 | 命中 #184 的工程锁定值 | 与左列同内容 | SPPIDDataMap.xml 的 SoftwareVersion 为 `10.00.36.0023`，SchemaVersion 为 `07.01.00.00` |

每包有工厂设置 14、应用选项 66、项目 1、应用项目 1，共 82 条。四张表逐键对应。仅在比较设置缺值时把空串和 NULL 归为一类。工厂设置只有 `SPFMapFile`、`LastBackup` 两处不同，应用选项无差异。这些资料没有解释注册项为空的原因，备份时间也不能充当同批恢复证明。

## 原厂资料与判断

- **注册对象**　SQ5 的 SPEM 帮助中，Register Command 说明集成注册以工厂数据库为单位，涵盖工厂的项目和当时已关联的应用。新增项目不自动意味着重新注册。SmartPlant Tab 说明已注册工厂才显示此页签，还须单独核实 P&ID 应用签名。加载向导中“保留对象标识”只涉及对象身份。
- **安装条件**　SQ4 的 COM、.NET 引导程序均声明 `VersionNT64 >= v6.0`，4 个 MSI 产品版均为 `10.00.31.0023`，均设 `ALLUSERS=1`。这说明介质有 64 位系统条件和整机安装范围。无法据此断定故障由权限造成、两套都必须安装或版本兼容。注册还要求匹配的 Schema Component、SmartPlant Client、相应站点权限和兼容的工具定义。
- **实际映射**　SPPID 帮助的 Tool Schema Location 说明适配器从 Options Manager 的 SmartPlant Resource Path 读取 SPPIDDataMap.xml。SPEM 注册向导中的 SPEMDataMap.xml 用于工程管理。只有包内文件还不能证明运行时加载位置。
- **文件模式**　SQ4 两份操作说明均将注册与文件发布分开，`EFCommonUIFileMode=1` 表示文件模式。说明指出若该模式妨碍注册，需先退出文件模式，由授权管理员按流程处理。Framework Client V3.6.1 文档描述文件模式下 Connect 初始化适配器而不连接 SPF。Common UI 的 Publish Documents as Files 仍要求活动工厂已注册。旧接口说明和历史操作均不能替代当前 SPPID 实测。文件模式不保证工程数据库及资源目录可以离线使用。

## 后续验收顺序

由 [#183](https://github.com/happyrust/pid-cad/issues/183) 和 [#185](https://github.com/happyrust/pid-cad/issues/185#issuecomment-7908936663) 的现场负责人操作本地测试来宾。B1 只核对离线材料和授权留存的证据。不得尝试填入签名、沿用历史地址、重复注册已有工厂或连接原站点。

| 步骤 | 通过所需证据 | 本轮状态 |
| --- | --- | --- |
| 环境与隔离 | 确认独立测试工厂、独立 Oracle 副本和运行目标，排除生产写入。完成来宾、文件和数据库同批恢复演练以及 N0/N1 原生正例 | 已列图并核对监听。所查图纸为 Active，标题栏修订号和版本号显示为空，实际版次待核。恢复及原生正例未验 |
| 只读核验注册 | 在 SPEM 的 Plant Structure Properties 观察 SmartPlant 页签。核实工厂、站点、P&ID 关联和四字符应用签名。仅记录有无及匹配结论 | 还原后实际状态待查。无页签、签名缺失或站点不明均停止，交管理员核对独立测试站点 |
| 客户端、定义与资源 | 同一工程下核实运行版本、实际加载的组件、映射及 XML 或 CMF、码表与单位来源。若只用 CMF，另核组件对应关系 | [A 线的只读实测](https://github.com/happyrust/pid-cad/issues/185#issuecomment-7912562896)确认 Drawing Manager 为 2014 R1 HF14（7.1.0.353）。独立编辑器、发布组件和启用配置仍待核 |
| 本地发布准备 | 现场批准后核对系统、账户及重新启动的 Drawing Manager 实际文件模式，确认 File Mode 标识、Publish to File 窗口、隔离目录和缓存，排除向外部 SPF 写入 | 宿主机不能代签。A 线记录为 NOT_AVAILABLE |
| 原厂首发与重发 | 同批同版、同一受管图，两个全新目录、两个不同运行号及原生日志，输入输出身份与摘要完整，差异有解释，复原后核对成功 | 0/2，均未执行 |
| 同版确认与接收 | E1–E4 运行配置与甲方同版证据由 #184 独立复核。正式发布、升版及实收仍按原单核验 | 未通过 |

### 怎样判断一次真实发布

1. **先冻结**。记录输入 PID、图号与版次、受管对象身份、工程批次及有效配置。若已有发布历史，注明本轮首次试验，不能宣称从未发布。遇到外部认证、目标不明或常规服务器发布窗口即停。
2. **保留原始输出**。发布前确认空目录，发布后逐轮留存 PID、`_Data.xml`、`_Meta.xml` 和附属文件，记录实际操作。重发可能读取上次 Data 并产生移动或删除记录，同一目录可能覆盖旧 XML。不得清空历史状态来制造首次发布。
3. **交叉核对**。按 [#184 记录要求](../issue-184/owner-candidate.md)分别校验 Data 与 Meta 的格式、文档链、关联、工具标记、版本和输入身份。自动回执须有真实日志和独立绑定的输入输出摘要。按 [#195 的位号交付优先级](https://github.com/happyrust/pid-cad/issues/195)，由 #184 先核有位号对象、后缀、工程类别、属性和图形归属，保留缺失、重复、错挂和影响升版的身份差异。重用旧日志、缺件、复制历史成果、未解释差异均阻塞。手工观察、自动回执与甲方实收分别登记。

### 工具交接

本机回合 `B1-189-20261221121203Z` 的 `A185-readonly.zip` 仅含 `Inspect-Local.ps1`、`READ-FIRST.md` 和 `observations.csv`。23 项初始均为待核或未执行。供 A 线通过批准渠道审查，未传入来宾。脚本只读可见进程、安装登记、文件模式变量和指定本地文件的头部及摘要，正常采集返回 2，不能签收注册、有效模式或发布。现场数据及摘要仅在授权环境核对。
