# #298 · 声明与实物分开核对

核对对象为 [54797529e](https://github.com/happyrust/pid-cad/commit/54797529ef6d83a124477365921fb6c7d210457b)。本页引用该提交的仓库相对路径、锁定的依赖清单和公开版权声明。各项的实际交付、授权核准与接收回执尚待确认。

## 一、项目与构建入口

| 项目 | 已核到的声明或行为 | 需要负责人补核 |
|---|---|---|
| 根项目 | `LICENSE` 是 GNU GPL 第 3 版，2007-06-29。文首 FSF 版权属许可文本。`README.md` 末节写 GPL v3.0，`Cargo.toml` 包名 OpenCADStudio、版本 0.1.0、默认程序 autopid，未填 package.license。`packaging/Info.plist` 有 © Hakan Seven。 | 保留上游作者与贡献者声明，核实派生改动的权利主体、授权版本和修改提示。禁止用 FSF 名称替代软件版权人。 |
| 具体版本表述 | `packaging/io.github.HakanSeven12.OpenCadStudio.metainfo.xml` 的 project_license 为 GPL-3.0-or-later，metadata_license 为 CC0-1.0。插件 API、两代插件模板及 Python 插件各自声明 GPL-3.0-only。 | 核对每个对象及组合的实际适用条款。CC0 仅对应元数据。根项目的 only / or-later 结论留待授权核实。 |
| 桌面入口 | `scripts/build-autopid.ps1` 构建或接收指定 EXE，复制 `autopid.exe` 并写 `version.txt`。可选离线，未显式传入 `--locked`。版本记录取当前树短提交并含本机路径。脚本没有随附许可与对应源码的复制步骤。 | 不外传原版 version.txt。核实源产物、构建时树和锁文件、用作交付的配套材料。跳过构建或另给 EXE 时，脚本所记提交无法独立建立来源关系。 |
| 项目及上游工作流 | `.github/workflows/pid-release.yml` 计划构建未签名 x86_64 便携版及可选 MSI，草稿含底座与修改概述、提交和校验值，MSI 步骤可失败。它和 `release.yml` 均引用旧名 OpenCADStudio.exe。根 README 仍展示上游构建方式。 | #295 修复命名。核实真正执行的步骤、外部依赖、是否生成 MSI、签名状态和实际文件。未触发工作流或读取发行草稿。 |
| 安装器 | `packaging/windows/ui.wxs` 指向 WixUILicenseRtf，`License.rtf` 去掉该版固定 RTF 控制符后与根 GPL 逐词一致。`main.wxs` 显式 File 项只有 OpenCADStudio.exe、dwg_thumbnailer_win.dll、dwg.ico、dxf.ico，AppIcon 另作安装器图标。未见单独安装的许可文件项。 | 安装页引用不证明用户看到完整法律告知，亦不证明安装目录、便携包或介质中声明齐备。独立核对 MSI 表、安装结果和可访问的说明。 |

## 二、仓库内组件和资源

| 范围 | 已核依据 | 继续核对 |
|---|---|---|
| 几何内核 | `vendor/opencadkernel` 的清单及 LICENSE 为 MPL-2.0。根依赖启用 brep、offset。 | 依 MPL 3.1–3.4 保留声明、核定覆盖文件和修改，说明如何取得相应源码。组合时查次级许可条件及逐文件限制。许可正文的 Exhibit B 样例不足以判断实际附加限制。 |
| 约束库 | `vendor/opencadkernel/crates/opencadkernel-constraints` 清单为 LGPL-2.1-or-later，随有 LGPL 2.1。根显式依赖。内核 README 的简述遗漏此单独条款。 | 按真实链接和选用版本核实条款。若沿用 LGPL 2.1 第 6 条，核对显著使用告知、许可副本、允许为自用修改和为调试该修改进行逆向工程，以及可重链接所需源码或目标文件等适用方式。若选择第 3 条路径，单独核实并留存转换条件和通知，不自行改许可。 |
| 曲面求交 | `opencadkernel-ssi` 经 brep 引入，MIT OR Apache-2.0，仓库同时有 LICENSE-MIT（© 2026 h0witzer）与 LICENSE-APACHE。 | 明确所选分支、上游来源与适用声明。双文本保留是本轮复核约定。 |
| 其他本地包 | `dwg-thumbnailer`、`dwg-thumbnailer-win` 声明 MIT OR Apache-2.0，前者还含 dwg-label.png。`ocs_acis`、`ocs_collab`、`ocs_collab_server`、`ocs_save`、`ocs_web_worker` 无单列 license 字段。 | 补每项版权、选择的许可原文及必要 NOTICE。区分主程序依赖、系统缩略图扩展、服务与浏览器组件。无单列字段仍须追溯适用范围。 |
| 插件 | `crates/ocs_plugin_api`、`docs/plugin-template`、`docs/plugin-template-v2`、`plugins/opencad-python` 各有 GPL-3.0-only。Python 插件独立锁含 319 个 registry、2 个 Git、2 个无来源条目。上游 macOS 流程有更新锁和暂存插件步骤。 | 单核实际平台、加载方式和二进制，含 RustPython、插件自己的锁、编译脚本、运行库、版本及用户覆盖。市场登记与默认入包分列，不推定所有外部插件可随包分发。 |
| PID 界面字体 | `src/ui/style/pid_fonts.rs` 引入 Inter 4.1 和 JetBrains Mono 2.304 各三个字重。`assets/pid-fonts/README.md` 的六份 TTF、两份 OFL 1.1、JetBrains Mono 作者文件共九份，Git 原始字节数和 SHA-256 全符。版权分别为 2016 The Inter Project Authors、2020 The JetBrains Mono Project Authors。 | 核交付中的版权和 OFL 文本、作者保留、可访问性、是否修改及保留字体名条件。开发机已安装字体不授予复制权。#296 另核本机、回退与外部字体。 |
| 网页字体 | `web/fonts` 有 14 份 TTF、OFL.txt 和 generate.sh，涉及 Noto、Adobe、字形合并与子集化，文本列出保留名 Source。 | 独立核各语种源件、版权覆盖、版本和改名条件，特别复核亚美尼亚语、格鲁吉亚语及老挝语来源。桌面测试引用不代表桌面包携带。 |
| 图标与标识 | `assets/icons/ui/LICENSE-phosphor.txt` 为 MIT，© 2023 Phosphor Icons。提交 `3aa62d523` 记录取色器，后经 `94b31f8f2`、`1dce48c23` 替换图稿。`build.rs` 生成图标配对。 | 不将单份 MIT 推及整个图标库。核 16/32 像素图、应用与文件图标、赞助标志、品牌及商标的具体来源和适用权利。 |
| 色卡 | `src/ui/color_select/book.rs` 引入 `assets/color_books/ral-classic.acb`。文件头记录由 Wikipedia contributors 的 [List of RAL colours](https://en.wikipedia.org/wiki/List_of_RAL_colours) 改编的 216 个近似值，[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)，并列 RAL 商标与无背书说明。 | 保留署名、来源、许可链接、修改及相同方式共享要求。单核数据与组合的适用范围。 |
| 其他嵌入物 | `assets/linetypes/OpenCADStudio.lin` 标明源自 QCAD。另有 PAT、CTB、PGP、PID 规则和符号 JSON、检索 TSV、翻译、文档摘要与讨论快照。 | 按实际来源、授权范围、隐私和用途核实。未经许可的原厂库、客户工程、图纸、字体、样本、个人信息和调试记录不得附送。必要输入无法合法提供时先解决来源或更换候选。 |

### 27 份绘图 LFF 文件头

`src/scene/text/lff.rs` 对应 `assets/fonts` 的 27 个文件。下表省略后缀 `.lff`，按文件头归类，保留组合条件。文件头仅作追溯起点。

| 组 | 文件名 | 原文要点 |
|---|---|---|
| **待核 4** | cyrillic_ii、unicode、symbol、ltypeshp | 依次为 GPL v2 or above + unknown、GPL v2 or later + unknown、unknown、无 License 字段。`50115c55d` 记录 ltypeshp 由旧 CXF 转换，`bc13f7188` 增补形状，需追溯原件及修改许可。 |
| 1 | gdt | QCAD 的 Andrew Mustun，GPL v3 |
| 3 | iso、iso3098、standard | GPL v2 or later |
| 5 | gothgbt、gothgrt、gothitt、greekc、greeks | public domain + GPL v2 or above |
| 4 | italicc、italict、romans、simplex | public domain + GPL v2 or later |
| 5 | romanc、romand、romant、scriptc、scripts | public domain |
| 5 | syastro、symap、symath、symeteo、symusic | public domain，lff format 为 GPLv2+ |

保留原文件头、贡献者及字形来源，逐件核对转换、补字和衍生部分。前三份含 unknown 的组合不能只截取 GPL 字样。四项未决时保持阻断，其他 23 项也未代签。只从安装目录移除同名散件仍需检查 EXE 中的嵌入内容。

## 三、锁文件与依赖声明

根 `Cargo.lock` 共 1,008 条。以下数据为静态及本机只读核查结果，包含开发、可选和其他平台条目。交付前按目标、特性、真实链接与嵌入清单重新求交。

- **916 条 crates.io**。本机 734 份归档与锁中校验值相符，0 份不符，182 份本机缺失。已读到 41 种原始许可表达式。按名称匹配到 1,253 份声明候选，44 个已核归档没有命中常见文件名。缺失或未命中均需另核，不能据此断言无授权或实际使用。保留 AND、OR、WITH 与原有斜杠写法，分别核 Unicode 数据、CDLA、BSD、ISC、LLVM 例外、内嵌原生代码及其他材料。
- **71 条无 source**。按名称分组为本仓 12、iced 系列 14、cryoglyph 1、bevy 系列 44。锁内此类记录缺少足以复原本机树的来源和内容摘要，需单核三个同级依赖及其补丁。
- **21 条 Git**。从本机九个锁定提交的 Cargo 清单核对包名和版本，含工作区继承。下表用短号方便检索，完整提交见 `index`。记录原声明，不替项目选择双许可分支。

| 提交前缀 | 包与声明 |
|---|---|
| `47b5603a0`、`f946e8d0c`、`a09aeb27c`、`ae40a5921`、`5e4dc20c5` | 分别为 acadifc、acadrust、ifccad、opencaddocument、opencadgraph，均为 MPL-2.0 |
| `05b8ff17a` | winit、dpi 为 Apache-2.0 |
| `9bff59df7` | iced_aw 为 MIT |
| `b89a1ee86` | pid-parse、pid-plot 为 MIT OR Apache-2.0。hayro、hayro-interpret、hayro-syntax 为 Apache-2.0 OR MIT。lopdf 0.45.0 为 MIT。oxidized-mdf 0.3.1 原字段为 GPL-3.0 |
| `0e55d07b5` | pdfcraft-content、cos、crypt、filters、fonts、render 六个 pdfcraft 包均为 MIT OR Apache-2.0。根 NOTICE 另列第三方材料及品牌排除，保留适用内容，品牌资产不自动获准 |

根原生依赖 pid-parse 0.11.8 未关闭默认特性。锁定清单的 default → backup → backup-mdf 涉及单独的 oxidized-mdf，随有 GPLv3 文本。不得把父包双许可扩大到其 vendored 依赖，或引用历史计划断言它已移除。复核最终构建的功能选择、代码来源及库的例外。原厂互操作分析本单不适用。
