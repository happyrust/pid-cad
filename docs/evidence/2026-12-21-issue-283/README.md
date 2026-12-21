# #283 回执、图模绑定与源图保护复验

2026-12-21 · E283-1220B · Windows x64 MSVC · **OPEN**

本次沿用 `codex/export-e-283` 的 `1683bf70f`，包含该提交的首轮保护。专项基线为 `1ea58e991`。交接对象是包含本文的本地提交。未推送，未向外部平台送测。

**结论**　受控双入口实测通过。自主整批每轮 60 套实际文件重新核对，60/60 通过。原生对照仍有未解释差异，#230 尚未锁定包含本提交的共同候选，#231 尚未在该版本独立重放。保持开放。

## 1. 验收范围与复验结果

原始输入取自 PIDREF-01 的 SQ1 同源 DWG 和二进制 DXF、SQ2 的 4 份原始 DWG。另取 SQ1、SQ2 原生三件套作独立核对。原始目录只读，换版、删除和写盘故障只作用于本轮新建副本。转换采用固定的空白模板包和默认符号资源，未将原生对照件当作种子或识别答案。原始文件、私有清单、文件摘要、窗口截图及逐项日志留在本机。SQ3 与 SQ5 版次沿用 #282 的独立结论，SQ4 配置由 #184 核实，本轮未进入现场。

| 验证 | 每轮结果，两轮相同 |
| --- | --- |
| 首图正例 | DWG、DXF 各跑 CLI 两次、桌面控件亮暗主题各一次。每路 75 条表示，图形、模型和表示标识全部一致。同格式每组 6 对比较，每对 5 件逐字节相同。 |
| CLI 与桌面控件 | 2 种格式 × 2 个入口 × 5 个场景，共 20/20。未变成功，暂存后同长度换版、删除、晚到同名冲突、写盘失败全部拒绝。 |
| Windows 实窗 | 隔离桌面启动 AutoPID 调试窗口，应用内调用 `PIDCONVERT BATCH`。2 种格式 × 5 个场景，10/10。正例回执 5 件，四类失败回执 0 件。实窗命令与 S01/S03/S05 控件回放分开记录。 |
| 整批预检 | 4 份 DWG 共 104 幅，筛出 93 幅工艺图。11 幅其他类型按筛选条件排除。独立清单核对 126 组重号、142 个多余实例，33 幅拦截，重号清单退出 3 表示待工程裁决。 |
| 整批交付 | 60 幅通过预检的图纸在每个入口各生成 300 件，PID、Data、Meta、PDF、Coverage 逐件核对。CLI 与桌面之间、两轮之间均无字节差异。33 幅受阻图均未写出任何交付件。60 次 XML 严格检查、60 次出图检查，回读 11,317/11,317 条绑定。 |
| 既有 CLI 边界 | `verify_pid_cli_boundaries.py` 20/20，含同名、旧件、别名、错误输入、混合批次与辅助输出。 |

双轮共 40 个 CLI 与桌面控件场景，另有 20 个实窗场景。失败时同时验证旧件字节、零新交付件、无暂存目录和本轮失败状态。命令诊断及失败汇总另存。正例只计实际交付文件。不得把允许交付的 60 幅外推为全部 93 幅通过。

## 2. 回执与反例

- 首轮交接记录为 14 项中 11 项先失败。本轮增加清单身份、历史包和包审计反例，修复前 24 败、87 过，修复后 111 过。另补原生发布证据反例，硬链接自比先失败，修复后定向合计 116 过。模拟发布、缺 PID、错版、旧证据、日志复用和缺 Meta 均不授予交付就绪。
- `evaluate-receipt` 与 `audit-packages` 共用清单摘要、包类型、轮次、槽位和状态校验。回执冲突两种顺序及同值重复均拒绝。判读退出 1 表示无效，2 表示缺槽或待核，0 表示已得出逐槽结论。允许历史 5–7 槽有效前缀，保留各槽结论。完整 8 槽全部接受才会生成阶段完成动作。减法包、二分包和 LX4 包保持各自判准。
- Rust 专项 5 项先 4 败、1 过，修复后 5 过。覆盖无模型目标、反向残缺绑定、文档错配、旧 PID 与普通单图换版。读取前固定内容摘要，读取结束和暂存发布前复核。人工核对快照与磁盘版本分开处理。
- 每轮用真实自主交付件生成 15 组图模对照。原始、单行、缩进和记录重排均为 75 条，其余 11 组因缺失、重复、孤立、错绑、错文档被拒绝。附加 6 组身份核对，修复前误收 4 种错误 Meta，修复后仅有效原件通过。错误 PID、Data 自比、Data 副本冒充 Meta、空壳 Meta、错误文件身份均拒绝。含反例的核验清单退出 1，按逐行结论核对。

## 3. 原生对照的待核项

双轮各读 95 组三件套，SQ1 与 SQ2 单列。结构解析、文档身份与逐条绑定分别计数。原生资料涉及不同发布层级，保留原始差异。没有用相邻对象或近似标识回填。

| 输入 | XML 表示 | 图形与表示匹配 | 模型直接匹配 | 模型不同 | PID 缺图形 | PID 反向未匹配 | 文档身份 | 索引一致 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| SQ1 | 147 | 147 | 127 | 20 | 0 | 34 | 1/1 | 1/1 |
| SQ2 | 46,402 | 46,344 | 40,513 | 5,831 | 58 | 10,444 | 94/94 | 92/94 |

SQ2 模型差异中 5,400 条关联到另一对象、431 条指向文档外，另有 58 条缺图形，分布在 4 份样本。与 [#282 独立核对](https://github.com/happyrust/pid-cad/issues/282#issuecomment-7896980201) 的正向分母一致。反向额外项独立计数。单独提取根记录链并用独立 XML 读取逐项核对，差异位置与程序报告一致。95 组按自主交付严格标准均未通过，探针退出 1。两轮报告相同。另有 3 份 Unicode 属性字典含无值的其他名称，按唯一有效的 `_SPID` 属性核对，不据此认定工程修订一致。

由 #281、#282 核实原生项目身份、版次、两份索引差异及备份异版。#184 核实发布对象层级与关系语义，#240 跟踪重号裁决。#183、#192 分别负责原厂试开与真实发布接收证据。本单未取得原厂试开或甲方接收结论。

## 4. 复跑与交接

使用 `rustc 1.102.0-nightly (20fe935d5 2026-11-23)`、Cargo 1.102.0-nightly、Python 3.13.17。固定 `Cargo.lock`、本地依赖和模板。对照基线的既有 707 / 1,107 条 Clippy 警告见阶段读数 #264。用 `phase1_path_inputs.py` 核对目录联接的实际目标及内容，iced 584、cryoglyph 26、可选 bevy 2,968 个文件无漂移。设置 `TEMP`、`TMP`、`TMPDIR` 指向同一非系统盘的独立目录，`OCS_SPF_TEST_PID_PARSE` 指向锁定版本的配套工作区。启用 `RUST_MIN_STACK=67108864` 和 `ICED_TEST_BACKEND=tiny-skia`。

```powershell
cargo test --offline --locked --lib
cargo clippy --offline --locked --lib
cargo clippy --offline --locked --lib --profile test
scripts/fmt-newhunks.ps1 -Base $baseFile -Current $currentFile
python scripts/arch_check.py report
python scripts/arch_check.py diff $baselineTree
python -m pytest scripts/sppid
python -m pytest scripts/pid-platform
python scripts/pid-platform/gen_pid_tokens.py --check
cargo test --offline --locked --example pid_binding_replay
cargo clippy --offline --locked --example pid_binding_replay
cargo build --offline --locked --example pid_convert --example pid_binding_replay
```

六项门禁及平台检查均退出 0。库测试 8,368 过、0 败、135 默认忽略。双 Clippy 为 707 / 1,107 条既有告警，同工具链未见新增。7 个已有 Rust 文件新增格式差异 0，2 个新文件通过 `rustfmt --check`。架构 33 对、183 文件无增量，既有 `pid` 未分层。SPPID 811 过、平台 594 过，两套均零跳过。37 个令牌同步。独立核对工具测试 1 过。早期临时目录、配套解析库和 Python 可选依赖缺失已补齐并复跑。

135 个忽略项逐项登记在本轮本地清单。14 个与本轮样本直接相关的用例另行双轮通过，包括 188 份 XML、94 份名称口径、单图 XML 往返、12 个空白模板、图框清理、A1 增量、两种编辑存回、图面、升格、90 份图块映射、位号清单及两条桌面控件回放。界面族每轮 147 过、9 默认忽略，与库测试重叠。其他 121 项涉及独立工程包、历史专用输入、项目库、映射、渲染或设备，未据此声称通过。

复验一律用新目录，以下变量均为本地输入。每种格式每轮以独立 `$work` 运行，`$drawing` 分别取原始 DWG、DXF 的受控副本，`$testBin` 取本次库测试程序。三件套清单为 JSONL，每行含唯一 `code` 和 `pid`、`data`、`meta` 三个文件路径。报告文件必须尚不存在。

```powershell
python scripts/sppid/verify_entry_guard.py --dxf $drawing --seed $seed --work "$work/guard" --exe $cli --test-bin $testBin
python scripts/sppid/verify_entry_parity.py --dxf $drawing --seed $seed --work "$work/parity" --exe $cli --test-bin $testBin
python scripts/sppid/verify_pid_cli_boundaries.py --exe $cli --repo . --report "$work/boundaries.json"
& $probe $pairs "$work/result.jsonl"
```

- 整批回放设置 `OCS_FRAME_SOURCE`、`OCS_REPLAY_SEED`、`OCS_REPLAY_DIR`，单跑 `s01_replay_frame_batch`。以 `OCS_TAG_INPUTS`、`OCS_TAG_OUTPUT` 单跑 `phase_one_tag_inventory`。两项均需 `--ignored`，核查实际运行数。用 `phase1_tag_inventory.py` 对账、只将通过名单的同版副本交给 CLI，再用 `verify_split_exports.py` 核对两端和实际文件。
- 实窗使用仓库 `HiddenEditor` 打开隔离副本，窗口就绪后执行 `PIDCONVERT BATCH`，指定种子、`VERIFY` 和独立 `SUMMARY`。观察暂存 Data 就绪后分别注入换版、删除、目标占用、Coverage 写入失败。每次保留旧件及屏幕证据，按实际目录与回执复核。只对副本施加故障，Windows 下同长度换版采用先移走旧副本、再放入替代件的两步操作。
- 本地证据索引为 E283-1220B。F1/F2 为冻结应用、CLI 与控件双轮，H1/H2 为补齐 Meta 校验后的工具双轮。从 F 到 H 仅核对工具及其源码变化，已重新读取两轮全部自主产物与原生对照。脚本与日志含私有输入，不入库。
- 由 [#230](https://github.com/happyrust/pid-cad/issues/230) 固定共同候选，由 [#231](https://github.com/happyrust/pid-cad/issues/231) 在同一提交复验并回填。换版后按受影响范围重新执行两轮。回退时在集成分支撤销本轮提交即可恢复 `1683bf70f` 的行为，保留首轮修复、原件和证据，不重置其他工作树。
