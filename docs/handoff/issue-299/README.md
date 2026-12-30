# #299 全新 Windows 离线验收准备

问题底版为 AutoPID 0.1.0 验证版 `075d2f771`。检查工具在集成验证版 `54797529ef6d83a124477365921fb6c7d210457b` 上开发。两版都未作为交付包验收。正式安装、原厂验证、发布和甲方接收各自待验。报告交 #195 汇总，#106 保留签收职责。

## 收件和隔离

1. 交付负责人提供获准安装包和独立可信的同版清单。逐项核产品、交付类型、架构、版本、完整源码提交、构建记录、安装包字节数和 SHA-256、资源清单与回退说明。先收 #294–#298 对应版本的核查依据，未核项逐项登记。若更换任何输入，另开一轮。
2. 环境负责人提供获批全新 Windows 镜像或物理机、首次使用的账户、断网证据、还原点或重置方案及可覆盖重启的网络记录办法。禁止借用开发机或 #183 现场。核对系统与用户字体、历史配置、插件、缓存、工程支持目录和共享目录映射，保留空白基线。不能靠清空目录模拟全新环境。
3. 仅使用已批准的本地只读介质、独立输入副本和新的本地证据目录。先固定原图中文、标签、位置和期望输出，再作同版比较。专有 SHX 由有权方本地提供。不要外发机器信息、路径、图纸、截图、哈希、原始回执或网络日志。

## 安装前只读检查

在受控机本地使用 Windows PowerShell 5.1 或 PowerShell 7，保留脚本目录中的两个运行文件。无参数可在开发机查看缺件和污染提示。脚本只输出 JSON，不启动程序、安装软件、探测远端或调整系统设置。

```powershell
& ./scripts/issue299/preflight.ps1
```

以下变量由操作员从获准的独立清单与实际介质分别取值。只在交付身份已核后显式指定 Delivery。禁止用待测文件现场算出的摘要充当预期值。将输出写入该轮新文件，再核对清单字节数。

```powershell
$json = & ./scripts/issue299/preflight.ps1 -Installer $localInstaller -PackageKind Delivery -Version $releaseVersion -Commit $fullCommit -ExpectedSha256 $manifestSha256
$json | Out-File -LiteralPath $newReport -Encoding utf8 -NoClobber
$r = $json | ConvertFrom-Json
if ($r.assessment -ne 'manual-review' -or $r.bytes -ne $manifestBytes) { throw 'Hold for review' }
```

- 读取 `assessment`，进程成功退出仅表示生成报告。`hold` 要逐项核实缺件、污染、接口状态或读取失败，保留失败轮，交负责人处理后复跑。`manual-review` 仅可进入人工核对。两个验收字段始终 pending。
- `package` 的 missing-input、invalid-input、nonlocal、unreadable、empty 和 mismatch 分别指缺参、格式错误、路径不适用、不可读、空文件和哈希不符。限稳定本地绝对路径，拒绝 UNC、网络驱动器、备用数据流和经过重解析点的路径。版本填点分数字版本，可带单个预发布或构建后缀，提交填 40 位十六进制。
- 默认 Validation。匹配的验证件和已知桌面程序名仍为 validation-only。`scripts/build-autopid.ps1` 的 autopid.exe 和便携版不用于安装验收。`match` 仅说明提供的摘要与字节吻合。脚本无法鉴别改名件、清单真伪、包内容、签发或版本归属。按清单人工复核来源、签名要求、实际安装文件及资源。安装前原位复算，防止换包。
- WindowsBuild 来自注册表。Up 计非回环启用且运行的接口，Unknown 计非回环、非 Up、非 Down 的接口。虚拟接口也可能触发提示。Traces 计当前用户漫游、本地和公共数据目录中的已知产品目录，以及当前用户和本机两种注册表视图中的卸载名称命中，可能重复。兼容目录见 `src/config.rs`，字体缓存见 `src/io/font_repo.rs`，旧安装名见 `packaging/windows/main.wxs`。null 表示未能核实。零命中无法证明镜像全新或全程断网。保留独立隔离证明和网络记录。

## 实测与回退

逐轮复制 [验收记录](record.md) 到授权证据区。安装前由环境和交付负责人分别核实条件并记录授权。网络取证覆盖安装前到卸载后，记录时钟、采集覆盖、进程及子进程、DNS、连接尝试和阻断结果。保留原始日志与分时段索引。抓包空白无法排除应用发起了被本机拦下的请求。覆盖中断、归因不明或条件缺失时对应项待验。内网验证另按 #297 安排。

出现污染、意外外联、串图、文件损坏或版本不符时停下受影响步骤，保留首个异常、未执行项和复验入口。由授权负责人封存证据并校验可读性，再按获批方案卸载或恢复基线，复核安装项、关联、用户文件和环境。不得覆盖原件或删除证据。另起全新环境做独立复验。遇同版可复现的原生差异按 #195 分工转交，不在本单操作原厂环境。

## 工具复验

在专树根目录运行下列命令。每次用不同的、尚不存在的本地临时子目录，保留日志，测试仅写合成文件。每批前检查 D、E 余量。

```powershell
Get-PSDrive -Name D,E
powershell.exe -NoProfile -NonInteractive -File scripts/issue299/test_preflight.ps1 -Scratch $newScratch51
Get-PSDrive -Name D,E
pwsh -NoProfile -NonInteractive -File scripts/issue299/test_preflight.ps1 -Scratch $newScratch7
```

先红记录包括缺入口、Split 重载选择导致匹配件不可读、显式声明 Delivery 时同哈希桌面文件被误归为 match。修正后分别核对两版 PowerShell 的用例及退出码。合成环境只验证判断逻辑，不计入正式实测。工具回退可在集成线按本单提交单独 revert，已有验收记录独立保留。
