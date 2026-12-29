# #240 核验复跑说明

仅适用于已授权、已隔离的本轮首图及已接触开发集。原图、手绘和所有报告保持本机私有。仓库只收核验代码、合成反例、读数和脱敏表。下面的变量由授权操作者在隔离进程中提供，所有输出指向不存在的新文件或新目录。不要把实际参数、摘要、图号、路径、句柄、工程标识或错误原文发至外部。

## 同版与次序

锁定候选 `f0a141d70`，本线仅加示例探针、核验脚本和资料。主树 main 较旧，不作为本轮运行程序。遵循主树 AGENTS 的磁盘、锁、缓存与清理要求。每批前后用 `Get-PSDrive -Name D,E`，D 小于 20 GiB 暂停大任务。专属 E 盘目标目录须由同环境 `cargo metadata --frozen --no-deps --format-version 1` 核实。优先复用已核程序，冷编译先查进程并独占指定 full-build.lock 至进程退出。保留锁文件。

本轮 Rust 1.102.0-nightly，Python 3.13.17，pytest 9.2.0，ezdxf 1.4.5，另用 PyMuPDF 检查单页非空、olefile 对照手绘。本地编译使用 dev、关闭调试信息、4 个作业。以下构建命令只能在上述条件成立时执行。

```powershell
cargo build --offline --locked --example pid_convert --example pid193_probe --example pid_author_replay --example valve_candidates --example pid_first_promotion
```

1. #249 先核输入摘要、同版提交、双格式、重复与缺失，#250 对照两次独立准备清单。冻结清单只使用已核的母图、首图和开发图幅条目。下例中的表为同一提交的 #285 分幅表。两次准备均使用 `pid_convert <母图隔离目录> --split-sheets --sheet-workspace <全新工作区> --derived-dxf --prepare-only --out <未用输出目录>`。此步骤不发起全图集正式导出。

```powershell
$table = 'docs/handoff/issue-285/batch-b.csv'
python -B scripts/sppid/first_sheet_inputs.py $freeze $table $commit
python -B scripts/sppid/first_sheet_split.py $freeze $table $commit $masters $plan1 $plan2 $counts
```

2. #254 在看候选或手绘前用独立读取路径冻结 DXF。再对两格式各用 `valve_candidates raw` 取原图记录，按可比句柄核对。保留源文件、独立判读、读取器版本和收据。随后才用 `valve_candidates candidates` 提取各格式的识别观察。

```powershell
python -B scripts/sppid/first_sheet_source.py $isolatedDxf $source
```

3. 同一次复验中使用相同种子、符号清单、字体、输入及绘图名称。设置进程内 `OCS_PID_SYM_LOCK`、`OCS_PID_SYM_LOCK_SHA256` 和 `PID_PLOT_FONTS`。普通模式不带审定参数，审定模式使用同一经核设备位号。按下表各运行两轮，分别隔离 DWG、DXF、普通、审定及各路径。同一输入经只读副本传递。每组都要重新验证版本、输出及退出码。

| 路径 | 命令参数和产物 |
|---|---|
| direct | `pid_convert <cad> --plant <隔离项目> --out <新目录> --seed-pid <seed> --sym-dir <symbols> --summary-json <新收据> --verify-plot`，审定加 `--reviewed-new-receiver <设备>` |
| promoted、reopened | `pid_first_promotion <cad> <seed> <symbols> <全新目录> [设备]`，先导出，再在副本检查重复升格新增为零，保存未改号 CAD，重新加载后导出第二套 |
| edit | `pid_author_replay <cad> <seed> <symbols> <全新目录> <旧号> <新号> [设备]`，V01 单改合法后缀 |
| working | 同上，在第一个位置加 `--working-copy`，换 V02 单改合法后缀。非法双后缀在独立目录验证拒绝且无交付物，不进 40 套 |

4. 每套先只复制 PID 到新的空目录，核实仅一件且字节相同。用下面第一条生成单文件快照，冻结摘要后再在原五件组执行第二条。独立核查原生属性、模型、标签和位置，随后才允许比较伴随文件及平台 `pid193_probe --import` 读数。同名错版、错号、无伴随重开及二进制负样本另存，不混入正例目录。

```powershell
python -B scripts/sppid/first_sheet_pid.py $soloPid $snapshot
python -B scripts/sppid/first_sheet_pid.py $bundlePid $snapshot --verify $plant --snapshot-sha256 $sealedSnapshot
python -B scripts/sppid/first_sheet_ports.py $source $snapshot $bundlePid $audit --source-sha256 $sealedSource --snapshot-sha256 $sealedSnapshot --plant $plant
```

第三条对审定组追加 `--reviewed`，改号组追加 `--edit <旧号> <新号>`。#242 对应原生端序与物理侧，#243 核管口，#244 核管件及分支，#251 按原图配准和逐臂比较。没有原图归属的 Tap 留在未分配项。

## 重放已封存的 40 套

本轮私有索引为 F 线各单的 P1-1228-R3 记录。#240 的 `final-m4-evidence.json` 将输入清单 `r3-matrix-input.json`、报告 `matrix-m4.json`、原图判断、五件组及独立快照关联。早期 `r3-strong.json` 对应 m2，保留历史。#249 保存两轮输入与原图对照，#250 保存两次准备结果，#242 留原始五件组，#243 留管口和入口，#244 留管件与支路，#251 留线路及手绘对照，#254 留按组隔离的单文件快照、标签、正反例和字段差异。

```powershell
python -B scripts/sppid/first_sheet_matrix.py $manifest $previouslySealedSha256 $newReport
```

仅传递核准的本地绝对路径。摘要取自前次冻结收据，不能用刚读到的内容自行替换。清单需要以下字段。

| 字段 | 约束 |
|---|---|
| reference | 本轮 Git 提交完整标识，须先与输入冻结及程序收据核对 |
| source | 独立判读收据，含 path 和 sha256 |
| recognition | dwg、dxf 各自的识别输出收据，格式同 source |
| cases | 40 行，round 取 1、2，fmt 取 dwg、dxf，mode 取 ordinary、reviewed，route 取上表五种，组合不得重复 |
| 每行实物 | pid 为五件目录内 PID 的绝对路径，plant 为隔离项目代号，files 为五个实际文件名到 SHA-256 的映射，snapshot 为独立冻结收据 |
| edit | 仅两种单改号路径给出旧号和新号的二元数组。同一路径跨轮固定，两条路径改不同的阀 |

退出码 0 仅代表执行完成。看 `summary` 的重复性和相对直出的差异，再看 `results` 中的 `alignment.rows`、`audit.unresolved`、`branch_arms`、`versus_direct.changes.network`、`parts`、`source_rows` 和 `issues`。同一路径的两轮双格式逐件应相同。升格与冷开各组应逐件相同。不同路径不能只按文件数判通过，必须逐项处理与原图或对照不符的事实。工程批准字段始终保持 false。

## 合成反例和相关回归

```powershell
$focus = @(Get-ChildItem -LiteralPath scripts/sppid -Filter 'test_first_sheet_*.py' -File | ForEach-Object { $_.FullName })
$related = @('pair193_replay','verify_split_exports','verify_sheet_trials','freeze_sheet_corpus','phase1_network_audit','compare_network_runs','audit_first_valves','pid_candidate','audit_valve_labels','verify_working_network') | ForEach-Object { "scripts/sppid/test_$_.py" }
Get-PSDrive -Name D,E
python -B -m pytest -p no:cacheprovider -q @focus @related
```

范围为新增 74 项和既有 421 项。共享全量测试、双 Clippy 及同版集成回归由 #195 统一执行。该命令不会打开原始工程文件或触发原厂程序。
