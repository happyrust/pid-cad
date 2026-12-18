# #194 可选元件库复验说明 · 2026-12-18

**自动拆管 #206 已通过。原生首件、扩批及整库仍待验。** 默认库仍为 7 项，阶段一映射、模板和原生资源保持原样。验收范围见[范围调整](../../docs/handoff/issue-194/scope.md)和[首件验收卡](../../docs/handoff/issue-194/save-reopen/01-首件验收卡.md)。

## 已验证的行为

| 检查 | 本地实测 | 覆盖范围 |
|---|---|---|
| 自动拆管 | 14 个正例、44 个拒绝、2 个旧行为对照全部通过 | 面板、PIDINSERT、PIDFITTING、反向管段、非对称点、连续插入、撤销重做、交叉和口径冲突 |
| 交叉读回 | 28 份图纸、72 次端点读数一致 | DXF 另用 ezdxf 核对，DWG 由独立进程打开 |
| 专项测试 | 119 通过，0 跳过 | 应用 37、清册 24、来源及启动 24、历史点位 23、草稿 4、路径 7 |
| Windows Vulkan 实窗 | 五组规格分别在两个进程中保存和冷开另存，10 个进程全部正常退出 | 合成件、面板事件。重开后再插入一个阀，检查两阀三段，撤销后与首次保存一致。未使用物理鼠标 |
| 仓库回归 | Rust 库 8,183 通过、118 忽略、0 失败。原 Python 套件 792 通过。双 Clippy 均完成，开发和测试配置分别有 709 和 1109 条警告 | 新增格式差异为 0。既有分层未包含 pid，报告 33 对向上依赖、183 个文件，较基线无新增 |
| 非目标归档对照 | 644 条来源，643 个可绘制视图，1 个空视图。5 份输出连续两次一致 | 578 条有索引、66 条未登记，另有 3 条仅在索引。重名涉及 31 条，同内容涉及 4 条。图形、放置、接管通过数均为 0 |

在 94dc34808 基线复现面板只放块和非对称点误拆。交接版本会放过缺少反向关联和假重合。新候选写入前核对管路两侧，失败保留原图。180° 和 270° 沿坐标轴连续插入按直角精确计算。180° 反向阀的位号曾随图块倒立，修复后阀体仍为 180°，位号为 0° 且位于阀体上方。

合成实窗读数如下。表内两点按源端序列出，单位为 mm。图形为测试用非对称轮廓，所有实例位号为 V-1001，不可作为原生端口数据。

| 用例 | 公称口径 | 端点 1 | 端点 2 | 另存读回 |
|---|---|---|---|---|
| G2-0 | 2″ | (39, 30) | (44, 30) | 一致 |
| G2-270 | 3/4″ | (40, 31) | (40, 26) | 一致 |
| G1-0 | 1/2″ | (39, 30) | (44, 30) | 一致 |
| G1-180 | 1/2″ | (41, 30) | (36, 30) | 一致 |
| G1-270 | 3/4″ | (40, 31) | (40, 26) | 一致 |

专项与实窗回执 SHA-256 前缀分别为 d815d0b7582d 和 5c97c61b8dd8。本轮调试程序、基线、图纸读回器、原件读回器 SHA-256 前缀依次为 f90ac461c078、7d63a17bc48a、f36ad542d858、3cd00360b6af。使用 Python 3.12.10、pytest 9.1.1、ezdxf 1.4.4 和 nightly Rust。原 Python 套件的浏览器用例使用独立的 Chrome for Testing 159.0.8154.112。Rust 全量复跑使用 E 盘短临时路径，构建和日志留在 D 盘。跨盘测试把参照路径固定为 D 盘，不能用同一盘的临时目录模拟跨盘。

## Windows 自动复验

从两个隔离检出分别构建基线 94dc34808 和本分支的调试程序。编译前检查盘符、联接、空间和写权限。每个独立进程先把 TEMP、TMP、TMPDIR 设为同一新建非 C 盘目录，用 [IO.Path]::GetTempPath() 确认，用户配置和缓存也放在非 C 盘。显式分开两份检出的 CARGO_TARGET_DIR 和 CARGO_BUILD_BUILD_DIR，核对 cargo metadata 的实际目录。候选调试构建使用 cargo build --offline --locked --bin autopid --example inspect194 --example source194。两份构建分开存放，不写入发布出口。

从独立检出的物理路径运行。启动 PowerShell 前也应在父进程将 TEMP、TMP、TMPDIR 和 PSModuleAnalysisCachePath 指向已核验的本次非 C 盘临时目录和其下的缓存文件。$base、$exe、$read 分别是独立的基线程序、候选程序和 inspect194.exe。脚本为每次验证分配 D 盘目录，隔离用户配置和缓存。依赖已安装的 Python 3.11 以上版本、pytest、ezdxf。实窗验证需要 Windows Vulkan 桌面。

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\issue194\run-windows.ps1 -Baseline $base -Exe $exe -Reader $read -WindowsMatrix
~~~

输出路径见 Evidence 行。verify/receipt.json 记录程序、资源和各步骤摘要，verify/results.xml 记录用例。windows/receipt.json 记录实窗进程、图纸摘要与端点，截图在各用例的 window-0、window-1 中。省略 -WindowsMatrix 只执行专项回归。直接运行 pytest 时需显式提供 QA194_EXE 和 QA194_READER，缺失会跳过应用用例。verify.py 将此类跳过判作未通过。

## 原件、清册与历史点位

以下命令在已完成上述非 C 盘环境检查的授权终端执行。$source 指向 source194.exe，$private 是仓库外的私有目录，各输出子目录须为新路径。$archive 指向目标 RefData~4~681.zip 或含有唯一该归档的备份。目标必须为 6,129,918 字节、SHA-256 前缀 87459747a657、728 个唯一来源并含目录索引。旧版对照 G2 能读出 8 条黑色 0.13 mm 实线，图形宽 8.89 mm。这一观察不能证明端点坐标、真实端距或 2″ 公称规格。

~~~powershell
python -B scripts/issue194/prepare.py $archive --reader $source --out "$private/audit"
python -B scripts/issue194/catalog.py $archive --reviews $reviews --out "$private/reconciled"
python -B scripts/issue194/port_review.py $archive --catalog $catalogRecord --backup $backupRecord
~~~

prepare.py 逐件解码，生成 inventory.json、views.json 和三份待填草稿。非目标包仅供对照，退出 2。图形可解码不会自动获得工程准入。

- 将 reviews.draft.json 另存为 $reviews。按完整路径和摘要核实名称、类别、角色、去向、理由及是否接管。role 取 element、connector、line_style、label_template、annotation，disposition 取 available、preview、pending、inapplicable。evidence 记录 graphic、placed、connected 的本地证据索引。可分批填写，原样草稿和缺行均计待验。catalog.py 带审核文件时，尚有待验项退出 3。退出 0 仍需核对实际证据与应交付用途。
- 以 historical-ports.draft.json 为模板，独立填写 $catalogRecord 和 $backupRecord，source 依次为 catalog 和 backup。选择原版确认的页间连接符及角式止回阀，写入完整路径、摘要和证据索引。两样本共四点，每点记录 number、type、relative_mm、angle_deg。目录侧须用独立 flow_evidence 标明入口 inlet_number，备份若有入口则须相符。比较器按编号核对，角度按整圈归一化。匹配只形成回归记录，自动准入为 0。
- 从 decisions.draft.json 复制已核定的单个规格到 $approval，保留顶层归档摘要和 decisions 数组。首件只选 G2 0°、2″。确认 sheet、view_sha256、origin_mm、span_mm、evidence 和按原顺序排列的两个 ports。number 分别为 1、2，kind 为 equal，name 唯一，at_mm 和原点使用同一源视图毫米坐标系。未知流向保留 null。历史 8 笔和 8.89 mm 图面端距须单独复核，禁止由轮廓推导连接点或以图面尺寸替代公称直径。仅支持能逐笔表达的实线及等径直通件。

## 原生首件实窗与 DWG 读回

~~~powershell
python -B scripts/issue194/native.py $archive --reader $source --evidence $approval --out "$private/pilot"
python -B scripts/issue194/native.py $archive --reader $source --evidence $approval --out "$private/pilot" --launch $desktop
python -B scripts/issue194/readback.py --reader $read --library "$private/pilot/palette.json" --archive $archive --source-reader $source --evidence $approval --expect G2-0 --tolerance-mm $precision $first $resaved
~~~

$desktop 应指向经仓库唯一脚本发布且已核对 version.txt 和程序摘要的目标版本。启动前从原件与审核记录重建并比对候选，只有新进程使用 OCS_PID_SYMBOLS。用明确毫米的新图、水平管路、公称 2″，在阀门分类按中英文检索并实际点击首件。检查图形、属性与两侧连接，保存至 $first 后退出。在新进程重开，验证可编辑性，恢复原值并另存至 $resaved。$precision 使用原件实测精度。

读回默认限定 G2-0，其他四组必须用 --expect 明确指定。--archive、--source-reader、--evidence 必须同时给出，省略这三项会返回 source_checked=false。读回始终标记 gui_verified=false，实窗点选、版本、进程退出和编辑须独立留证。首件通过后再扩批。原件、审核记录、图纸、原版截图及私有路径不上传。
