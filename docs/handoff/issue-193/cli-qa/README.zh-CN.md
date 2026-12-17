# PID-CAD｜CLI 文件保护与双格式对照

适用范围：公开提交 94dc348082b4fe8b071d06ed48bfbdaa44e40c56 及其 Linux 调试程序。这里没有项目源码补丁、原图、生成图、客户数据和可执行程序。**没有测试 Windows 共同候选，不可把旧版问题直接记作新版缺陷。**

## 在待测版本重跑文件保护

在隔离测试环境中使用可信的同版本 pid_convert 命令行程序、项目公开测试夹具，以及 Python 3.9+。若正式入口并非这个 example，先核对参数与返回码语义再移植。以下 PowerShell 命令从本包解压目录执行，替换两个占位路径；报告必须是**不存在**的新文件。

~~~powershell
python .\verify_pid_cli_boundaries.py --exe "D:\待测目录\pid_convert.exe" --repo "D:\待测源码" --report ".\qa-first-run.json"
~~~

脚本只把 tests/fixtures 下的 page-setups-metric.dwg、page-setups-metric.dxf 和 viewport_associations.dxf 复制进临时目录，每例隔离工作区并比对输入哈希，不连接 Smart P&ID、Oracle 或 SPF。脚本不是安全沙箱，不要用生产程序目录或客户文件替换公开夹具。结果仅含状态、计数与 SHA-256，不保留路径或原始日志。若命令行接口或测试夹具变化，先核对报告中的指纹再比较。

- **0**：本脚本全部通过，不代表发版、入库或 SPF 接收。
- **1**：6 个正控可运行，但有安全门未通过。
- **2**：参数、报告路径或正控有问题，不能据此判断安全门。
- 公开旧版实测：20 项中 10 过、10 未过，退出 1。6 个正控为三种单图、保存 DWG、导出索引、不同名双图；另有损坏 DXF、损坏 DWG、好坏混批、文件占用目录 4 例按预期拒绝。混批保留正常子项，不代表整批原子回滚。
- 10 个旧版未过项：6 个已有文件被改写（摘要、Data、Meta、Coverage、另存 DWG、索引）；摘要目标为目录仍返回成功；摘要与索引同址；摘要与 Data 同址；同名的两张不同图计 2 成功却只留下 1 套。对最后一种允许明确拒绝，或实际输出 2 套含独立 DocUID 的可读文件。脚本不把拒绝后残留的其他输出判定为整批回滚成功。
- 这些是**拟定的安全验收门**，不是说旧项目文档承诺了全事务回滚。对已保护的新版也需实跑，切勿直接向新版套旧补丁。

## 可核对依据与图幅复现

1. 公开基线 examples/pid_convert.rs 开头说明命令参数和可选 seed、verify-plot，323 行另存 DWG，874 行处理摘要，918 行处理单批失败。src/io/pid_convert/export.rs:1922 起说明单图/目录输出三件套，只有配置 seed 才额外产出 PID；PDF 还依赖出图选项。src/io/pid_convert/package.rs:373 中 handover_ready 基于技术检查，不保证 PID/PDF 齐全，更不代表目标接收。
2. 双格式为**单独的已做实验**，不是上述 20 项脚本的一部分。tests/pid_legend.rs 的 synthetic_sheet、piped_block_sheet、vented_block_sheet、exploded_sheet、loading_island_pipe_sheet、framed_sheet 各取默认和显式补齐图层表两种。用项目 io::save_to_bytes 写 DWG、DXF，同一图名分目录，指定同一公开 pid-parse fdb16db 的 A01 样例种子、QA01、--verify-plot，再用项目 xml_spec_check.py 核对。共 12 对，24 次完成；12 对 Data、Meta 各自逐字节相同，4 对 PDF 不同，均为 framed 和 exploded。此结果不能判定苏桥输入优劣。
3. 在显式图层对照中，仅交换读入后内存对象的 model_space_extents_min/max，几何、输入名称、种子与选项不变。两种差异图分别两方向重算，PDF 均与另一格式未交换时逐字节相同；对照 piped 不变。framed 同一段 PDF 水平线长约 24.945 和 35.276 pt。光栅文字受替代字体影响，不作为判据。依据：src/io/pid_convert/sheet_layout.rs:195、233–282，src/io/pid_convert/export.rs:1358 附近。**建议**对无效图形范围优先查可证明的图框；不能确定时提示核验，不要一律设为 A3。
4. CLI 文件保护、XML 离线检查、Windows 界面验收、受管 Plant 与 SPF 接收是不同层级，本包只覆盖前两层的公开样例。报告中的 valid_output_sets 仅检查三件套可读和图名、Plant、UID 的本地一致性，不代替 XML 严格核查。
