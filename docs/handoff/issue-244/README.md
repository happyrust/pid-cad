# #244 清管三通和压力表根部阀合成复验

**OPEN** · 桌面基准 `1b60574dc4f76f748c7fb6d46f357190ba04653d` · [专项测试](../../../scripts/sppid/test_issue244_specialty.py) · [上轮实物交接](../issue-241/README.md) · [原单](https://github.com/happyrust/pid-cad/issues/244)

## 本轮范围与实测

只用新生成的毫米制 DXF。取[既有识别单测](../../../src/io/pid_convert/legacy_headers.rs#L944)的两种图形，将三通上臂和根部阀下端用一条 26 mm 直线相连。三条工艺线均远长于 2 mm，给每条线同一个合成管号以满足[散线筛选](../../../src/io/pid_pipes.rs#L441)。表圈与根部阀之间的 1 mm 短杆在本例只定位仪表。这里不裁定真实仪表侧、管线归属或工程开口。

| 观察层 | 本例独立预期 |
|---|---|
| 原图 | 同号表项与图内标记分开。三通十笔阶梯轮廓和左、右、上三臂，根部阀四笔交叉体与上下杆。正反画线、反转实体次序都要回到原句柄。 |
| 识别 | 三通 3 口、根部阀 2 口。逐个核对类别、轮廓成员、锚点、三通标签句柄、表圈位号和三根原线。 |
| 作者表 | 三通的左、右、上按本夹具的识别顺序取 1、2、3。根部阀下口 1 占用，上口 2 空。四个引用须回指同一原线、物理端和相应管路。两端互换时引用须随端点走。 |
| XML | 三条连接器，三通占三个不同端，根部阀下口与三通共用一段的相反两端。Tap、普通网络分接点和自环不能代替。三通 XML 端号按集合核查，单靠 XML 无法认定左右臂或恢复几何。 |

先红后绿。仅查互引时，左右连同回链互换、共用段与两端同步删除两例未拦截。随后确认十笔计数漏掉底边短缺和重复替代，互引也不能证明管件与段同宿主。上述两批初检分别为 2 失败 / 15 通过和 3 失败 / 28 通过。新增约束仅用于本单合成测试，原有共享核验器保持原样。

Python 3.13、pytest 9.2、ezdxf 1.4.5。最终两轮每轮 **81 通过**，含本单 34 项和相邻模块 47 项。逐项清单一致。包含缺臂、同向争用、内向线、错桥、横穿、短线和斜引线、断回链、重占端口、同数错绑、四端与内部线竞争。正反两份 DXF 由 ezdxf 写入合成分块 XRecord 后重新打开，独读几何与表。测试中的识别结果、作者记录和两路 XML 均为人工构造的对照数据。没有运行 Rust、产品保存冷开、真实图或原厂验证。

## 轻量复跑

在本提交的独立树根目录，使用已有 pytest、ezdxf 和本项目的 Python 依赖。每轮用全新独占临时目录，禁用字节码和 pytest 缓存，确认本单没有因缺少 ezdxf 跳过。

```powershell
Get-PSDrive -Name D,E
$tests = 'test_issue244_specialty test_first_sheet_components test_first_sheet_branches test_first_sheet_ports test_first_sheet_stages test_first_sheet_trace test_first_sheet_source'.Split(' ') | ForEach-Object { "scripts/sppid/$_.py" }
python -B -X utf8 -m pytest --confcutdir=scripts/sppid -p no:cacheprovider -q -rA --tb=short @tests
```

## 供 #195 排队的产品对照

队列释放且主树空间、进程、锁和 metadata 条件满足后，在同版独立树根目录按主树 AGENTS 和缓存脚本操作。沿用原池模式，脚本自带锁。每次先查盘并核上一步退出码。有同版已核探针可直接复用。保留独立程序副本、版本和校验值，不能凭池内同名文件认版。

```powershell
$build = Join-Path (Split-Path -Parent (git rev-parse --path-format=absolute --git-common-dir)) 'scripts/autopid-cargo.ps1'
Get-PSDrive -Name D,E
& $build plan
Get-PSDrive -Name D,E
& $build test --lib a_tagged_specialty_tee_requires_a_complete_outline_and_three_axial_strokes
Get-PSDrive -Name D,E
& $build test --lib a_pressure_gauge_root_valve_needs_a_crossed_body_and_both_stems
Get-PSDrive -Name D,E
& $build build --example pid_first_stage
```

两项筛选各须实际命中一个测试。以下使用[现有 pair 探针](../../../examples/pid_first_stage.rs)在内存中直出、升格及作者再导出。先设 `$probe` 为核过版本的独立程序绝对路径，`$out` 为本轮独占目录下不存在的子目录。正画传 0，换全新目录再传 1 反画。仅允许此处生成的合成输入。

```powershell
Get-PSDrive -Name D,E
@'
from pathlib import Path
import hashlib, json, subprocess, sys
sys.path.insert(0, str(Path("scripts/sppid").resolve()))
import test_issue244_specialty as case

exe, out = Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve()
out.mkdir()
path = out / "case.dxf"
ids = case.draw(path, reverse=bool(int(sys.argv[3])))
before = case.check_source(path, ids)
source_hash = hashlib.sha256(path.read_bytes()).hexdigest()
(out / "source.json").write_text(json.dumps(ids), encoding="utf-8")
with (out / "pair.json").open("xb") as stdout, (out / "stderr.txt").open("xb") as stderr:
    result = subprocess.run([str(exe), "pair", str(path)], cwd=out,
                            stdout=stdout, stderr=stderr, timeout=90)
result.check_returncode()
if hashlib.sha256(path.read_bytes()).hexdigest() != source_hash or case.check_source(path, ids) != before:
    raise ValueError("source changed")
issues = case.check_pair(json.loads((out / "pair.json").read_bytes()), ids)
(out / "issues.json").write_text(json.dumps(issues), encoding="utf-8")
print(sorted(issues))
sys.exit(int(bool(issues)))
'@ | python -B -X utf8 - "$probe" "$out" 0
```

保留每例原始输出及退出码。运行异常、缺输出或识别和直出对照失败时先查入口与输入，不能据此判升格。生成 `issues.json` 后，空对象仅表示四项合成检查通过。有差异返回 1，按 `recognition`、`direct`、`table`、`author` 分列。原始 JSON 另核每个主体的实际口数与每条回链。即使重导还原了 XML 也必须独查作者表。探针没有保存再冷开产品 CAD。

## 交接边界

基准源码中，直出[沿用识别端口](../../../src/io/pid_convert/export.rs#L1284)。升格[取阀面或块放置点](../../../src/io/pid_convert/promote.rs#L879)，[候选管件限制为至多两口](../../../src/io/pid_convert/promote_ownership.rs#L167)，[落表枚举双口](../../../src/io/pid_convert/promote_ownership.rs#L463)。再导出还要经过[散线管件端面复核](../../../src/io/pid_convert/promote_ownership.rs#L791)。这些是待同版验证的分界点。若识别、直出正确而表缺口，先查升格。若表完整而重导缺口，查作者导出绑定。保留首错交原维护者，禁止按数字补口或降阈值。

历史三通 3→0、根部阀 1→0 和网络分接 6→5 仍分列待验。四端与内部线竞争不得推定为三通。真实归属等同版授权证据和工艺裁定，保留 #264、#283、#183 原分工。由 #195 决定后续集成和验收。回退只撤本单测试与本页，保留原始失败及两轮记录。

## 宿主与材料身份补验

承接 `fd00c3ff4` 的 34 项。DXF 正反画的几何、文字和句柄生成顺序不变。沿用上面的 pair 操作，在新提交执行检查。若已有旧版探针输出，只需确认构建来源、合成输入、方向和句柄清单完全匹配，回读两份原始 JSON 即可。不得覆盖前版回执。

- 独立读取三处可见管号、位置和方向。校对三通、根部阀、表圈和三根工艺线的句柄，避免其他符号从锚点、成员或标注字段重复认领。符号自身的锚点可以同时是成员。
- 本合成输入的三条线同号。按[升格分组和宿主建立](../../../src/io/pid_convert/promote_ownership.rs#L338)及[拓扑表登记](../../../src/pid/topology.rs#L418)，核一条管线、一条管路、三个原段及两个管件。逐段和逐端互查，核管路回指、段清单和两个独立宿主句柄。管路编号按引用核对，段序和画线方向可变。这里的单管路约束仅适用于此合成输入。
- 两路 XML 各查一次对象和关系 UID、三条 [PipingConnectors 关系](../../../src/io/pid_publish/relations.rs#L232)、管号和统计数。按[清单取值顺序](../../../src/io/pid_convert/bom.rs#L300)核三通和管线的非空 ItemTag，拒绝名称正确但材料位号冲突或归一后消失。允许管号带毫米单位，其他类别同名但 UID 独立可通过。
- 上述补验只核对投影。作者表中的宿主句柄不能证明 CAD 中的隐藏标记已保存。XML 身份检查不能证明实际材料表计数或管件工程分类。仍需独立回读产品保存件、清单和两种授权输入的逐端记录。

三次初检依次为 9 失败 / 34 通过、12 失败 / 34 通过、2 失败 / 46 通过。前两次用例清单不同，取证脚本拒绝将它们并作双轮，已分别核对原始失败。最终按同版复验两轮，每轮 **118 通过，0 失败，0 跳过**。其中专项 48 项，比前版增加 14 项，相邻 70 项。复跑时在前文七个模块之外加上以下三个模块，每次先查空间并使用新的独占临时目录。

```powershell
$tests += 'test_first_sheet_matrix test_first_sheet_equipment test_first_sheet_alignment'.Split(' ') | ForEach-Object { "scripts/sppid/$_.py" }
Get-PSDrive -Name D,E
python -B -X utf8 -m pytest --confcutdir=scripts/sppid -p no:cacheprovider -q -rA --tb=short @tests
```

历史 `8dc139d24` 的 40 套旧记录经本机回读。24 套直出与编辑对照为三通 3 端、根部阀 1 端、网络 6 处，16 套无改号升格与冷开为 0、0、5。八组均见四个原段仍在、四端回链缺失。消失的网络点有四端与一条内部线竞争，其中两段几何重合、句柄不同、方向相反。保留工艺裁定，不能据此增加分支。历史输入不同于本轮合成输入，旧记录不计为本版实测。

本次只增加离线测试及本页。未启动产品构建。#195 统一安排产品 pair 及同版集成门禁。两方向分别保存识别、直出、作者表、再导出和每一步失败。图面已识别但表只声明两口时，按升格缺口交接，不能由 XML 计数补签。真实两轮、分支归属、清单、冷开及独立签收未齐前保持 OPEN。单独撤掉本次增量可恢复前版 34 项。
