# 阶段一 #193 单图转换与复验

## 适用范围

在独立的本机工作目录中，对同一张原始 DWG 和 DXF 分别运行转换器。报告包含图号、属性、位号及原始工程细节，仅限获准的本机使用。GitHub 只记录脱敏读数。原版项目内编辑与重开归 #183，发布与目标接收归 #184、#192。

## 公开回归

从仓库根目录运行。按 CI 依赖定义准备 iced、cryoglyph、bevy 及锁定的 pid-parse。使用同一工具链、配置和构建目录生成两个调试程序。Python 需要 3.10 以上、PyMuPDF 和 Pillow。Windows 复跑使用 Python 3.12.10、PyMuPDF 1.27.2.3、Pillow 12.2.0。字体必须有嵌入权限且格式受导出器支持。

下列 PowerShell 命令需要预先设置三个环境变量。QA_ROOT 指向已存在的独立空目录，PID_QA_FONTS 指向字体目录，PID_QA_A01 指向锁定 pid-parse 的 test-file/export-test/publish-data/A01/A01.pid。请为每次复跑选择新目录。

~~~powershell
$env:RUST_MIN_STACK = '67108864'
$env:ICED_TEST_BACKEND = 'tiny-skia'
$env:QA_DIR = Join-Path $env:QA_ROOT 'fixtures'
cargo build --offline --locked --example pid193_probe --example pid_convert
if ($LASTEXITCODE) { throw 'build failed' }
cargo.exe test --offline --locked --test pid_legend layer_table_ab -- --exact --ignored
if ($LASTEXITCODE -or (Get-ChildItem -LiteralPath $env:QA_DIR -File).Count -ne 24) { throw 'fixture generation failed' }
python -B docs/handoff/issue-193/public_regression.py --fixtures $env:QA_DIR --exe target/debug/examples/pid_convert.exe --probe target/debug/examples/pid193_probe.exe --seed $env:PID_QA_A01 --fonts $env:PID_QA_FONTS --out (Join-Path $env:QA_ROOT 'matrix')
~~~

如果本机包装器吞掉测试参数，使用同一工具链的 cargo test --offline --locked --test pid_legend --no-run，再对输出中列出的测试程序执行 --exact --ignored layer_table_ab。确认只运行了一个生成测试，且生成了 24 份可重开的合成图。

六类样例各使用原图层表和补全图层表。每对独立比较、复核清单，再在临时副本上执行 22 个反例。results.json 列出每组的绑定数、直线数、XML 一致性、PDF 差异、容器差异和清单摘要。额外的几何反例只移动已读出的线段端点，验证即使 XML 相同也能查出图形变化。历史 Linux 读数见 checks.json。旧基线 framed 和 exploded 各有两对几何差异，不把旧差异固定成产品要求。A01 带残留模型关联，只用于公开合成样例。

## 指定首图

冻结获准的同版原图、运行程序及探针、识别规则、原生符号、字体、映射、导出参数和独立核准的空白种子摘要。两种原图分目录、同主名，不能用手绘图或其导出件替代。不要从候选种子现场计算摘要作为核准依据。核实手绘对照和原图的版本对应关系后，手绘 Data 仅用于生成后的差异表。原图副本分别放在各自的临时目录中，转换器不会收到对照文件路径。

~~~text
python -B docs/handoff/issue-193/pair193.py compare --repeat --exe "<同版 pid_convert>" --probe "<同版 pid193_probe>" --xml-check "scripts/sppid/xml_spec_check.py" --dwg "<原图目录一>/首图.dwg" --dxf "<原图目录二>/首图.dxf" --plant "<离线验收标识>" --seed "<核准空白模板>.pid" --blank-seed-sha256 "<独立核准的64位小写摘要>" --fonts "<字体目录>" --sym-dir "<核准原生符号目录>" --class-map "<核准映射.json>" --reference-data "<手绘对照>_Data.xml" --receiver "<目标设备位号>" --out "<尚不存在的本机输出目录>"
~~~

如已证实候选使用内置映射或符号，才可省略对应选项并在本地说明原因。默认执行普通直出。对明确确认为新建的收球筒，在上面的 compare 命令中额外传 --reviewed-new-receiver，另选新目录。转换器会收到 --reviewed-new-receiver 和 --receiver 指定的同一位号。必须同时有唯一设备表说明、图面位号、完整筒体轮廓和对应的新建目录变体。只允许单图加空白模板、原生符号和输出摘要，禁止批量套用、叠加外表或混用普通与审定回执。检查两轮 report.json 的 reviewed_new_receiver、设备状态及位号，另与普通直出对比。筒体图形和短接管线的对齐不证明管嘴或信号连接成立。工程模式拒绝 A01，禁止以 --public-smoke 代替工程验证。

## 阅读结果与复核

- 两轮分别生成 run-1 和 run-2，每轮的 dwg/out、dxf/out 各有 PID、Data、Meta、PDF、Coverage。index.html 用于查看，report.json 记录逐条图形、工程对象、拓扑和参照差异。repeat.json 记录每轮清单摘要、两路差异和同一路跨轮变化。
- 独立保存终端打印的每轮 manifest SHA-256 和 repeat SHA-256。之后对每轮执行 python -B docs/handoff/issue-193/pair193.py verify "<单轮目录>" "<该轮先前保存的摘要>"。清单只验证文件完整性。
- 退出 2 表示阻断，保留失败目录并在新目录补测。退出 3 表示比较已完成且存在差异或渲染待核。退出 0 仍需逐项复核工程关系。只有严格定位到 JSite 目录时间字段的 PID 差异可单独归类。探针覆盖 13 类 Sheet 图元与动态属性，PDF 按最长边 3000 像素渲染。
- 先检查收球筒和管嘴、相邻管号归属，再核阀门两端、信号端点、关键管段与页间连接符。用原图定位、预期类型与位号、两路 UID 和判定、手绘疑点、依据逐行登记。名称、轮廓相接、同数量均不能证明连接。单端可能是开放边界，缺少逻辑端口时保持待核。
- 在同一批已裁决对象上比较正确、错识、漏识，另列额外识别和待核。证据不足时保留两种输入，不自动推荐格式或签发工程验收。

## 工程核对表与一页结论

使用 compare --repeat 打印的独立摘要复核两轮结果。核对表与结论放在两轮输出目录之外，每次选择新文件名。

~~~text
python -B docs/handoff/issue-193/pair193.py verify-repeat "<双轮目录>" "<repeat SHA-256>"
python -B docs/handoff/issue-193/review193.py "<双轮目录>" "<repeat SHA-256>" --out "<本机核对表.json>"
python -B docs/handoff/issue-193/review193.py "<双轮目录>" "<repeat SHA-256>" --decisions "<本机核对表.json>" --out "<本机结论.md>"
~~~

核对表中的 candidates 和 review 来自首轮产物。对照原图逐项填写 items，使用原图定位作为唯一键。每个物件或连接关系单独一行，关联的端点使用对应的关系 UID。同一对象的位号和属性合并到该对象的判定依据中。不得将手绘件、名称匹配或自动候选列表直接视为原图清单。

~~~json
{
  "source": "原图位置或唯一索引",
  "expected": "预期类别、位号、属性或端点关系",
  "reference": "与手绘成果的差异或疑点",
  "evidence": "原图依据与复核理由",
  "dwg": {"uid": "", "status": "pending"},
  "dxf": {"uid": "", "status": "pending"}
}
~~~

correct、wrong 须填写本路成果的 UID。missed 留空，pending 表示证据不足。任一路待核时该项从两路共同分母中排除。额外识别在 extras 中单列，每条填写 route（dwg 或 dxf）、uid 和 evidence。结论生成时再次验证批次、UID 归属与证据。退出 3 代表仍有缺陷、待核项、未归项或差异，退出 2 代表输入或证据不合要求。即使退出 0，仍须复查原图清单是否完整。该工具不自动关单。

按 #240 分开看两种统计。第一张表只比较双方都裁决过的原图项，第二张表分别保留 DWG、DXF 单路的判定。核对器从封存报告读取业务候选，列出未在原图项或额外识别中说明去向的 UID。未归项只提示补核，不能直接算成多识。已关联但待核的 UID 不再重复计入未归项。内部关系、表示和辅助记录不按业务候选计数，仍须独立核对连接。仅以同版、同格式且已单独验收的首图证据扩测相应项目。其他缺陷只暂停受影响项及直接依赖，退出码不授予交付或扩测资格。

## 首图连接核对（#241–#245）

运行上述 `compare --repeat`，核对每次 `index.html` 中按输入分列的工程问题。明细位于 `report.json` 的 `routes.dwg` 和 `routes.dxf`。先核验两个封存批次，再按原图位置对照。复验工具不会把手绘件交给转换器。

- `topology.valve_end_review` 仅列有明确球阀、截止阀型号的管件。从 PID 图形 OID 和 XML 表示定位，顺着端口、管段、管段端序查到管线。逐端检查阀、端口与管段的公称口径。英制 NPS 与公制 DN 使用已列出的公称规格对应表，缺单位、超出表或缺值须人工判断。端序不能推断阀门左右侧。跨管线或口径冲突要查原图管号、支路与变径位置。没有关系记录的端不能直接判为漏接。
- 显式审定的 `coverage.receiver_review` 只记录已审定水平筒体上的几何候选。按原图坐标及图元句柄回查筒壁、外向短接、两道居中等宽法兰和管侧外接线。外接线缺失或竞争时保留数量且不给唯一句柄。入口另核，普通模式不借用审定结果。核对候选不新增管口、材料或连接。
- `topology.branch_review` 分列网络分支点及其管段端。三条不同管段只构成三路候选。实物三通、根部阀还需独立图形、支路和管号依据。
- `topology.segments.Signal` 和 `reference.signal_evidence.rows` 分别列平台与手绘的两端、宿主、分接、方向原值。缺端和分接分开，通用分支点仅允许作信号第二端。端序不能推断流向，回路与原图须独立核准。信号端口参与工艺关系须复核。仅有信号分接不能证明管嘴已接管。零输出不视为通过。

原图、图号、位号、句柄、原生资源和明细报告仅限授权本机。对外只记录汇总、覆盖范围、未决项和复验条件。


## 使用原厂关系定义复核

在本机对单图执行以下检查。首个参数可为审批可用的 PIDComponent.xml，或仅包含一份 04.02/PIDComponent.xml 的原生资料压缩包。后续参数可指定多份 Data XML。按参数顺序返回每份报告。

```powershell
python -B docs/handoff/issue-193/native_relations.py $schema $manual $direct $edited
```

工具只读解析指定 XML，不执行安装程序或宏。它从 Realizes 与 Implies 获得对象支持的接口，逐条检查关系类型、对象身份、端点接口、重复关系及每侧数量上限。若两份定义的主次版本不同，检查失败。同一系列的小版本差异由 exact_schema_version 单列。缺少关系、工程归属、实际流向和原厂接收仍需独立验收。

记录工艺和信号的起点、终点与分接数量。具备工艺连接接口的信号端口可以参与工艺连接。端号本身不能证明流向。手绘参照仅作核对，不能补入自动成果。提交时只保留合成用例，原件、通信信息、项目内容和详细回执留在本机。
