# #184 业主 SPF 文件发布候选

## 使用范围

此版本用于 P01 的 Oracle 备份和带同版 Oracle 数据及 Map 的单图。常规导出保留原有规则。已集成的构建仅在显式指定 `OwnerProfile` 时加载本地配置。候选不会修改原件、执行安装程序、调用 SPF 或发送文件。

参考 XML 仅用于验收。写出器只读取候选图、工程备份和经核实的本地配置。每份覆盖报告在 `owner_candidate.changes` 中记下规则、对象和原始值，保留在授权环境。运行器日志、原始表格、图名、UID 及实际目录也只保留在本机。

## 准备双仓候选

已集成的 pid-parse 固定提交为 b89a1ee862a4607422168d1a860b5a79b64d5147，同时支持第一轮和第二轮显式配置。使用已核对的非系统盘目录，所有命令在各自进程内指向本轮唯一的临时、构建、缓存和输出目录。先检查剩余空间、盘符和目录联接。以下 PowerShell 片段中的变量均为本机授权路径。`$platform` 与 `$parser` 对应两个独立 Git 工作树，`$paired` 是未使用的新目录，旁边需要已准备的 iced、bevy 和 cryoglyph。平台正常构建已固定该远程提交，无需额外编译开关。以下临时快照仅供验证尚未集成的依赖分支。

~~~powershell
$env:TEMP=$run
$env:TMP=$run
$env:TMPDIR=$run
$env:CARGO_TARGET_DIR=Join-Path $run 'target'
$env:CARGO_BUILD_BUILD_DIR=Join-Path $run 'build'
$env:PYTHONDONTWRITEBYTECODE='1'
$env:OCS_SPF_TEST_PID_PARSE=$parser
$env:RUST_MIN_STACK='67108864'
$env:ICED_TEST_BACKEND='tiny-skia'
if ([IO.Path]::GetTempPath().TrimEnd('\') -ne $run) { throw 'Unexpected temp' }
Set-Location -LiteralPath $parser
cargo build --offline --locked --bin pid_publish_xml
Set-Location -LiteralPath $platform
python -B scripts/sppid/prepare_owner_candidate.py --pid-parse $parser --out $paired
Set-Location -LiteralPath $paired
cargo metadata --offline --format-version 1 > (Join-Path $run 'candidate-metadata.json')
cargo test --offline --locked --lib pidbackupexport
~~~

全库协作测试在工作树的标准 target/debug 下找 ocs_collab_server.exe。若构建目录重定向，先从同版源码离线构建该调试服务，核对摘要后放到各自非系统盘工作树的标准调试目录，再分别串行跑全库测试。

仅在验证副本中更新离线锁文件。检查 metadata 中 pid-parse、pid-plot、hayro、hayro-interpret、hayro-syntax 和 lopdf 均来自同一候选目录，另一个 lopdf 0.39 仍为原依赖。不从此副本交付独立桌面 Release。

## 发布命令

把同目录的 `owner.example.json` 复制到私有配置目录，按实际位置填写三个路径。相对路径以 JSON 所在目录为准。使用安装介质 0402 组中的 EFSchema、PIDComponent 和 DocVersioningComponent。严禁用安装包的基础 Map 覆盖工程 Map。工程 Map 取自 RefData 804 中无日期后缀的 SPPIDDataMap.xml。配置限定软件样本 10.00.31.0023 对应的 04.02.17.01 规则。版本与 SHA-256 均锁定，错误配置、错厂和不匹配的原件必须停止。

- 在双仓平台中先打开获准的工程备份，再执行 `PIDBACKUPEXPORT Plant=P01 OwnerProfile="<配置文件>" "<全新目录>"`。
- 整包命令为 `pid_publish_xml <备份目录> --plant P01 --owner-profile <配置文件> --out-dir <全新目录>`。
- 单图命令为 `pid_publish_xml <图纸.pid> --plant P01 --oracle-exp <Export.dmp> --datamap <工程Map或804包> --owner-profile <配置文件> --out-dir <全新目录>`。
- 不指定候选参数时使用默认路径。不要混用输出目录。当前仅验证了本工程，配置匹配不证明现场实际加载了同一套文件。

## 双文件核查

准备原始目录和扩展目录两份只读视图。两份目录按同一相对路径顺序放置历史三件套。原目录 R024 含 NUL，保留隔离。扩展目录用同批完整 Data，原来的 PID 和 Meta 相同，其他 93 组三件套哈希相同。R001、R002 的 PID 与备份摘要不同，只作诊断。每次使用新的输出目录。配对以 DocUID 为主键，并复核文档、版本、修订及文件链。所有文件名与数据按项目内部资料保护。

~~~powershell
Set-Location -LiteralPath $platform
python -B scripts/sppid/owner_reconcile.py --reference $reference --candidate $candidate --backups $backupA $backupB --out $comparison
python -B scripts/sppid/owner_schema_check.py --config $config --reference $reference --levels (Join-Path $parser 'src/publish/codelist_values.rs') --backups $backupA $backupB --out $schemaReport
python -B scripts/sppid/owner_delta_check.py --reference $expanded --before $before --after $candidate --default $default --app $app
~~~

- 对账输出包含 `summary.json`、`sheets.csv`、`fields.csv`、`meta.csv`、`issues.csv`、`index.html` 及本机明细。严格保留管线 UID，关系身份和容器差异另计。按唯一管线名对齐只用于定位，额外比较管段挂接。原始字节和内容分别记录，无预先豁免。
- 对账退出 0 表示输入完整且比较项均一致，1 表示存在差异或隔离样本，2 表示没有可比较项或运行条件错误。Schema 核查遇未解析目标返回 1。历史结果始终保留 `ready_for_external_submission=false`。
- 增量检查要求完整扩展集。核对候选只改变已登记规则，原版注释关系和按唯一名称对齐后的管线挂接保持一致。对照默认模式和原基线，以及命令行和平台命令产生的全部 XML 原始字节。
- 业主候选不写空 OperFluidCode 产生的管线与关联。对于已锁定的工程 Map，SP_19 的 EE_ 扩展目标在标准 Schema 中均缺席，候选保留接口并省略流体属性。未映射条目仍按原逻辑处理。第一轮同名管线存在多个来源值时在覆盖报告记为 `mixed_source_unresolved`，不自动选择新值。只对在线仪表泄放压力的整数 .0 MPa 写法作格式修正。保留 MPag 和有效精度。

## 现场证据

原厂发布运行器必须从受管工程独立导出同一候选。预检的 publish 输出目录除原有回执和成对 XML 外，需保留现场实际的非空 `spf-publish.log` 和 `spf-evidence.json`。证据文件中 `source` 固定为 `SPPID_SPF`，`run_id` 为现场任务标识，`log_sha256` 绑定原始发布日志，`pids` 与 `outputs` 分别为全量输入 PID 文件名和全量输出 XML 文件名到 SHA-256 小写十六进制的映射。无证据时返回 2 并记录 `unverified_source`，不授予送测权限。日志真实性依赖受信任的现场运行器，测试构造的回执不能替代真机验收。

按 #185 的外部 Oracle 隔离恢复要求执行 #188 和 #192。保留 CONV-01 至 08、同图重发两次及升版后的真实证据。在业主批准前，UID、日期和路径变化均保留差异。外部平台回执单独签收。

## 第二轮配置与核验

将同目录的 `owner-v2.example.json` 复制到私有配置目录并填写三个实际路径，按上文的单图或整包命令显式选择。已集成的版本可直接运行。两版共用四项输入指纹和同一工程限定。第一轮参数和默认模式不变。

~~~powershell
python -B scripts/sppid/owner_delta_check.py --profile spf-owner-v2 --reference $expanded --before $before --after $candidate --default $default --app $app
~~~

- 第二轮在输出副本中按对象核对工程字段。正式位号只替换平台由两段标签拼出的临时名称。工程行存在且正式位号为空时省略该推导名称，缺行不处理。管段材料等级、序号按工程字段写出，图纸标签与工程表的冲突保留在本地覆盖记录。按 Map 重新检查可补齐的名称。容器内径只接受整毫米及其单个小数零的写法。
- 仅接纳同图、有效且表示类型与表示类都为 13 的唯一记录。仪表须能按符号库目录确定分类。AL32UTF8 仅在第二轮读取符号路径和注释正文，普通模式保持原判定。跨图、未分类、重复表示、无正数图形编号的记录不补。图形编号冲突阻断。已有管段仅在缺少图形表示且有唯一合格符号记录时补入表示，跳过间隙符号。核对器要求新增图形、模型和端口具有参考中的同一身份、属性及关系。
- 设备采用完整分级链判断空接口。机械设备间的从属关系要求工程类型为 3、两个端点都在设备表且均在当前图发布，按子件到母件核对。无类型的仪表关系不参与。核对器逐项核查设备变体、空接口变化、原有属性、参考顺序和关系标识。
- 管线所有管段须使用同一操作流体代码。仅在工程 Map 未给该代码指定目标、工程码表有唯一启用的上级约束且上级可映射时，按约束复核已有流体系统。不会按频次猜测。覆盖记录标明原值和新值。
- Meta 只允许 File 的 UID、FileComposition 的 UID 及其 UID1 同步改写。校验从基线重新推导这两个合成标识，拒绝跨图复用，并核对文档、修订、文件关系。日期、路径及其他内容原样比较。此检查只验证候选变更范围，原厂签发标识仍按差异处理。
- 先运行严格对账再检查变更范围。可用命令行候选和平台实际运行结果交叉验证入口一致性，现场验收仍须独立发布和接收。
