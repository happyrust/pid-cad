# #266 自控信号原图核对

本工具服务于首图取证。输出全部保存在授权本机。共享仓库只收录工具、无工程数据的反例和脱敏结论。#245 负责正式端口和关系写出，以及普通、审定、编辑重导的 PID 和 Data 验证。

## 准备

- 使用本分支固定的 Cargo.lock、相邻 iced、cryoglyph、bevy、锁定的 pid-parse 和 Python 3.12、ezdxf 1.4.4、olefile。先检查磁盘、目录联接和映射，禁止系统盘写入。每条命令继承同一个本轮独立的非系统盘临时目录，显式设置 TEMP、TMP、TMPDIR、CARGO_HOME、RUSTUP_HOME、CARGO_TARGET_DIR、Python 缓存和用户配置目录。通过 [IO.Path]::GetTempPath() 复查。
- 在仓库根运行 `cargo build -j 1 --offline --locked --example pid266_probe --example pid266_reference`。这两个调试探针仅用于取证。运行 `cargo test --offline --locked --lib` 前，先用相同参数构建 `-p ocs_collab_server`。若自定义目录使协作测试找不到服务，在独立工作树的标准 target/debug 建立指向同版本调试服务的文件硬链接，校验两端摘要。不得覆盖已有程序。
- 由保管人从 #193 已核准记录取得原始 DWG、二进制 DXF、对应手绘 Data 的完整 SHA-256，另外冻结同批手绘 PID。独立核对原件，不从未经核准的待测文件生成信任依据。批准清单是 UTF-8 JSON 对象，键为 dwg、dxf、reference_data、reference_pid，值均为 64 位小写十六进制。每轮为两个原图准备不同目录、相同主名的新副本。手绘件隔离保存。没有原图时不接受手绘导出 DXF 或转换生成物替代。

## 复跑

下例按 PowerShell 变量传入绝对路径。每轮先运行 capture 并保存打印的摘要，完成两轮后再运行 worksheet 和 compare。输出目录和核对表必须尚不存在。保留原始封存清单，另存受控摘要。

~~~powershell
$tool = 'docs/handoff/issue-266/signal266.py'
$probe = Join-Path $env:CARGO_TARGET_DIR 'debug/examples/pid266_probe.exe'
$refProbe = Join-Path $env:CARGO_TARGET_DIR 'debug/examples/pid266_reference.exe'
$digest = python -B $tool capture --dwg $dwg --dxf $dxf --probe $probe --approved $approved --out $capture
if ($LASTEXITCODE) { throw 'check source capture' }
python -B $tool verify $capture $digest
if ($LASTEXITCODE) { throw 'source receipt' }
python -B $tool worksheet --capture $capture --digest $digest --approved $approved --reference $data --out $blank
if ($LASTEXITCODE) { throw 'worksheet' }
~~~

先独立查看两路原图清单、图面与几何候选，另存填写后的 $review。按原图位置分配 C01 至 C07，保留每个参照的 reference、ends 和 taps，用 category、basis、required 分别记录类别、依据和需补资料。evidence 的 dwg 与 dxf 各含若干组图元句柄，组内可包括文字、圆及路径。exclude 为各路排除句柄数组。允许多个候选组、跨行复用背景图元，不把一个手绘项限定为一条原图线。无法定位时保留空表及待查原因，禁止伪填。独立复核填写内容及摘要后再运行比较。

~~~powershell
$receipt = python -B $tool compare --capture $capture --digest $digest --approved $approved --review $review --review-digest $reviewDigest --reference $data --reference-pid $handPid --ref-probe $refProbe --out $report
if ($LASTEXITCODE -ne 3) { throw 'check comparison' }
python -B $tool verify $report $receipt
if ($LASTEXITCODE) { throw 'report receipt' }
~~~

- 0 表示提取、制表或完整性检查成功。2 表示输入、版本、角色、证据或程序异常。3 表示取证有差异或对照完成仍待裁决。按文件比对两轮源清单和对照清单。命令不会批准工程关系。复核表由人阅读裁决，摘要只证明文件一致。
- 原图探针记录模型空间的投影坐标、句柄、图层、线型、插入及文字。闭合轮廓、带宽线、弧段不参与直线候选。轻量多段线同时保留固定宽度和逐顶点起止宽度。任一宽度非零，整条多段线均不得作为直线候选或核准信号段。旧探针清单须在新目录重新封存。圆缘径向偏差在 0.05 mm 以内只触发复核，交叉和局部重叠检查限于正交散线。空线型与 ByLayer 仅按继承语义比较，核对实际线型，仍保存原值。浮点比较保留六位小数。示意图省略弧、块内部、填充和精确排版。不能从编号相等、端序、图元绘制顺序或距离推出连通及流向。
- 手绘探针只在对照阶段使用。对照 Data 的信号、端口、宿主与分接，按表示和动态属性核对 PID 符号与依赖对象所指折线。对代码页 1200 的自定义属性字典读取 UTF-16LE 属性名和 VT_LPWSTR。摘要解析器和字典读取结果存在冲突、身份缺失或与 Data 不符时阻断。核实后的方向或回路资料另走自控复审，不修改原始手绘字段。
- index.html 供授权本机查看。review.json 含逐项依据与补证，reference.json 和 assignments.json 保存参照图形与映射。要复验缺件、错版或篡改，复制封存目录后删除、替换或追加文件，使用原摘要验证，期望退出 2。专项回归运行 `python -B -m pytest scripts/sppid/test_signal266.py`，同时显式指定本轮非系统盘的 --basetemp 和 cache_dir。

## 现场和双备份

在两轮原图取证并冻结句柄后使用。compare 可同时传 `--xml-backup` 和 `--exp-backup`，并在 approved 清单增加 xml_backup 和 exp_backup 的独立完整摘要。只读压缩包中的表、同版 PID 和常规 Oracle EXP，无需数据库登录。两份包对应同一批工程，不等于两份独立设计证明。

- 以文档和对象标识定位。逐段检查连接两侧、宿主、点号、关系记录和图形编号，按同一宿主在两侧的出现情况复核分接。C59 对照信号类型。表中空值与不可读值分开，保留回路行数和字段覆盖情况。
- 有现场材料时二选一。原始汇总文件使用 `--summary`，批准清单键为 summary。截图人工转录的本机记录使用 `--site`，键为 site。转录必须标明来源，不当作直接连接或原始回执。汇总须唯一匹配，逐项与两份备份的投影一致。不同工程或不同版次另行核查。

## 本机裁决

运行以下命令生成可离线填写的表。仅将生成的 index.html 交授权自控人员。导出 JSON 前请在受控环境将浏览器下载位置设为非系统盘。待核行可以保存草稿。核对端点角色、原始依据、资料版本、裁决日期和本人确认后，由复核人员独立固定导出文件的 SHA-256。

~~~powershell
python -B $tool form --capture $capture --report $report --report-digest $receipt --out $form
python -B $tool decide --capture $capture --report $report --report-digest $receipt --decisions $signed --decisions-digest $signedDigest --out $decision
~~~

- 表中 A、B 使用原图宿主句柄和点号。方向独立选择，不以点号、绘制次序、距离或编号推断。两路按本图同源句柄核对，不支持异图套用。分接宿主每项填写两个不同点，轮廓只用于定位。不得把宽工艺线、闭合边框、文字或已排除的线当作连接段。
- 确认项必须具备可核准的独立依据、收发方向、回路及去向。无从核实时保留 pending。排除项须有文件、版次、页码及理由，连接字段清空。程序校验结构和来源一致性，不能认证裁决人资格或替代设计审查。
- 工具有待核项或无可交接关系时返回 3。若仅部分确认，只输出已确认的子集，核对其范围后才能使用。缺件、错图、错版、内容不一致返回 2。所有输入有效且全部裁决完成并有确认项时返回 0，仍不表示生产验收通过。verdict.json 单独统计，formal_acceptance 始终为 false。

## 对接 #245

每种格式独立交付 `reviewed-signals-1`。外层包含 route、source_sha256、approval_sha256 和 signals。每行只含 location、signal_type、direction、loop、destination、a、b、taps 和 strokes。没有手绘标识、数据库对象、签字人或外部资料内容。零确认不出文件。下方是核对工具的只读预检，生产转换入口仍由首图工作线实现。

~~~powershell
python -B $tool check-handoff --capture $capture --report $report --report-digest $receipt --decisions $signed --decisions-digest $signedDigest --source $dwg --reviewed-signals $payload --signals-digest $payloadDigest
~~~

用独立保存的核准摘要重建允许交付的内容，校验原图签名、格式、文件版本及交付文件字节。不得用待验文件自身替代核准记录。生产端须复查输入、实际宿主和几何路径，设备审定不得自动开启信号审定。编辑、删除或换绑后重新核查有效性。

回归执行 `python -B -m pytest scripts/sppid/test_signal266.py scripts/sppid/test_signal266_decisions.py`。当前结果见 [专项读数](readings.md)。
