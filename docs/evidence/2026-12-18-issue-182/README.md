# AutoPID 双图界面验收 · 2026-12-18

[主单 #182](https://github.com/happyrust/pid-cad/issues/182) 按 [12 月 17 日范围](https://github.com/happyrust/pid-cad/blob/ddc9afef9876af5f415eb11cba22891d4bbb8bf2/docs/handoff/issue-182/scope.md) 验收。Windows 实窗中，A 的未提交草稿没有写入 B，保存后新进程读回 A 为 1.8 MPa、B 为 1.6 MPa。文件被占用时保留未保存状态。切图或关页后返回的 XML 选择没有改变 B。

## 版本与样本

| 核对项 | 实测 |
| --- | --- |
| 程序 | AutoPID v0.1.0，分支 `fix/pid-export-geometry`，[验收提交 f640cf3ee](https://github.com/happyrust/pid-cad/commit/f640cf3ee87e19fb6359da5ed2cb42ece8559198)，构建时工作树干净，已合入 `4412038fb` |
| 构建 | 默认 Forge v0.2.2（`a0458e3e42dd`），LLVM，`nightly-2026-11-13`，rustc 1.102.0-nightly（`8eb778d04`）。通过 [build-autopid.ps1](../../../scripts/build-autopid.ps1) 离线构建 |
| 文件 | `autopid.exe` 共 155435520 字节，发布目录、构建产物与各实窗会话的 SHA-256 一致，均为 `16dd7fd0fb0dd0d1a145b00947299343823f972f929cf931e9f31c851da43606` |
| 实窗 | Windows 11，DirectX 12，AMD Radeon RX590 GME，144 DPI（150%），客户区 1878 × 1164 像素 |
| 绘图编辑 | [交接场景](https://github.com/happyrust/pid-cad/blob/ddc9afef9876af5f415eb11cba22891d4bbb8bf2/docs/handoff/issue-182/README.md) 新生成的合成副本，各含一只句柄为 `BB` 的容器，初始设计压力均为 1.6 MPa |
| SPPID 文件 | `pid-parse@fdb16db6` 的两份非项目测试副本，用 A、B 代称。实窗大纲分别有 2 和 23 个对象。A 配同名 XML，B 的 XML 另命名供手选 |

本次实窗原始输入的 SHA-256 如下。重新生成的合成文件可能有不同的二进制摘要。

- A · `V-8101.dxf` · `0bab67cfbd403896544748aaf5698405e632849425a94edd09954bb058fdfc9d`
- B · `V-8202.dwg` · `b863c9da6eec01b81b7dd4d9d57eab2d2f06c636e89b9570e2fbe1b2842b26b4`

## Windows 实窗操作与结果

各轮使用空目录、隔离配置和测试副本。启动程序后校验前台窗口归属，通过 Win32 鼠标和键盘操作界面，使用受保护的本机回环接口核对图页 ID、选择、视角、修订号和实体扩展数据。文件选择使用本进程的系统对话框。截图仅保留验收区域，未附原图、XML、账户信息或原始日志。

### 1 · 双工作区与主题（#218）

从亮色智能转换进入绘图编辑，切暗色，返回智能转换，再切回亮色。四种组合的工作区标题与内容相符，顶栏、两侧面板及主要按钮可见，在该窗口尺寸下可以操作。

![智能转换和绘图编辑的亮暗主题实窗](workspaces.png)

### 2 · 两图、同句柄和未提交输入（#216、#218）

| 操作 | 预期 | 实测 |
| --- | --- | --- |
| 打开两图并点击各自容器。A 搜索 `vessel`，B 搜索 `pump` 并用滚轮缩小一档 | 选中对象、高亮与属性相符，各图视角和筛选独立 | 两图同为 `BB`，显示的位号分别为 V-8101、V-8202，视角不同 |
| 点击标签切换，按 Ctrl+Tab 和 Ctrl+Shift+Tab 往返 | 恢复各自视角、筛选和选择，跳过隐藏起始页 | 两图返回时与各自原图页 ID、相机和选择一致，搜索词恢复。B 按 Esc 后检视器显示没有选中对象，A 仍保留选择 |
| A 输入 V-8109，不回车，切 B 后回车，再回 A | 不提交旧草稿，两图均保持原值 | 分别在 B 已选中和空选时复核。B 仍为 V-8202，A 仍为 V-8101，扩展数据与原值一致，未触发跨图保存 |

B 在草稿操作前因滚轮缩放已有修改标记。草稿操作前后 A 均为 `dirty=false, revision=0`，B 均为 `dirty=true, revision=0`。B 的磁盘摘要未变。撤销栈长度另由 Rust 回归检查。

另起一轮不缩放的对照，两图均从未修改状态开始。分别在 A 输入草稿后用鼠标切图、在输入框有焦点时用快捷键切图、切换工作区再返回。每次回车后，两图的位号和设计压力没有改变，均保持 `dirty=false, revision=0`，两个文件摘要不变。关闭左侧 A 后，B 仍是当前图。

![两图切换、画布高亮、空选与回车前后的检视器](isolation.png)

### 3 · 保存、关页和冷重开（#219）

A 的设计压力改为 1.8 MPa，按回车并点击保存。A 的修订号由 0 变 1，保存完成后修改标记消失。关闭左侧 A 后仍显示 B。退出后用新进程打开两份原路径副本，两图起初均无选中对象。重新点击容器后 A 为 V-8101、1.8 MPa，B 为 V-8202、1.6 MPa。另用 ezdxf 读取 A 的 `PID_AUTHOR`，与实窗一致，B 的 SHA-256 与原样本一致。

![压力修改、保存和两个图页冷重开的对照](readback.png)

### 4 · 保存失败反馈（#219）

用另一个实例持有 A 的编辑锁，再在第二个实例修改压力并保存。预期明确报错，文件保持原值。实窗出现“无法保存图形”，提供重试、另存为和取消，修改标记保留，原文件摘要未变，独立读回仍为 1.6 MPa。另起一轮，在错误窗口保留期间正常关闭占用实例，点击“重试”。保存成功，修改标记清除，ezdxf 和新进程均读回 1.8 MPa。常规回归另验错误只在对应图页显示，重试成功后提示消失。

![占用时的错误窗口、重试与新进程读回，已去除路径](save-error.png)

### 5 · SPPID 筛选与迟到的 XML 选择（#218、#219）

1. 在独立会话进入智能转换的 SPPID 文件页。A 选择阀和 `A-01`，B 选择设备和 `B-02`，改变 B 的缩放。鼠标切回 A，再用两种快捷键往返。两图的分类、关键词和视角分别恢复。
2. A 显示“发现同名 XML，关联待核验”。B 从纯 .pid 模式手选文件后显示“已选择 XML，关联待核验”。两种情况均未宣称属性已全量对齐。
3. A 打开选择框后切到 B 再确认，B 保持自己的选择。另起一轮让 B 保持纯 .pid 模式，在选择框返回前关闭 A。返回前后 B 的状态区域逐像素一致，两个 PID 文件摘要均未变。

![大纲筛选、同名与手选 XML、切页和关页后的回调](xml.png)

## 自动测试与交接核对

- **#216** 在 `94dc34808` 上先复现两项失败。切图回车后，B 的位号误变为 `V-8109`，图签误收 `AUDIT-FROM-A`。修复后首批 5 项通过，最终 [8 项常规回归](../../../src/app/pid_shell/pid_editor_screen/drawing_isolation.rs) 全部通过，覆盖同句柄、图签、撤销记录、A→B→A、离开页面、空白标签复用、关闭相邻页、迟到选择和占用重试。
- **#217** 在完整 Git 副本对照 `ddc9afef9`，确认基线应用交接补丁后的六个文件与交接版逐字节一致。核对图页 ID、输入代次、所在页面、草稿清理和逐图筛选。`replay.py --check-only` 通过。`--make-manual-samples` 初次中断后在同一归档通过默认 Forge 恢复生成测试，得到截图中的 A、B。随后用完整 Git 副本从头复跑交接脚本，保持脚本原文不变，将其编译调用接入默认 Forge。生成测试 1/1 通过，脚本确认输出唯一一对样图，退出码为 0。设计契约统一使用“页间连接符”。
- **#218、#219** 快捷键在 P&ID 工作区跳过隐藏起始页，SPPID 浏览只循环相关图纸。保存失败按图页反馈，手选 XML 和筛选按图页恢复。关闭图页、切换页面或重新打开文档后，过期输入不能写入当前图。

| 检查 | 结果 |
| --- | --- |
| Forge 全库 `--lib` | 8190 通过，0 失败，118 忽略，0 筛除，392.63 秒。原始基线 8181 通过、118 忽略，期间合入的 #211 增加 1 项 |
| 七组界面测试 | 88 项通过，已计入全库。编辑器 29、画布 3、字体 4、外壳 12、启动 14、令牌 10、阶段一 16。新增的 8 项已计入编辑器 |
| Clippy dev / test | 两组均退出 0。应用警告从 679 / 1014 变为 678 / 1013。按源码路径和警告文本对照，无新增，消除一条未使用函数警告 |
| `fmt-newhunks.ps1` | 对照 `4412038fb` 的 12 个 Rust 文件均为 `new=0` |
| `arch_check.py` | 向上依赖 33 对、183 个文件，增量为零。既有 `pid` 模块仍未分层 |
| 设计与 Python | Pencil 2.22，35 帧，37 个令牌同步。`scripts/pid-platform` 和 `scripts/sppid` 共 860 项通过 |

### 复测入口

在载入默认 Forge 配置的 PowerShell 7 中运行。`Get-Command cargo` 应指向受管函数。样图生成按上方交接说明在隔离副本进行，Python 子进程也需接入默认 Forge。只操作测试副本。

~~~powershell
Get-Command cargo
$env:RUST_MIN_STACK = '67108864'
$env:ICED_TEST_BACKEND = 'tiny-skia'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_BUILD_JOBS = '1'
$env:RUST_TEST_THREADS = '4'
$env:OCS_PID_SEED_ZIP = $null
$env:OCS_PID_SPPID_RUNNER = $null
cargo test --config 'profile.test.package.OpenCADStudio.codegen-units=768' --offline --locked --lib -j 1 drawing_isolation
cargo test --config 'profile.test.package.OpenCADStudio.codegen-units=768' --offline --locked --lib -j 1
cargo clippy --offline --locked --lib --profile dev
cargo clippy --offline --locked --lib --profile test
py -3.12 -B scripts/arch_check.py report
py -3.12 -B scripts/pid-platform/gen_pid_tokens.py --check
py -3.12 -B -m pytest scripts/pid-platform scripts/sppid -q -p no:cacheprovider --tb=short
& ./scripts/build-autopid.ps1 -Offline
~~~

## 第二批样图复验

完整复跑生成的 A、B 摘要前缀分别为 `15845b5c7e99` 和 `ff885a3c051e`，与第一批不同。两图仍为同句柄 BB，初压均为 1.6 MPa。两图未修改时的草稿隔离复验通过。一次自动化操作在回车 0.4 秒后未读到 A 的修改标记，已在保存前停止，原文件摘要均未改变。该轮未计通过，原因未确定。随后分别增加输入框截图和按原节奏重跑，两轮均确认 A 修订号为 1、属性为 1.8 MPa。两轮均保存成功，并在新进程读回 A 1.8 MPa、B 1.6 MPa，B 的文件摘要未变。

## 适用边界

缺少交接脚本按固定摘要要求的 `exploded.dwg` 和 `symbols.dwg`，未复跑原 11 + 3 项完整实验。此次结论依据合成两图、非项目 PID、常规回归和 Windows 实窗。用已核对摘要的公开 A01 种子将两张合成图分别转为 PID，两次均写出文件，但对象和关系数均为 0。因此改用有大纲对象的非项目 PID 验收筛选和 XML 选择。测试 PID B 加载时缺边框模板且有 4 条文字高度回退。识别、转绘和 XML 内容正确性归 #193，元件库与接线归 #194，双入口字节一致性归 #181。本次没有验证客户工程图或执行工程签发。
