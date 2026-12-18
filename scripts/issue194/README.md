# #194 可选元件库验收 · 2026-12-18

本轮验证独立候选库。两型截止阀的 5 组规格完成原生放置、接管、保存和冷启动重开。默认库保留 7 项，8 份配置摘要与基线一致，未发布。范围依据见[阶段二调整](../../docs/handoff/issue-194/scope.md)与[首件验收卡](../../docs/handoff/issue-194/save-reopen/01-首件验收卡.md)。

## 原生来源与实测

两份不同方式导出的备份内，6,129,918 字节的符号归档及 94 张图的归档分别逐字节相同。按完整路径、归档摘要和单件摘要识别。业务表使用 SavePlant 导出的 XML，另从原生图中核对 47 张图的 192 个实例、位置、旋转及两端管段引用。导出包中的相同原件只算一个来源。独立重新生成的候选与审核文件逐字节一致。

| 代号 | 旋转 | 公称口径 | 图面端距 | 原图匹配实例 | 新图双侧连接、冷开与另存 |
|---|---:|---:|---:|---:|---|
| G2 首件 | 0° | 2″ | 8.89 mm | 37 | 通过 |
| G2 | 270° | 3/4″ | 8.89 mm | 33 | 通过 |
| G1 | 0° | 1/2″ | 7.62 mm | 37 | 通过 |
| G1 | 180° | 1/2″ | 7.62 mm | 3 | 通过 |
| G1 | 270° | 3/4″ | 7.62 mm | 82 | 通过 |

- 首件采用默认视图 6 的 8 条黑色连续实线，线宽 0.13 mm。源插入点为原点，长度从米转为毫米。按连接点记录的对象号与属性编号结合确定端序，核对两个独立口径字典、元件、两个管道点及所属管路。未根据图面宽度推算口径或流向。
- 控件链路在 Windows 上用 iced 的鼠标移动、按下和释放事件点击实际编辑器卡片，检查中英文搜索、分类、选中状态、两端双向关系、属性、撤销与重做。测试程序退出后，另起 Vulkan 窗口打开它保存的 DWG，插入第二个管件，核对两阀三段，撤销并另存。该链路包括首件 1 次、扩批 5 次。
- 另一条实窗链路使用面板动作，每例用两个独立进程完成保存、关闭和重开，合计 12 个进程。两条链路共 18 个实窗进程正常退出。没有操纵物理鼠标。同一图重开前后严格比较对象身份、端序、几何、位号、口径、样式和拓扑。独立新图可分配不同句柄，跨图对照只映射新生成的阀门和第二管段句柄。
- 原生首件的 9 项负控覆盖端序互换、错管路、反向引用缺失、假重合、直径篡改、宿主方向、单位、口径及错误候选回退。旧库仍可用。
- 历史资料只给出页间连接符的种类，未给出唯一路径。本地逐一复核全部 7 个候选及角式止回阀，共 16 个连接点。两种解码方法对编号、类型值、相对位置和角度的结果一致。独立字典解释了角式止回阀的原生流向属性，1 号端为入口。未重跑原版目录工具，也未将任一候选冒认为旧截图原件。原目录导出记录可按下文单独比对。此检查不授权自动接管。

## 清册与交付范围

728 个来源各有唯一去向。按原件属性核实 537 个元件、7 个页间连接符、129 个标签模板、21 个线型、33 个注释和 1 个空占位。578 项与索引配对，150 项在原件一侧，3 项仅在索引。35 条涉及重名，6 条涉及相同内容。历史图中 297 条有完整路径引用，另有两种未匹配的历史路径，保留为例外。

| 统计口径 | 数量 |
|---|---:|
| 已盘点 | 728 |
| 有可见缩略图 | 727 |
| 只读预览 | 725 |
| 无显示图形，不适用 | 1 |
| 本次按原件逐笔核对图形通过的来源 | 2 |
| 本次可放置的来源 | 2 |
| 本次限定接管的来源 | 2 |
| 本次可选规格 | 5 |

浏览器验证 728 张卡片、727 张非空缩略图、用途与状态筛选、检索、详情、清空和无匹配状态。缩略图用于辨认，保留英文原路径和核对原因。只读条目不授予工程操作权限。标签替换、线型制图、注释放置和其他元件的工程用途未据此签收。早期静态数据单独保留。

## 验证结果

| 检查 | 结果 |
|---|---|
| 合成拆管矩阵 | 14 个正例、44 个拒绝、2 个旧行为全部通过，28 份图纸、72 次端点交叉核对一致 |
| 专项 pytest | 142 通过，0 跳过 |
| Rust 库 | 8,184 通过、119 忽略、0 失败。私有原件控件用例另行指定运行，首件与扩批都通过 |
| 原 Python 套件 | 792 通过，含 Chrome for Testing 独立浏览器 |
| 双 Clippy | 均退出 0，开发和测试配置分别有 709 和 1,109 条警告 |
| 格式和分层 | 新增格式差异 0，33 对向上依赖、183 文件，较基线无新增。既有分层未覆盖 pid |

本地执行版本为应用提交 7f89f0a2f。调试程序摘要前缀 c958cf400950，图纸读回器 f4ed8559d9da，原件读回器 ceeb71376f0d。首件回执 28a7281cdfb1，扩批回执 4aa34753046d，控件点击重开回执 6d20b9c54d21，清册 5a91d985aeec，负控 e1a657d0e4b0。以上均为本地调试验证。

## Windows 自动复验

从两个隔离检出分别构建基线 94dc34808 和本分支的调试程序。编译前检查盘符、联接、空间和写权限。每个独立进程先把 TEMP、TMP、TMPDIR 设为同一新建非 C 盘目录，用 [IO.Path]::GetTempPath() 确认，用户配置和缓存也放在非 C 盘。显式分开两份检出的 CARGO_TARGET_DIR 和 CARGO_BUILD_BUILD_DIR，核对 cargo metadata 的实际目录。候选调试构建使用 cargo build --offline --locked --bin autopid --example inspect194 --example source194。两份构建分开存放，不写入发布出口。

从独立检出的物理路径运行。启动 PowerShell 前也应在父进程将 TEMP、TMP、TMPDIR 和 PSModuleAnalysisCachePath 指向已核验的本次非 C 盘临时目录和其下的缓存文件。$base、$exe、$read 分别是独立的基线程序、候选程序和 inspect194.exe。脚本为每次验证分配 D 盘目录，隔离用户配置和缓存。依赖已安装的 Python 3.11 以上版本、pytest、ezdxf。实窗验证需要 Windows Vulkan 桌面。

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\issue194\run-windows.ps1 -Baseline $base -Exe $exe -Reader $read -WindowsMatrix
~~~

输出路径见 Evidence 行。verify/receipt.json 记录程序、资源和各步骤摘要，verify/results.xml 记录用例。windows/receipt.json 记录实窗进程、图纸摘要与端点，截图在各用例的 window-0、window-1 中。省略 -WindowsMatrix 只执行专项回归。直接运行 pytest 时需显式提供 QA194_EXE 和 QA194_READER，缺失会跳过应用用例。verify.py 将此类跳过判作未通过。

## 在授权环境重跑原生验收

需提供两种方式导出的本地备份。$primary 是含 XML 业务表的备份，$alternate 是含数据库导出的备份。$source 为 source194.exe，$read 为 inspect194.exe，$exe 为经核对的调试程序。$private 是本次在非 C 盘新建的仓库外私有目录。准备 Python 3.11 以上版本、olefile、ezdxf、scipy 和 pytest。用 PowerShell 7 的 UTF-8 日志，继承上文核验过的环境。每个命令退出码均须为 0。不要与同一构建目录的其他编译或测试进程并发执行。

~~~powershell
python -B scripts/issue194/prepare.py $primary --reader $source --out "$private/audit"
python -B scripts/issue194/reference_points.py $primary $alternate --out "$private/points"
~~~

下面先将 $stage 设为 pilot，$flags 设为空数组。首件通过后将 $stage 设为 five，$flags 设为含单项 --expand 的数组，按相同步骤验证 5 组。$precision 是按原始点精度核定的毫米容差，本次使用 1e-7。

~~~powershell
$stage = 'pilot'
$flags = @()
$dir = Join-Path $private $stage
New-Item -ItemType Directory -Path "$dir/clicked" -Force | Out-Null
python -B scripts/issue194/observations.py $primary $alternate --reader $source --out "$dir/obs" @flags
$approval = "$dir/obs/decisions.json"
python -B scripts/issue194/native.py $alternate --reader $source --out "$dir/lib" --evidence $approval
$palette = "$dir/lib/palette.json"
$common = @('--archive', $alternate, '--source-reader', $source, '--evidence', $approval, '--library', $palette, '--exe', $exe, '--reader', $read)
$env:QA194_NATIVE_PALETTE = $palette
$env:QA194_CLICK_OUTPUT = "$dir/clicked"
cargo test --offline --locked --lib native_palette_194_click_and_edit -- --ignored --nocapture --test-threads=1 *> "$dir/native-click.log"
if ($LASTEXITCODE) { throw '卡片点击失败' }
Remove-Item Env:QA194_NATIVE_PALETTE,Env:QA194_CLICK_OUTPUT
python -B scripts/issue194/reopen_clicked.py @common --clicked "$dir/clicked" --out "$dir/reopen" --tolerance-mm $precision @flags
python -B scripts/issue194/desktop.py @common --out "$dir/desktop" --tolerance-mm $precision @flags
if ($stage -eq 'pilot') {
    python -B scripts/issue194/controls.py @common --out "$dir/controls"
}
~~~

扩批后生成只读图册和清册。独立读回默认核对 G2-0，其他规格必须显式指定 --expect。省略来源参数时 source_checked 为 false。纯图纸检查始终返回 gui_verified=false，实窗和控件检查另有回执。

~~~powershell
python -B scripts/issue194/catalogue.py $primary --reader $source --receipts "$private/five/desktop/receipt.json" --out "$private/library"
python -B scripts/issue194/readback.py --archive $alternate --source-reader $source --evidence "$private/pilot/obs/decisions.json" --library "$private/pilot/lib/palette.json" --reader $read --tolerance-mm $precision --expect G2-0 "$private/pilot/clicked/G2-0.dwg" "$private/pilot/reopen/G2-0/resaved.dwg"
~~~

原版目录侧和备份侧的独立历史记录可另用 port_review.py 的 --catalog 和 --backup 校核。两份同内容归档不能充作两份独立的原版观察。人工分批清册审核使用 catalog.py --reviews，未填写的草稿保持待核。所有原件、截图、图纸、私有配置和清册均留在授权环境，严禁随代码推送。

需要手工打开本地候选时，使用 native.py 的 --launch 参数重新核对原件并仅向该进程传递可选库。正式桌面发布仍由仓库唯一构建脚本另行处理。
