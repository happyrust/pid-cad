# AutoPID · Windows 开发环境验收（2026-12-18）

[总单 #196](https://github.com/happyrust/pid-cad/issues/196#issuecomment-7821058023) 的三个子任务已完成。固定对照为 [94dc34808](https://github.com/happyrust/pid-cad/commit/94dc348082b4fe8b071d06ed48bfbdaa44e40c56)。验收工作树基于 [4412038fb](https://github.com/happyrust/pid-cad/commit/4412038fb6d6743b66d91cf858e27e67d918a269)，含当时的未提交修改。下表的结果对应这两份快照。只检出提交无法复原第二份快照的全部改动。

| 检查 | 固定对照 | 验收工作树 |
| --- | --- | --- |
| [Rust 库测试](https://github.com/happyrust/pid-cad/issues/202#issuecomment-7819979767) | 8,181 通过、118 忽略 | 8,196 通过、119 忽略。两轮均 0 失败、0 过滤 |
| [Python](https://github.com/happyrust/pid-cad/issues/203#issuecomment-7816026147) | 791 通过，#180 的术语断言失败 | 最终复测 sppid 270 项、pid-platform 592 项全部通过，无跳过 |
| Clippy 开发配置与测试配置 | 765 / 1,165 条警告 | 765 / 1,165 条，四次命令均退出 0。原有警告的换行与栈估算变化已逐条复核 |
| 格式与分层 | 33 对向上依赖，涉及 183 个文件 | 19 个 Rust 文件无新增格式偏差，分层增量为 0。pid 模块仍未分层 |

## 复测条件

使用 Windows x64 MSVC 和 nightly-2026-12-12，Cargo 为 7eba9fe95，rustc 为 cb1dc3302。按 [CI 定义](../../../.github/actions/checkout-fork-deps/action.yml) 准备同级 iced、cryoglyph、bevy，分别固定在 23604ff2、53ba3e87、e8b3598f。给前两项各应用一次配套补丁，保持 LF。核对 pid-parse 的 fdb16db6 和 Cargo.lock 的 SHA-256 `ef4076391ea93394d30a262a6d3142d4dd595a1ca6669660d2ec5fbbb55468a5`。

在独立的 CPython 3.12.10 环境安装 [本轮依赖版本](requirements.txt)。PyMuPDF 1.26.6 和 Pillow 13.0.0 与 #193 一致。合成图使用 Inter-Regular，长边 3,000 像素，RGB，关闭透明和批注。同图差异为 0 像素，移线差异为 55,498 像素，页面尺寸变化与空白页均被识别。缺少 beautifulsoup4 会跳过原型检查，应核对跳过数。

在仓库根打开独立 PowerShell 会话，激活该 Python 环境，先备齐离线依赖。将临时目录放在 C 盘以满足异盘路径用例。大型工程同时编译曾触发内存不足，复测采用单任务编译，按顺序执行。

~~~powershell
$env:RUST_MIN_STACK = '67108864'
$env:ICED_TEST_BACKEND = 'tiny-skia'
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_INCREMENTAL = '0'
$env:TEMP = $env:TMP = (New-Item -ItemType Directory -Path (Join-Path $env:LOCALAPPDATA "Temp/pid196-$PID")).FullName
Remove-Item Env:OCS_PID_SEED_ZIP, Env:OCS_PID_SPPID_RUNNER -ErrorAction SilentlyContinue
cargo.exe metadata --offline --locked --format-version 1 | Out-Null
cargo.exe test --offline --locked --lib
cargo.exe clippy --offline --locked --lib
cargo.exe clippy --offline --locked --lib --profile test
python -m pytest scripts/sppid scripts/pid-platform -ra
python scripts/pid-platform/gen_pid_tokens.py --check
python scripts/arch_check.py report
~~~

分层比较使用 `python scripts/arch_check.py diff <基线仓库根目录>`。逐文件运行 `scripts/fmt-newhunks.ps1` 对照基线。复查每条命令的退出码，未运行的用例单列。

## Windows 编辑锁与 S03

合成测试直接覆写已打开的 DXF，在 Windows 单跑和全量中都出现错误 32。改为通过应用的受保护保存接口写盘，断言保存后未保存标记已清除，再重新读图校验批量输入的版本变化。隔离组 5 项通过，复跑全量通过。原有 8,299 项状态未变，新增 16 项中 15 项通过。新增的 `s05_replay_real_dxf` 需要获准的图纸和种子，已计入忽略项。

[最小测试补丁](s03-protected-save.patch) 仅用于含有 #198 对应测试和批量转换接口的旧工作树。原文件 SHA-256 为 `ae0b85d661a2b4da9e7dfd85e83ab228fd94c1fe787849885b0ff59924485d32`，已验文件为 `8e994646d0776babb62195ee3a10bce8546bbbac536d0ec7b04d4d8902d0e9f5`。已有该修复时跳过。此补丁未改变生产文件锁。

## 桌面版本核对

[桌面验收 #204](https://github.com/happyrust/pid-cad/issues/204#issuecomment-7820590770) 使用 [唯一构建脚本](../../../scripts/build-autopid.ps1) 的 `-Offline` 模式。核对构建前后的工作树、标准产物与发布出口的 SHA-256，以及 `version.txt`、`--version`、实际窗口进程路径。构建期间提交号曾变化，已剔除不一致的批次并重建。

- 04:51 验收 `4412038fb6d6-dirty`。独立启动 `--new-instance --new`，等到 Drawing1 主窗口响应，正常关闭并核对退出码 0。程序 SHA-256 为 `bb573237448f2a2bb05948f0d37e7551b67a7201e961244720fc8dbe19dbf1e7`。
- 04:52 共享出口切换至 [#182 的 f640cf3ee](../2026-12-18-issue-182/README.md)。该版本的摘要为 `16dd7fd0fb0dd0d1a145b00947299343823f972f929cf931e9f31c851da43606`。切换前后分别留存版本与摘要，后续验收应核实当时的实际进程。

以上时间为北京时间。客户首图、原厂受管项目及外部接收另行验收。
