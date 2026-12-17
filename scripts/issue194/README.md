# #194 可选元件库复验说明 · 2026-12-18

**自动拆管 #206 已通过。原生首件、扩批及整库仍待验。** 本轮未改默认 7 项、阶段一映射、模板或原生资源。验收范围见[范围调整](../../docs/handoff/issue-194/scope.md)和[首件验收卡](../../docs/handoff/issue-194/save-reopen/01-首件验收卡.md)。

## 本机实测

| 检查 | 结果 | 边界 |
|---|---|---|
| 独立调试程序与基线 | 14 正例、44 拒绝、2 旧行为全部通过 | 三种入口、反向管段、非对称连接点、连续插入、撤销重做、交叉歧义、属性冲突 |
| 交叉读回 | 28 份文件、72 次连接点读数一致 | ezdxf 独立读取 DXF，DWG 用新进程读取 |
| 专项 pytest | 77 通过，0 跳过 | 清册 24、来源及启动 20、应用 33。含 5 组规格 × 正反向 × DWG/DXF |
| Windows Vulkan 实窗 | 两个独立进程均正常退出，保存与冷开另存的两侧关系一致 | 合成件，通过面板事件激活，未使用物理鼠标 |
| 交接副本 | 独立库 3 通过，预设拓扑的保存重开 10 条链路，140 次负控检出 | 仅用于回归，不能据此推断工程接管能力 |
| 仓库检查 | Rust 库 8,183 通过，118 忽略，0 失败。原 Python 套件 792 通过。双 Clippy 均退出 0，仍有警告 | 格式新增差异为 0。分层 33 对、183 文件，较基线无新增，pid 尚未纳入分层 |
| 旧库对照 | 644 条，578 条有索引，66 条未登记，另有 3 条仅在索引 | 与目标库相差 84 项。G2 读出 8 条黑色 0.13 mm 实线，宽 8.89 mm，未据此推断连接点或公称口径 |

从 94dc34808 复现面板放置未拆段和非对称连接点误拆。交接 R2 对反向关联缺失和假重合两例误放行。新候选在提交前核对宿主、图块和管路两侧，失败时保留原图。180°、270° 在零坐标轴上连续插入曾误报偏轴，现按直角精确计算。

本机使用 Python 3.12.10、pytest 9.1.1、ezdxf 1.4.4 和同版 nightly Rust 1.102。调试候选 SHA-256 前缀 6d394a5e07b3，基线 7d63a17bc48a，读回器 e9187ac586be。回执索引为 windows-checked/receipt.json（8cac1c344eef）与 ui1/receipt.json（ee09c73a3f13）。回执和截图留在受控环境。调试候选编译后仅对 Rust 的 TagView 调用调整换行，后续脚本和文档独立提交。

## 合成复跑

从两个检出分别构建基线和本分支，分开 Cargo 的 target 与 build 缓存，防止同名程序错用。以下在本分支根目录执行。将 $base 设为独立 94dc34808 调试程序，$out 设为仓库外尚不存在的输出目录。使用默认调试目录时执行以下命令。

~~~powershell
$env:RUST_MIN_STACK='67108864'
$env:ICED_TEST_BACKEND='tiny-skia'
$env:PYTHONUTF8='1'
Remove-Item Env:OCS_PID_SEED_ZIP,Env:OCS_PID_SPPID_RUNNER,Env:OCS_PID_SYMBOLS -ErrorAction SilentlyContinue
cargo build --offline --locked --bin autopid --example inspect194 --example source194
$exe = (Resolve-Path target/debug/autopid.exe).Path
$read = (Resolve-Path target/debug/examples/inspect194.exe).Path
$source = (Resolve-Path target/debug/examples/source194.exe).Path
python scripts/issue194/verify.py --baseline $base --exe $exe --reader $read --out $out
python scripts/issue194/window.py --exe $exe --reader $read --out "$out-window"
~~~

verify.py 运行交接矩阵、交叉检查、属性保护与专项 pytest。直接运行 pytest 时应提供 QA194_EXE 和 QA194_READER，缺失会跳过应用用例。window.py 需要可用的 Windows Vulkan 桌面。它创建专用桌面、临时用户配置及合成图，用两次独立启动保存、关闭和重读。

## 目标原件与独立候选

在授权环境中指定 $archive 为目标 RefData~4~681.zip 或含它的唯一外层备份，$private 为仓库外私有目录。核实 6,129,918 字节、SHA-256 前缀 87459747a657、728 条唯一来源和目录索引。以下输出目录必须是新的。

~~~powershell
python scripts/issue194/catalog.py $archive --out "$private/inventory"
python scripts/issue194/native.py $archive --reader $source --out "$private/views"
~~~

第二步只产生视图，未提供证据时退出 2。清册按原路径保留身份。可用 --reviews 指向一份 UTF-8 JSON，顶层含 archive_sha256、rows，每行含 path、sha256、role、category、label、reason、requires_connection、disposition、evidence。role 取 element、connector、line_style、label_template 或 annotation。disposition 取 available、preview、pending 或 inapplicable。evidence 按用途保存 graphic、placed、connected 的本地证据索引。清册报告只检查引用的一致性。审阅者仍需核对实际文件，检查待核、仅预览和不适用理由。退出 0 不能单独充当整库签收。

$approval 指向单独的本地审核文件。顶层含 archive_sha256 与 decisions 数组。每一项填写 family、path、symbol_sha256、label、category、sheet、view_sha256、unit、origin_mm、ports、span_mm、angle_deg、nominal、evidence。按原版对应视图及目录记录确认原点和两端，不能从笔画猜测。ports 按原始顺序分别填写 number、name、kind、at_mm，编号为 1 和 2，kind 为 equal，坐标与 origin_mm 共用源视图的毫米坐标系。流向留空。视图摘要来自 views.json，evidence 指向独立的复核记录。只支持实线、可表达线宽和等径直通件。先只选择 G2 的 0°、2″，实物通过后逐个验证 G2 270°、3/4″，G1 0° 和 180°、1/2″，G1 270°、3/4″。口径必须采用 ASCII 英寸引号。

~~~powershell
python scripts/issue194/native.py $archive --reader $source --evidence $approval --out "$private/pilot"
python scripts/issue194/native.py $archive --reader $source --evidence $approval --out "$private/pilot" --launch $desktop
~~~

$desktop 应指向按仓库唯一脚本发布、已核对 version.txt 与程序摘要的目标 AutoPID。第二条命令从本机原件和审核文件重新生成候选并逐字节对比，只对启动的进程设置 OCS_PID_SYMBOLS。直接设置环境变量会跳过原件重建。摘要检查用于发现不一致，不能代替原版确认和授权。

## 首件实窗签收

在明确毫米的新图创建单条水平管路，设公称 2″。从阀门分类按中英文检索并实际点击 G2 0°，在中段放置。核对实例属性、两侧连接和样式，保存到 $first 后退出。新进程重开，检查可编辑性，恢复原值并另存 $resaved。按原生资料精度指定 $precision，执行以下独立检查。

~~~powershell
python scripts/issue194/readback.py --reader $read --library "$private/pilot/palette.json" --tolerance-mm $precision $first $resaved
~~~

该命令仅核对两份独立 DWG，输出 gui_verified=false。另行留存实窗点选、进程版本、关闭重开及编辑凭据。首件和扩批各自记录，早期页间连接符和角式止回阀四个已证连接点单独复核。原件、审核文件、图纸、原版截图与机器路径均不得上传。
