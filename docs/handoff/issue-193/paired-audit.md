# 阶段一 #193｜DWG、DXF 双路复验工具

**这是给开发/复验人员的离线源代码包，不是首图交付图，不是 Smart P&ID 插件。无需在原版虚拟机执行。**
当前只验证了公开旧基线下的检测能力。原图、手绘资料、正式工程、站点和账户均不随包分发。真实工程在已获准的本机独立工作目录中处理，输出也只留本机。不要把带路径、图号、属性、位号或文件内容的报告上传到 GitHub。

## 已验证 / 仍待核

- 已验证（公开合成）：6 类图 × 2 种图层表设置，12 对 DWG/DXF 使用真实 CLI 单独输出。24 份 PID 共 188 条 XML 表示通过二进制图形及 ModelID / DrawingID 核对，48 份 XML 通过仓库独立格式检查，22 个反例被拦截。详见 checks.json。
- 已发现：12 对 Data、Meta 和 UDA 对照一致，但其中 4 对画面不同。framed 的 LINE 数 DWG/DXF 为 3/5，exploded 为 14/16；TEXT 分别为 6/6、9/9，文字内容相同。两类图的直线位置和其他几何也有变化，不能仅数图元或对 XML 摘要。其余 8 对 PID 原始字节不同，仅定位到 CFB 第一个目录扇区的 JSite 时间字段；未改原件，未认可任意其他字节差异。
- 使用两种只读 XML 参照样本分别验证当前与 A01 表示关系方向；这些参照不与夹具同图，**不是**工程准确率依据。公开烟测使用含残留对象的公开 A01 种子，故只检验工具。正式案例模式拒绝该种子。
- 未验证：最新 Windows 候选、指定工程首图、位号真实性、管嘴实际接线、原生编辑及 SPF 接收。两路相同不表示两路都对，本工具不会推荐获胜格式、自动补写属性或签发。Smart P&ID 受管入项与发布/接收按独立事项核验。

## 运行条件

在可信的 PID-CAD **隔离副本**中，使用受控依赖、已核准的空白种子和原生符号目录。只用仓库提供的脚本及 CLI；本包不含可执行文件、第三方字体或 CAD 图。Python 3.10+（实测 3.12）、PyMuPDF 1.26.6、Pillow 13.0.0。Rust 探针使用项目锁定的 pid-parse 和 serde_json。若依赖或版本不同，先验证兼容，不要以旧工具冒充新版。

1. 本交接分支已将探针注册在 examples/pid193_probe.rs，不再复制文件。
2. 在依赖已就绪的隔离副本执行：cargo build --locked --offline --example pid193_probe --example pid_convert 。使用与待测版一致的 profile 和 feature；Release 则增加 --release 并改用 target/release/examples。实测 Linux 使用同一已构建的依赖链接探针，并未在 Windows 验证构建。
3. 准备本机受控字体目录。字体须具备嵌入权限并与导出器实际支持的格式匹配；仅改扩展名无效。云端原替代字体有 CFF 冒充 TrueType 的渲染告警，换用合成样本专用 TrueType 测试字形后重跑；测试字体不是项目字体。渲染器警告将触发待核。
4. 在隔离工作区按以下参数调用（尖括号为本机参数，**不得照抄占位符**）。原始 DWG 与 DXF 使用同一文件主名，输出目录必须不存在、上级已存在。空白种子的可信 SHA-256 来自预先核准的记录，而不是临时对未知文件计算后放行。禁止把 TestPlant、test01、用户手绘件、工程图或正在编辑的文件当种子。不要指向正式项目或共享工程目录。

~~~text
python pair193.py compare --exe "<可信 pid_convert 路径>" --probe "<同版 pid193_probe 路径>" --xml-check "<隔离副本>/scripts/sppid/xml_spec_check.py" --dwg "<原图>.dwg" --dxf "<原图>.dxf" --plant "<离线验收标识>" --seed "<已核准空白种子>.pid" --blank-seed-sha256 "<独立记录的 64 位小写摘要>" --fonts "<字体目录>" --sym-dir "<已核准的原生符号目录>" --class-map "<已核准映射.json>" --reference-data "<手绘参照>_Data.xml" --receiver "<待复验设备位号>" --out "<新的本机隔离目录>"
~~~

若已证明待测版使用内置映射/符号而非外部资源，可省对应选项；应在本机记录理由。该命令走标准 pid_convert 路径。若新版需要专用审定转换入口，应先按新版校准命令，不能将普通直出充当审定转换。输入、程序、映射、字体和资源目录做批次前后指纹检查。新建临时目录分别放两份原图副本，不读取同目录的旁路 XML；手绘 Data 仅供后置比对，不传入转换器。不连接数据库，不导入、覆盖或登记任何原版项目，也不要求虚拟机导出 XML。工具不能代替受管系统隔离、代码签名、依赖安全验证或人工核查种子来源。

## 如何读结果

- 先看 index.html，再看 report.json 下 differences 和 routes.dwg / routes.dxf。每路 out/ 保留 PID、PDF、Data、Meta、Coverage，另有 summary.json。根据实际检测结果生成 dwg.png、dxf.png 和可选 different.png（红色代表同尺度像素差异，不表示哪一路正确）。
- 退出码 0：未发现未解释的两路差异，**仍须看 review**；3：比较已完成，有差异或渲染待核；2：证据不全、格式不支持、输入异常或校验失败，不得视为通过。失败目录保留，重新运行使用新目录。
- 核对顺序：文档标识、版本关系、文件名及计数 → 逐条表示、UID、OID 和二进制属性行 → 管段双端/单端/无端、管道元件口径与型号、收球筒与管嘴关联、信号端点 → 手绘差异。Name 匹配只能作线索，不等于 Item Tag。only_reference/only_platform 仅说明参照差异，不直接认定漏识或误识；一名多物、同名异类、无名项都需核实。不用手绘数据反填原图转换。
- 复查每路 review 的 check_component_fields、check_vessel_nozzle_links、missing_one_end、no_end_links、check_nominal_diameter、no_signal_connectors_observed_not_a_pass 等。单端可能是开放边界，口径变化也可能是正常变径。无证据不猜。
- 手动判定表建议一行对应一个原图对象：原图定位、预期类型及位号、DWG 输出 UID 和结论、DXF 输出 UID 和结论、参照差异、裁决依据。用同一组已裁决对象作分母，单列错识、漏识与多识；未裁决不得算对，按有效证据比较优劣。工具不替代原图人工定位、参照拓扑重建或原生工程判定。
- 保存程序打印的 manifest SHA-256 到独立可信记录。之后执行 python pair193.py verify "<输出目录>" "<先前记录的摘要>"，确认未改动。该步骤只证明字节未变，不是签名，也不代表图纸正确。报告包含工程细节，仅限授权本机阅读。

## 复跑公开回归

1. 使用 checks.json 中标明的公开基线，仅在**可丢弃的临时副本**中，将 generate_synthetic_tail.rs 的内容追加到已注册的 tests/pid_legend.rs 末尾。不要修改正在使用的工作树。该基线关闭了测试自动发现，不能仅新建未注册的测试文件。设置 QA_DIR 为一个不存在的新目录（绝对路径），执行 cargo test --locked --offline --test pid_legend layer_table_ab -- --exact 。仅运行这一个纯合成用例，不运行项目的工程图测试。
2. 从新目录选取例如 piped_false.dwg、piped_false.dxf，将隔离副本分别命名为 piped.dwg、piped.dxf；其他组同理。在上文 compare 命令中，替换为这对输入，使用 --public-smoke --plant QA01，种子仅可为公开 pid-parse/test-file/export-test/publish-data/A01/A01.pid，不带 --blank-seed-sha256、--sym-dir、--class-map。可使用同一公开目录下的 A01 或 DWG-0202GP06-01 的对应 _Data.xml 作为参照解析夹具。测试指定 --receiver TD-0201。每组使用独立的新输出目录；需要合法可嵌入且被该导出器接受的字体。不同机器字体与日期可改变像素统计或摘要，不要硬套测试摘要。
3. 对 piped 与 framed 两组运行：python test_pair193.py "<piped 结果目录>" "<framed 结果目录>" "<探针路径>" 。反例仅操作临时副本。原始两组目录必须完整，framed 应呈现 XML 同而画面不同的反例；如果将来正式修复此差异，需重新选择负控，不能把旧差异固定为产品要求。

**限制**：报告检查已实现的 13 类 Sheet 图元和元数据，不是全部二进制流；不能证明所有样式、内部符号细节、文字可读性或图纸模型都正确。PDF 按最长边 3000 像素渲染，另用独立渲染器复查了本次公开回归。未知数据结构按失败或待核处理。不要运行不受信任的程序、脚本或工程文件。
