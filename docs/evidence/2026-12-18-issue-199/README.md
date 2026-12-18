# AutoPID 阶段一工具与界面验收

[总单 #199](https://github.com/happyrust/pid-cad/issues/199) · 2026-12-18 · Windows x64 MSVC

两张获准工程 DXF 分别用命令行转换两次、用亮色和暗色桌面界面各转换一次。每张图的四轮结果两两对照，Data XML、Meta XML、智能图纸、PDF 和覆盖报告共 **60 组原始文件完全相同**。独立检查 16 份 XML，StrictVendor 零违规。详见[脱敏读数和程序指纹](acceptance.json)。

| 样本 | A 级重读匹配 | 错绑 | 写入对象 / 关系 | PDF 页内图元 | 原始文件相等 | 目录时间差异 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| QA01 | 221 / 221 | 0 | 477 / 554 | 519 | 30 / 30 | 0 |
| QA02 | 520 / 520 | 0 | 1,121 / 1,338 | 1,773 | 30 / 30 | 0 |

每张图的四轮均使用同一源文件、同一种子模板包、P01 和默认识别配置。启用智能图纸、XML、PDF 及重读校验。审阅只定位，未修改图纸。四轮形成一组 CLI 内对照、一组 GUI 内对照和四组跨入口对照。每次检查完整文件集合、非空、回执和内容，逐文件读取原始字节。另读复合文档目录记录的创建与修改时间，没有改写、掩盖或归一化时间字段。

## 验收范围

- [#178 备份页](https://github.com/happyrust/pid-cad/issues/178) 在原始对照 `94dc34808` 上已绿，16 项通过。保留顶栏布局和忙时拦截，增强 1600×1000 双主题真实坐标点击。检查切换包、切换目录、清缓存、经典面板四个按钮可见且不重叠。导出时清缓存给出警告，经典面板仍可打开。候选复测 16 项通过。
- [#179 CLI](https://github.com/happyrust/pid-cad/issues/179) 从候选重建调试程序。使用 [#193 公开保护脚本](https://github.com/happyrust/pid-cad/blob/ee2c7623df9bdcc13b4d1aee8e7e671fd90c3aea/docs/handoff/issue-193/cli-qa/verify_pid_cli_boundaries.py) 复现原始对照 10 项失败，含同名覆盖、摘要与索引同址。候选 20 项全过，含 6 项正控，输入均未改变。标准出口 `target/debug/examples/pid_convert.exe` 已按同一 SHA-256 复核，额外重跑 20 项及两张图，五件输出均与正式对账相同。
- [#180 设计](https://github.com/happyrust/pid-cad/issues/180) 修正规格中的“页间连接符”和 S03 网格越界。Pen 2.0.4 原生导出 6 屏双主题共 12 张 1600×1000 PNG，1,922 次节点检查零裁切。已逐图复核尺寸和摘要。静态稿与实装的差别见[对照说明](../../pid-platform/design/side-by-side/differences.txt)，画板与截图见[原生导出索引](../../pid-platform/design/side-by-side/phase1/native-export.txt)。运行时测试在两种主题上核对 400 ms 重绘期限及气泡出现、移出的像素变化。
- [#181 双入口](https://github.com/happyrust/pid-cad/issues/181) 用 iced 和 tiny-skia 离屏驱动真实按钮与后台任务，覆盖选图、识别、复核定位、属性与只读依据、预检、五件生成、重复导出失败留屏及旧件摘要不变。QA02 的首个分支点原先因高亮多个图元而显示图签，现按当前核对项的完整成员集合识别，另测空选和无关多选。GUI 不编辑时校验输入版本并走同一转换路径，编辑后使用内存内容，批量遇到未保存或换版则要求保存和重新预检。

## 版本与保护

以 `e1bd781fd` 为隔离基线，叠加本轮 19 个 Rust 文件、设计及测试改动。含 #220–#223 对应的同名保护、暂存发布、回执及 CLI 逻辑，以及 #224–#226 所需的取消隔离、部分导出和输入版本检查。基线提交本身不包含这些变更。与并行任务共用目录时排除了其他清册工作流的断言。候选指纹以起始文件 Cargo.lock、Cargo.toml、build.rs、examples/pid_convert.rs 和按相对路径排序的 src 下全部 Rust 文件计算。依次写入每个 UTF-8 相对路径、一个零字节和内容的 SHA-256 二进制值，再计算整体 SHA-256。

原始对照 QA01 的两份智能图纸各 180,224 字节，12 条目录记录内有 72 个时间字节不同，其他字节差异为 0。候选对缺少的时间显式写入 CFB 未设置值，保留种子已有字段。存盘前后的复合文档重读、重复写入和真实双入口已分别验证。

联调用例验证两种取消完成顺序、首张发布后取消、不同目录同主名、旧文件与失败回滚、仅 XML、停写 XML、零项和部分导出、未保存、换版及保存重读。只记录本次实际发布的文件和实际执行的检查。其他工作线的工单状态保持独立。

## 可复跑的验证

在 Windows 非 C 盘工作副本中按[项目 CI](../../../.github/actions/checkout-fork-deps/action.yml)准备依赖。使用 nightly 1.102.0、Python 3.12.10、64 MiB 线程栈、tiny-skia、单任务编译，开发与测试配置的优化级别设为 0，禁用增量编译。使用核实过的非 C 盘临时、构建、缓存、配置和日志目录。未配置的种子和原厂运行器变量从环境移除。每张图使用全新证据目录，保留私有输入和界面截图在本机。

1. 运行 `cargo test --offline --locked --lib`，从运行日志取得本轮测试程序路径。全量 8,211 通过、0 失败、119 忽略。备份页 16 项、七组界面 101 项、保护与回归 21 项单列复跑，部分用例重叠，不累加。依赖真实图的忽略项通过下述脚本单独执行 4 次。
2. 运行 `cargo build --offline --locked --example pid_convert`，先用上述保护脚本验证 CLI，再对每个样本执行 `python scripts/sppid/verify_entry_parity.py --dxf <副本> --seed <模板包> --work <新目录> --exe <转换程序> --test-bin <库测试程序>`。脚本会运行独立 XML 检查和真实界面回放，报告中的 `passed` 必须为真。
3. 另跑普通及测试配置的 `cargo clippy --offline --locked --lib` 和 `cargo clippy --offline --locked --lib --profile test`。与同工具链基线对比，源码主诊断分别为 708 和 1,107，均无新增。复核了文件选择器同一条既有警告的换行差异。逐文件运行 `scripts/fmt-newhunks.ps1`，19 个文件新增偏差为零。
4. `python scripts/arch_check.py report` 和 `diff <基线根目录>` 均核实为 33 对向上依赖、183 个文件，增量为零。既有 pid 模块仍未分层。`python -m pytest scripts/sppid` 270 项和 `python -m pytest scripts/pid-platform` 592 项通过，`python scripts/pid-platform/gen_pid_tokens.py --check` 确认 37 个令牌同步。

本轮验证桌面界面离屏交互和本机文件一致性。未更新安装版 AutoPID，未进行原版 Smart P&ID 试开、SPF 发布或外部投递。相关原生验收分别跟踪 #183、#184。
