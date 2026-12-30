# #298 · 本机核查与复验

工具为 [scripts/issue298.py](../../../scripts/issue298.py)，测试为 [scripts/test_issue298.py](../../../scripts/test_issue298.py)。使用 Python 3.11 及以上标准库、支持 `--no-lazy-fetch` 的 Git 和含两个基准提交对象的本地克隆。实测 Python 3.13.17，Git 2.45.1.windows.1。只读获准的静止本机副本，不接收网络路径、上跳路径、链接或联接点。没有上传、解包写盘、执行待验程序、下载依赖和签发功能。

## 仓库和源码

在专项树根运行。每批开始前与批次之间按 AGENTS.md 复查空间。变量指向已核准的本机位置。示例输出是本机证据，勿原样外传。

```powershell
$base = '54797529ef6d83a124477365921fb6c7d210457b'
$old = '075d2f77181a685d80a967e5969c9843daff4ca9'
Get-PSDrive -Name D,E
python -B scripts/issue298.py --help
python -B scripts/issue298.py repo $base
python -B scripts/issue298.py repo $old
Get-PSDrive -Name D,E
python -B scripts/issue298.py index $base
python -B scripts/issue298.py source $base .
python -B scripts/issue298.py source $old .
Get-PSDrive -Name D,E
python -B -m unittest discover -s scripts -p test_issue298.py -v
```

- `repo` 用完整提交读取 Git 原始对象，列出许可与核查输入摘要、包许可字段、桌面脚本和旧工作流差异、WiX 明示项、LFF 文件头和 UI 字体表。只对已核的 RTF 结构去掉前导控制串和段落标记后分词，未模拟渲染。`package=unexamined`。静态问题即使退出 0 仍保留。
- `index` 输出每个选定项目文件的 SHA-256、Git 依赖版本、registry 校验值及本地包名和版本。去除 `index_sha256` 字段，将其余对象按键排序，以 Python `json.dumps` 默认 ASCII 转义和无空格分隔符序列化，UTF-8 字节取 SHA-256。它与整个 JSON 输出文件的哈希是不同值。
- `source` 后接基准及本机源码根，逐件比对索引。`changed`、`missing`、`extra_inputs` 分列。在列入范围的整目录下检查新文件和新目录，新目录计一项并停止向下读取。未逐一列出的顶层目录和单文件旁的其他文件不在检查范围。提交、树、工作区脏状态、权限、生成物、外部依赖及交付来源还需另验。额外 ICO 之类的生成输入应单独溯源，不直接删除。
- 仅接受两个固定提交，`artifact`、`template` 及 `verify` 只用集成基准。换版先重新确认授权、源码路径、依赖、许可与实物对应，再更新工具内的基准、索引锚点、适用检查和反例。不能只改一份回执放行新版本。

## 依赖清单

```powershell
Get-PSDrive -Name D,E
python -B scripts/issue298.py registry $base $crateCache
Get-PSDrive -Name D,E
python -B scripts/issue298.py git-deps $base $gitDb
```

`$crateCache` 是获准的单个 crates.io 缓存目录，直接含 `名称-版本.crate`。`registry` 只读锁定项，先核归档哈希，再流式读取 Cargo.toml 和常见声明文件的摘要。`no_notice_name` 表示归档未见指定常见文件名，`undeclared` 统计清单中既无 license 也无 license-file 的项。两者仅是人工复核线索。`$gitDb` 指向获准的 Cargo 裸仓目录 `git/db`，只按锁定提交查找清单，不读取其他工作树。未找到或无法唯一定位的记录均列缺失。对已核哈希的 pid-parse 0.11.8 清单仅读其字面 package 表，避免旧版 Python 无法解析依赖区 TOML 1.1 多行内联表。其他清单不作宽松修补。

两个命令均只读根锁，无法还原某一产物的实际链接。确认实际目标、启用特性、运行库、嵌入内容及分发范围后再按[第三方清单](inventory.md)追证。

## 实物、外部回执及复建物

```powershell
Get-PSDrive -Name D,E
python -B scripts/issue298.py artifact $base $original $trustedSha256
python -B scripts/issue298.py artifact $base $original $trustedSha256 $rebuilt
Get-PSDrive -Name D,E
python -B scripts/issue298.py template $base
python -B scripts/issue298.py verify $receipt $zip $sourceRoot
```

**原始文件。** `artifact` 比较原件与保管方提供的独立 SHA-256。可另给一份复建物，禁止与原件为同一文件。它只报告字节比较、声称的提交及未核状态。单件 EXE、MSI、源码归档均可逐件使用，不能据此认定包内清单、来源或独立复建成立。

**可选 ZIP 核对。** 为了在无交付件时验证检查方法，本单约定一个窄范围的合成测试格式。若真实交付采用其他格式，保留原件按上段及[复建说明](rebuild.md)逐件独立核验，不要求改变原流程。工具只读 ZIP 中央目录及列明成员，不展开 EXE、MSI 或嵌套归档，不做格式鉴定、认证或恶意内容检测。

1. `template` 生成未完成的包外回执 JSON，九个仓库声明的期望哈希从集成提交读取，其余摘要为 null，全部 review 为 pending。使用 UTF-8 在包外保存。勿在同一文件内放说明、个人信息或签名。空模板无法通过核查。
2. 根键严格为 `commit`、`tree`、`index_sha256`、`package_sha256`、`files`。前三者与固定基准逐项核对，第四项为保管方独立记录的整包 SHA-256。`files` 以 ZIP 内相对名称为键，值只含 `role`、`sha256`、`review`。摘要为小写十六进制。由独立清单补充每件原始字节的 SHA-256。review 可为 pending、rejected、reviewed，后者仅代表该记录声称已复核，必须另有可信依据。禁止从待验包自动反填核准。
3. 每个必需角色恰好一件。`program` 为一个 EXE 或 MSI。`gpl`、`inter`、`jetbrains`、`authors`、`phosphor`、`mpl`、`lgpl`、`ssi-mit`、`ssi-apache` 须与该版本声明原字节一致，含原文分页符。名称可按真实清单调整。此处保留双文本和单列作者文件是核对样例的选择，具体法律义务按实际组件复核。
4. `changes`、`build`、`install`、`source-access`、`third-party` 为非空 UTF-8 说明。修改记录含完整提交和本候选日期 2026-12-31 或之后的有效 ISO 日期，源码取得说明含完整提交与索引摘要，哈希两侧用空格或换行。第三方说明至少检查 CC BY-SA 4.0 字样。另附文本用 `resource` 并列出依据。文字标记无法核实真实性、可读性、许可覆盖和取得地址是否有效。
5. 模板采用普通 ASCII 相对文件名和正斜杠。非程序成员仅收 txt、md 或名为 LICENSE 的文件。拒绝未列文件、未核准状态、明文附带 DLL、字体等额外二进制，拒绝重复或大小写碰撞、越界路径、链接、单列目录、加密和不支持的压缩。仅收存储或 Deflate，包和成员声明的总展开量各不超过 2 GiB，最多 4,096 项，名称最长 1,024 字符，单份文本最多 4 MiB，回执最多 2 MiB。限制是工具处理范围，非通用分发条件。
6. 末尾可带获准的 `$sourceRoot`，此时同步执行 `source`。不提供时显示 `not-provided`。`matched-evidence-only` 仅说明包和外部回执在上述范围内相符。源码单独不符仍返回 1。`distribution`、`provenance`、`rebuild` 和 `owner_review` 始终未核，仍需负责人对照实际文件及签发链。

## 结果与已知反例

| 退出码 | 解释 |
|---|---|
| 0 | 请求的读取、模板生成或限定比对完成。仍需查看返回字段和人工待核项。 |
| 1 | 内容、清单、版本、复建字节或附加输入有差异，或锁定归档缺失。保留证据并追溯。 |
| 2 | 参数、数据、目录、归档结构或版本超出范围。返回固定错误，不回显本机路径。 |

本机静态验证覆盖 3,673 份索引文件，82,558,394 字节。集成版缺失、变化、额外输入均为 0。以问题底版核同一专树返回 1，28 份变化、7 个额外输入。依赖实测中 Git 21/21，registry 734/916，182 缺失使该命令按预期返回 1。另按锁中校验值及归档成员重读已取得的声明，734 份许可字段及 1,253 份声明候选摘要均相符。

定向用例先红后绿。保留了单 EXE、错版、缺件、重算哈希后替换许可、未知权限、额外字体、清单与字节不符、链接、重名、损坏压缩数据、错误日期、控制字符与复建差异等反例。中途发现 Windows 写入 ZIP 会先规范化反斜杠，已修正测试输入。原 LGPL 文件含九个分页符，改为保留原文并精确核对，新增说明仍拒绝异常控制符。原失败轮及修正后的本机记录分开保存。

没有真实候选包、独立源码投递或复建物。本轮结果不作交付签收、联合双轮或实际安装证明。回退时由 #195 仅撤销本单原子提交，不动其他专项产物及原始证据。
