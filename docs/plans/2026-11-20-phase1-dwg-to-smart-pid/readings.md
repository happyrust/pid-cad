# 阶段一读数记录（DWG 转智能 P&ID，导出 `.pid` 与 publish XML）

> 状态：**进行中**。本文件记录阶段一（[happyrust/pid-cad#106](https://github.com/happyrust/pid-cad/issues/106)）各任务的门禁基线与实测读数。
> 所属目录：`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/`。
> 约定：原始日志、报告全文与导出产物保存在仓库外证据目录（`$OCS_PID_EVIDENCE_DIR`），本文件只记录可复现的数字、结论、原因与证据文件名，不包含客户数据、盘符、用户名或主机名。

---

## 1. L0-6（#109）：当前 `main` 门禁基线读数与差异说明（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 本仓库提交 | `6377fe2334da303bf390a38aae1469260f870eca`（入库提交 `9b5faf294`） |
| `pid-parse` 钉定提交 | `a85fa10285cc5379953495fa391f374981b9e587`（`Cargo.toml` 6 处 git 依赖） |
| 编译器版本（`rustc -V`） | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 证据目录子项 | `2026-11-20-issue109/`（`git-head.txt`、`rustc-version.txt`、`cargo-test-lib.txt`、`clippy-lib.txt`、`clippy-lib-test.txt`） |

### 1.1 四组核心门禁读数与配套基线

| 门禁项 | 命令 | 实测读数 | 后续任务「不退化」判据 |
|---|---|---|---|
| 编译器版本 | `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` | 每次读数同记版本；若工具链变更须在同一提交先重测基线 |
| 库单元测试 | `cargo test --offline --locked --lib` | 共 **`7,145` 条**：**`7,089` 通过**、**`55` 忽略**、**`1` 失败**（耗时 `55.91s`） | 总条数 `>= 7,145`；失败条数不增加（含未提交设计稿工作区 `<= 1` 且仅限下述字重测试，干净检出为 `0`） |
| 库 `clippy` | `cargo clippy --offline --locked --lib` | `OpenCADStudio (lib)`：**`656` 条警告**（含 `4 duplicates`） | 同一编译器下 `<= 656`（零新增警告） |
| 测试配置 `clippy` | `cargo clippy --offline --locked --lib --profile test` | `OpenCADStudio (lib test)`：**`1,051` 条警告**（含 `4 duplicates`） | 同一编译器下 `<= 1,051`（零新增警告） |
| 分层检查（配套） | `python scripts/arch_check.py report` | `33 module pairs, 183 files`；`io` 起始四行：`io -> app 3`、`io -> modules 1`、`io -> patreon 1`、`io -> ui 1` | `io` 起始各行数字不增大 |
| `scripts/sppid` 测试（配套） | `python -m pytest scripts/sppid -q -p no:cacheprovider` | **`159 passed`** | 全绿，条数只增不减 |

补充说明：

- **唯一 1 条库测试失败归因**：`ui::style::pid_fonts::tests::the_faces_are_the_weights_the_design_uses`（工作区存在按约定不入库的本地 `docs/pid-platform/design/pid-platform.pen` 修改，设计稿中多出 `("JetBrains Mono", 500)` 一档字重；干净 `HEAD` 检出下该测试通过，全库 `0` 失败）。
- **同工作区子包 `clippy` 固定读数**：两次 `clippy` 中工作区子 crate 的既有警告恒为 `ocs_acis (lib)` `12` 条、`ocs_plugin_api (lib)` `4` 条、`iced_wgpu (lib)` `1` 条。

### 1.2 与备份包计划旧基线（2026-11-18，`64401e1ac` / `c399311e7`）的逐项差异归因

| 指标 | 旧基线（2026-11-18） | 当前基线（2026-11-20） | 变化量 | 逐项原因 |
|---|---:|---:|---:|---|
| 库测试总数 | `6,954` | `7,145` | `+191` | ① 提交 `bee5c33d1`（去掉私有依赖 `e3d-model` / `e3d-io` / `e3d-attlib` 及 `src/io/e3d/{producer,open}.rs`）移除 `9` 条测试；② 备份包读取与显示（`RD-1..14`）、PDF 导出（`PDF-2..7`）、publish 导出（`EXP-1..2`、`aba66b75a`）、自动化通道修复（`f4314f1af`）、默认亮色迁移（`6523d84d9`）及检查点 C 界面与审核修复（`UI-1..9`、`6377fe233`）合计新增 `200` 条测试（`+200 - 9 = +191`） |
| 库测试通过 / 忽略 | `6,901` 过 / `49` 忽略 | `7,089` 过 / `55` 忽略 | `+188` / `+6` | 新增的 `200` 条测试中有 `6` 条为依赖外部真实样本的 `#[ignore]` 测试；另有旧基线中 `3` 条原失败测试转为通过（`6,901 - 9 + 194 + 3 = 7,089`） |
| 库测试失败 | `4` | `1` | `-3` | 旧基线 `4` 条失败均源于工作区未提交的 `pid-platform.pen`；检查点 C（`UI-3..UI-9`）对齐外壳导航与设计变量后消除其中 `3` 条，仅剩 `pid_fonts` 字重核对 `1` 条 |
| `clippy --lib` | `630` | `656` | `+26` | ① 编译器由 `1.101.0-nightly` 升级至 `rustc 1.102.0-nightly (65ce8611f 2026-11-18)`，新 lint 规则使同一代码由 `630` 升至 `660`（`+30`）；② `bee5c33d1` 移除 `e3d` 两个模块减少 `4` 条既有警告（`660 - 4 = 656`）；此后所有提交新增警告为 `0` |
| `clippy --lib --profile test` | `965` | `1,051` | `+86` | ① 同上编译器升级使同一代码由 `965` 升至 `1,058`（`+93`）；② `bee5c33d1` 移除 `e3d` 测试减少 `7` 条既有警告（`1,058 - 7 = 1,051`）；此后所有提交新增警告为 `0` |

---

## 2. L0-2（#107）：语料索引与 SHA-256 校验工具 `corpus_index.py`（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 入库提交 | `538ec0112`（基线 `b87839522`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 新增文件 | `scripts/sppid/corpus_index.py`、`scripts/sppid/corpus-layout.md`、`scripts/sppid/test_corpus_index.py` |
| 证据目录子项 | `2026-11-20-issue107/`（`red.txt`、`green.txt`、`corpus.manifest.json`、`real-index.txt`、`real-verify.txt`、`tamper-verify.txt`、`unset-env.txt`） |

### 2.1 先红后绿与单测门禁

- **先红验证（`red.txt`）**：先落盘 `test_corpus_index.py` 8 条断言测试对最小骨架运行，`8 failed in 0.39s`（全部死在预期 `AssertionError`）。
- **实现后全绿（`green.txt`）**：`python -m pytest scripts/sppid -q -p no:cacheprovider` -> **`167 passed in 1.87s`**（原基线 `159` 条 + 新增 `8` 条全过）。

### 2.2 真实语料清单实测与全部验收项核对

| 验收项 | 实测结果 |
|---|---|
| 真实语料 `index` + `verify` | 通过外置 `--manifest` 只读扫描真实语料根目录（零改动源目录文件），索引 **`1,115` 个文件**（共 `406,863,955` 字节），`manifest_sha256` = `487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038`；紧接执行 `verify` 输出 `verify OK: 1115 file(s) matched`，退出码 `0` |
| 各逻辑段文件统计 | `EXPORT_SET`：`282` 个文件（94 套 `.pid` + `_Data.xml` + `_Meta.xml`，`280,588,766` 字节）；`EXPORT_DXF`：`94` 个文件（`83,816,462` 字节）；`EXPORT_PDF`：`94` 个文件（`8,395,931` 字节）；`SYMBOLS`：`645` 个文件（644 个 `.sym` + 1 个 `CatalogIndex.xml`，`34,062,796` 字节） |
| 单字节篡改检出（`tamper-verify.txt`） | 翻转 1 个字节后 `verify` 退出码 `1`，精确输出 `MISMATCH [EXPORT_SET] export-set/01/sample_Data.xml (expected sha256=..., actual sha256=...)` |
| 未设 `OCS_PID_CORPUS_DIR`（`unset-env.txt`） | 退出码 `0`，输出 `未设置语料目录（OCS_PID_CORPUS_DIR），跳过语料清单操作。` |
| 清单零绝对路径审计 | 扫描 `corpus.manifest.json` 全文：反斜杠 `\` 计数 `0`、盘符冒号计数 `0`、绝对根路径计数 `0`；传入 `../outside` 或带盘符映射时返回退出码 `2` |

---

## 3. L4-0（#111）：publish XML 格式与结构校验器（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `538ec0112`（入库提交 `6fd58799c`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `assets/pid-publish-spec.json`、`src/io/mod.rs`、`src/io/pid_publish_check.rs`、`scripts/sppid/xml_spec_check.py`、`scripts/sppid/test_xml_spec_check.py` |
| 证据目录子项 | `2026-11-20-issue111/`（`red-rust.txt`、`red-py.txt`、`green-rust-fast.txt`、`green-rust-real220.txt`、`green-py.txt`、`real-xml-check.txt`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-lib-test.txt`、`fmt-io-mod.txt`、`fmt-check.txt`、`arch-after.txt`） |

### 3.1 先红后绿与全批真实样本校验

| 检查项 | 实测结果 |
|---|---|
| 零客户数据审计 | `assets/pid-publish-spec.json`（`65,090` 字节）100% 纯 ASCII 模式标识，零非 ASCII 字符、零十六进制 UID 实例，覆盖 `21` 类 Data 对象、`15` 种 Data 关系、`3` 类 Meta 对象与 `3` 种 Meta 关系 |
| Rust 端先红后绿 | 先红 `red-rust.txt`：`1 passed; 9 failed; 1 ignored`（退出码 `101`，全部命中目标断言）→ 实现后 `green-rust-fast.txt`：**`10 passed; 0 failed; 1 ignored`**（退出码 `0`） |
| Python 端先红后绿 | 先红 `red-py.txt`：`3 failed, 1 passed`（退出码 `1`）→ 实现后 `green-py.txt`：`python -m pytest scripts/sppid -q -p no:cacheprovider` **`171 passed`**（原 `167` 条 + 新增 `4` 条全过，退出码 `0`） |
| 全批真实 SPPID XML 样本（`StrictVendor` 默认模式） | 对三批真实 SPPID 导出样本全量 **110 对（`220` 份 `_Data.xml` + `_Meta.xml`，含 `corpus.manifest.json` 中 `EXPORT_SET` 的 94 对 188 份 + 11 对厂商参考数据 22 份 + 5 对验证数据 10 份）**逐份校验：Rust 端 `green-rust-real220.txt` 输出 **`checked 220 XML file(s), violations=0`**，Python CLI `real-xml-check.txt` 输出 **`checked 220 file(s), 0 violation(s)`**，退出码均为 `0` |
| 7 类故意改坏精确报错 | 去掉 BOM（`MISSING_UTF8_BOM`）、改 LF（`LINE_ENDING_NOT_CRLF`）、错 UID 写法（`INVALID_OBJECT_UID`，含小写十六进制与缺端口 `.N`）、错关系前缀（`INVALID_REL_UID_PREFIX`）、关系两端类型不符（`DISALLOWED_REL_ENDPOINTS`）、容器固定属性被改（`CONTAINER_ATTR_MISMATCH`）、首元素非 `PIDDrawing`（`FIRST_ELEMENT_NOT_PID_DRAWING`）均逐条输出 `<文件>:<位置> [<错误码>]: expected <期望>, got <实际>` |
| `SchemaOnly` 与可配 `Plant` | 验证 `CheckMode::SchemaOnly`（及 `--schema-only`）兼容解析库 2 空格 LF 无 BOM 输出，且 `expected_plant` / `--plant` 精确校验工厂名 |

### 3.2 固定门禁读数

| 门禁项 | 改前基线（§1.1） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,145` 条（`7,089` 过 / `55` 忽略 / `1` `.pen` 失败） | **`7,156` 条**（**`7,099` 过** / **`56` 忽略** / **`1` 同一 `.pen` 失败**） | `+11` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/mod.rs` **`new=0`**，`src/io/pid_publish_check.rs` **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `167 passed` | **`171 passed`** | 全绿 |

---

## 4. L0-8（#118）：`pid-parse @ a85fa10` 源码能力核实与 Q1–Q13 决断（2026-11-20）

| 项 | 值 |
|---|---|
| 核实日期 | `2026-11-20` |
| 关联 Issue | [happyrust/pid-cad#118](https://github.com/happyrust/pid-cad/issues/118)（父单 [#106](https://github.com/happyrust/pid-cad/issues/106)） |
| 对照解析库修订 | `pid-parse @ a85fa10285cc5379953495fa391f374981b9e587`（`Cargo.toml` 6 处 git 依赖） |
| 详细核实文档 | `docs/plans/2026-11-20-phase1-dwg-to-smart-pid/03-parse-answers.md` |

### 4.1 关键结论与架构决断摘要

1. **Q1–Q2（`.pid` 写出与流覆盖台账）**：`PidWriter`（`src/writer/mod.rs:4-75`）支持基于 `PidPackage` 的 CFB 容器重打包（保根/子存储 CLSID，字典序重写目录并刷新时间戳）、摘要属性编辑与整流替换（`stream_replacements`），尚无高层新增图形/对象记录 API；`inspect::coverage`（`src/inspect/coverage.rs:10-420`）提供全部顶层流/存储的静态分级 + 动态降级报告。**决断：`L5-3` 按 CFB 流级字节一致验收；`L5-4` 在 `WritePlan::stream_replacements` 之上编码记录链与索引表。**
2. **Q3（两跳连接）**：`0x0089` 属性行（`src/parsers/attribute_rows.rs:1-103`）与 `0x00FA` 依赖组（`src/publish/pid_load.rs:9-57`）已完全解码，53 张全厂图 `9,218 / 9,225` 个符号实例精确命中模型对象，直接解锁 `L0-9`（[#119](https://github.com/happyrust/pid-cad/issues/119)）。
3. **Q4–Q8（publish XML 导出与目录）**：`src/publish/{model,xml_writer,pid_writer,catalog,codelist_values,pipeline,unit_values}.rs` 已提供纯内存 DTO 写出器、21 类接口规则、58 条类型分级链、三级确定性 `UUID v5` 管线合成与 `oleaut32` 15 位有效数字单位换算。**决断：`L4-1` 选定方案 A（统一模型映射至发布 DTO + 外层封装 UTF-8 BOM / CRLF / `0-3-6-3-2` 缩进以通过 `#111` 严格模式门禁）。**
4. **Q9–Q13（索引同步、摘要、流差异、符号缓存与受控差分）**：已列出新增顶层对象的 5 步同步清单（持久 ID `(segment << 13) | index`、记录链与 `record_count`、`0x0081 JSheetLayer` `+12` 对象计数、`/PSMspacemap` 反向入边槽、嵌套 `/JSitesList`）；确认常规生产图不带 `/TaggedTxtData/Drawing` 而将图号存于 `P&IDAttributes.DrawingNo`；确认 `pid_inspect --controlled-diff-dir --json` 可直接用于 `L5-2` / `LX-3` 受控样本差分。

---

## 5. L0-4（#108）：三类度量工具集（XML 比对、识别对真值、显示对比，2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `79aa6ed5b`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增文件 | `scripts/sppid/xml_diff.py`、`scripts/sppid/legend_vs_xml.py`、`scripts/sppid/render_vs_pdf.py`、`scripts/sppid/test_metrics_108.py` |
| 证据目录子项 | `2026-11-20-issue108/`（`red.txt`、`green.txt`、`real-xml-diff.txt`、`real-legend-self.txt`、`real-pdf-self.txt`、`real-vendor11-metrics.txt`） |

### 5.1 先红后绿与统一格式门禁

- **统一输出契约**：三款脚本共用固定 TSV 表头 `kind\ttarget\tlocation\texpected\tactual\tdetail`（一行一个差异）与末尾 `SUMMARY\t...` 汇总行，零外部第三方依赖（纯 Python 标准库）。
- **先红验证（`red.txt`）**：`test_metrics_108.py` 5 组测试对骨架运行，`5 failed in 0.26s`（退出码 `1`，全部命中目标断言）。
- **实现后全绿（`green.txt`）**：`python -m pytest scripts/sppid -q -p no:cacheprovider` -> **`176 passed`**（原 `171` 条 + 新增 `5` 组覆盖自检、三类故意改坏、`PIDPipeline` 按 `Name` 对齐、`--allowlist` 白名单及未设语料目录跳过的测试全过）。

### 5.2 全批真实样本自检与回归核验

| 脚本 | 实测范围 | 输出汇总（`SUMMARY`） | 退出码 |
|---|---|---|---:|
| `xml_diff.py --corpus` | `EXPORT_SET` 全量 `94` 份 `_Data.xml` 自检 | `files=94, diffs=0, allowlisted=0, raw_diffs=0` | `0` |
| `legend_vs_xml.py --corpus` | `EXPORT_SET` 全量 `94` 份 `_Data.xml`（提取 `16,390` 个可标记符号合成理想识别回环） | `files=94, ref_symbols=16390, rec_symbols=16390, matched=16390, recall=1.000000, precision=1.000000, tag_accuracy=1.000000, diffs=0` | `0` |
| `render_vs_pdf.py --corpus` | `EXPORT_PDF` 全量 `94` 份参考 PDF 自检 | `sheets=94, min_coverage=1.000000, max_extra_mm=0.000, text_matched=49997/49997, diffs=0` | `0` |
| `render_vs_pdf.py --metrics-json` | `11` 张厂商参考图 `pid_plot_compare` 验收记录核对 | `sheets=11, min_coverage=0.982943, max_extra_mm=187.091, text_matched=4007/4018, diffs=0` | `0` |

---

## 6. L1-3（#113）：符号缺失清单与内嵌缓存本体核查（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `52fbf5130`（入库提交 `11c8c784b`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/mod.rs`、`src/io/pid_sym_missing.rs` |
| 证据目录子项 | `2026-11-20-issue113/`（`red.txt`、`green-fast.txt`、`real-plant53.txt`、`real-export94.txt`、`plant53-sym-missing.{csv,md}`、`export94-sym-missing.{csv,md}`） |

### 6.1 先红后绿与全批样本扫描结果

- **先红后绿**：`red.txt` 在目标断言变红（`0 passed; 1 failed`，退出码 `101`）→ 实现后 `green-fast.txt` `1 passed; 0 failed`（退出码 `0`）；`fmt-newhunks.ps1` `new=0`，`arch_check.py` 零变化。
- **全批扫描实测（完整 CSV / Markdown 存于外部证据目录，非库内相对路径的主机/用户前缀已脱敏为 `<非标准库路径>\`）**：

| 扫描批次 | 图纸数 | 对比符号库数 | 放置总数 | 去重引用符号数 | 在库种数 | 不在库种数（涉及放置） | 不在库中「有缓存本体」 | 不在库中「无缓存本体」 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 全厂包 53 张 `.pid` vs 同包 `644` 符号库 | `53` | `644` | `9,225` | `142` | `133` | `9`（`549` 次） | **`9` 种（`549 / 549`，100%）** | **`0`** |
| `EXPORT_SET` 94 张 `.pid` vs `644` 子集符号库 | `94` | `644`（子集对照） | `18,373` | `253` | `169` | `84`（`1,319` 次） | **`84` 种（`1,319 / 1,319`，100%）** | **`0`** |

- **结论**：两批共 `147` 张真实 `.pid`（`27,598` 次符号放置）中，**不在外部 `.sym` 目录中的符号 100% 均在 `.pid` 内部自带完整的 `JSite` 内嵌缓存本体（`无缓存本体 = 0`）**，因此本软件打开与渲染显示完全不受缺库影响；仅在交互编辑需新放置该类符号时，从对应工厂备份包 `RefData~4~681.zip` 补齐即可。

---

## 7. L1-6（#114）：`.sym` 符号库全量解码状态普查与三库口径对账（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `11c8c784b`（入库提交 `336b7b362`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 新增 / 修改文件 | `src/io/mod.rs`、`src/io/pid_sym_census.rs`、`scripts/sppid/sym-census.ps1` |
| 证据目录子项 | `2026-11-20-issue114/`（`red.txt`、`green-fast.txt`、`real-census.txt`、`plant644-census.{csv,md}`、`full618-census.{csv,md}`） |

### 7.1 先红后绿与全量普查结果

- **先红后绿**：`red.txt` 在目标断言变红（`0 passed; 1 failed`，退出码 `101`）→ 实现后 `green-fast.txt` `1 passed; 0 failed`（验证非标准 CFB / 空文件分类及连续两次确定性一致）；`fmt-newhunks.ps1` `new=0`。
- **真实符号库全量解码普查（每套连续执行两轮，结果 100% 逐项相同）**：

| 符号库来源标识 | 总 `.sym` 数 | 成功（可画） | 成功（空本体） | 部分成功（未画） | 解码失败 |
|---|---:|---:|---:|---:|---:|
| `plant644`（53 图全厂包 `Ref/Symbols`） | `644` | **`643`** | **`1`** | **`0`** | **`0`** |
| `full618`（解析库参考全集 `symbols-full`） | `618` | **`618`** | **`0`** | **`0`** | **`0`** |

### 7.2 「618 vs 644 vs 728」数量口径差异书面说明

1. **`618`（`full618`）**：`pid-parse` 早期（2026-07）独立归档的参考符号库快照，共 `618` 个 `.sym`。早期快照曾记「578 个有图形、40 个空、0 失败」，原因是当时尚未解码第 3 种文本框形状、B 样条、边界填充与根簇图元合并；升级至 `pid-parse @ a85fa10` 后，`618 / 618` 全部解码出可见图元，**0 失败**。
2. **`644`（`plant644`）**：53 图全厂备份包 `RefData~4~681.zip`（解压即 `Ref/Symbols`）包含 `644` 个 `.sym`（另加 `1` 个 `CatalogIndex.xml` 合计 `645` 个文件），在 `a85fa10` 下 `643` 个解码出可见图元、`1` 个为空模板本体、**0 失败**。
3. **`728`**：94 图备份包 `RefData~4~681.zip` 包含的扩充厂级符号目录（在通用库基础上增加了该厂补充的阀门、压缩机、过滤器等符号，对应 §6 中 94 图相对 `644` 库多引用的那批符号；且该批符号在 94 张 `.pid` 内嵌 `JSite` 缓存中同样 100% 解码可画）。

---

## 8. L0-9（#119）：`.pid` 与 `_Data.xml` 逐对象对应及类变体目录 `assets/pid-class-map.json`（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `336b7b362`（入库提交 `9ac724b12`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `assets/pid-class-map.json`、`src/io/mod.rs`、`src/io/pid_variant_map.rs` |
| 证据目录子项 | `2026-11-20-issue119/`（`red.txt`、`green-fast.txt`、`real-variants.txt`、`variant-report.md`、`gate-cargo-test-lib.txt`、`gate-pixel-rerun.txt`、`gate-clippy-lib.txt`、`gate-clippy-lib-test.txt`） |

### 8.1 先红后绿、零客户数据审计与 94 对样本变体实测

- **先红后绿**：`red.txt` 在目标断言变红（`0 passed; 1 failed`，退出码 `101`）→ 实现后 `green-fast.txt` `1 passed; 0 failed`（验证两跳 `GraphicOID` 连接、派生对象分类及输出 JSON 零客户位号/UNC/UID）。
- **零客户数据审计**：生成的 `assets/pid-class-map.json`（`294,398` 字节）100% 纯 ASCII，零 UNC 前缀（`\\`）、零盘符路径（`:\`）、零客户图名/位号/十六进制实例 UID，仅包含 19 类业务对象的接口集、`@...` 码表值元组与通用符号库相对路径。
- **全批 `94` 对 `(.pid, _Data.xml)` 实测（合计 `106,150` 个业务对象，共 `237` 种类变体，与《样本分析》§2.8 完全一致）**：

| 对象类 | 实例数 | 类变体数 | 直连符号/图元数 | 派生无图形实例数 | 组记录/非根图元 `GraphicOID` 数 |
|---|---:|---:|---:|---:|---:|
| `PIDPipingComponent` | `6,891` | **`78`** | `6,856` | `0` | `35` |
| `PIDPipingConnector` | `8,550` | **`78`** | `0` | `0` | `8,550`（指向 `0x004F` 管段组记录） |
| `PIDInlineInstrument` | `1,927` | **`15`** | `1,924` | `0` | `3` |
| `PIDProcessVessel` | `179` | **`14`** | `178` | `0` | `1` |
| `PIDMechanicalEquipment` | `269` | **`10`** | `266` | `0` | `3` |
| `PIDHeatTransferEquipment` | `54` | **`9`** | `54` | `0` | `0` |
| `PIDPipeline` | `4,118` | **`7`** | `0` | `4,118` | `0` |
| `PIDProcessEquipment` | `426` | **`5`** | `426` | `0` | `0` |
| `PIDInstrument` | `2,974` | **`4`** | `2,970` | `0` | `4` |
| `PIDNozzle` | `797` | **`4`** | `792` | `0` | `5` |
| `PIDPipingPort` | `18,553` | **`3`** | `0` | `18,553` | `0` |
| `PIDBranchPoint` | `885` | **`2`** | `885` | `0` | `0` |
| `PIDControlSystemFunction` | `1,988` | **`2`** | `1,988` | `0` | `0` |
| `PIDNote` | `2,026` | **`1`** | `2,019` | `0` | `7` |
| `PIDPipingBranchPoint` | `5,044` | **`1`** | `5,044` | `0` | `0` |
| `PIDProcessPoint` | `8,550` | **`1`** | `0` | `8,550` | `0` |
| `PIDSignalBranchPoint` | `356` | **`1`** | `356` | `0` | `0` |
| `PIDSignalConnector` | `1,882` | **`1`** | `0` | `0` | `1,882`（指向 `0x004F` 信号线组记录） |
| `PIDSignalPort` | `40,681` | **`1`** | `0` | `40,681` | `0` |

- **未直连根图元的精确归因**：
  1. `derived_model_object_without_drawing_representation`（`71,902` 个）：`PIDPipeline`、`PIDPipingPort`、`PIDSignalPort`、`PIDProcessPoint` 在 SPPID 模型中本身不挂 `DrawingItems` 图形表示，由所属对象或管线段派生；
  2. `graphic_oid_not_in_decoded_sheet_entities`（`10,490` 个）：其中 `10,432` 个为 `PIDPipingConnector`（`8,550`）与 `PIDSignalConnector`（`1,882`），其 `GraphicOID` 指向 `.pid` 的管段/信号线容器组记录（子直线段通过 `parent_ref` 归属该组而非直接共用该 `GraphicOID`）；其余 `58` 个（占符号类对象的 `0.25%`）为挂在图框/嵌套站点或非几何记录上的对象。

### 8.2 固定门禁读数（覆盖 `#113`、`#114`、`#119` 累积改动）

| 门禁项 | 改前读数（§3.2） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,156` 条 | **`7,162` 条**（`+6` 条测试；并发全跑时偶发像素测试单独复跑 `gate-pixel-rerun.txt` `1 passed; 0 failed`，有效失败仍仅 `1` 条既有未提交 `.pen` 字重核对） | **0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/mod.rs`、`pid_sym_missing.rs`、`pid_sym_census.rs`、`pid_variant_map.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `176 passed` | **`176 passed`** | 全绿 |

---

## 9. L0-3（#120）：样本对应关系表与识别分母核定（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `9ac724b12`（入库提交 `d3fc99080`） |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增文件 | `scripts/sppid/corpus_correspondence.py`、`scripts/sppid/test_corpus_correspondence.py` |
| 证据目录子项 | `2026-11-20-issue120/`（`red.txt`、`green.txt`、`real-correspondence.txt`、`correspondence.csv`、`correspondence-summary.md`、`corpus.manifest.json`） |

### 9.1 先红后绿与全批 `94` 套配对核验

- **先红后绿**：`red.txt` 3 条测试全部在目标断言变红（退出码 `1`）→ 实现后 `green.txt`：`python -m pytest scripts/sppid -q -p no:cacheprovider` **`179 passed`**（退出码 `0`）；写回 `correspondence` 段后再次执行 `corpus_index.py verify` 通过（零绝对路径、原 `sections` 哈希不变）。
- **全批真实语料配对读数**：

| 指标 | 实测数量 | 说明 |
|---|---:|---|
| `EXPORT_SET` `.pid` 总数 | `94` | 三件套（`.pid` + `_Data.xml` + `_Meta.xml`）齐全 **`94 / 94`**（缺失 `0`） |
| `EXPORT_DXF` 配对情况 | `94` | 精确同名 **`84`** 张 + 同音/近形字微差候选 **`10`** 张（如 `集/及`、`撬/橇`、`储存/存储`、`聚洁/聚结`，相似度 `0.9286–0.9714`），未配上图纸 `0` 张 |
| `EXPORT_PDF` 配对情况 | `94` | 精确同名 **`84`** 张 + 同上近形字候选 **`10`** 张，未配上图纸 `0` 张，全部非空 |
| **0 字节空 DXF 剔除** | **`4`** | `EXPORT_DXF` 中有 `4` 个文件字节数为 `0`（空文件），自动标记 `exact_empty_0_bytes` 并排除在识别度量分母之外 |
| **有效非空 DXF 识别分母** | **`90`** | 其中精确同名非空 `80` 张、近形字候选非空 `10` 张（合计 `90` 张供 `L0-5` / `L3-0` 实跑识别） |

---

## 10. L0-7（#121）：外部平台验收口径与减法送测规程落盘（2026-11-20）

- **落盘文件**：`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/04-external-platform-protocol.md`
- **核定要点**：
  1. 明确「外部平台最低要求未知，当前以已通过样本严格一致（`#111` `StrictVendor` + `#108` `xml_diff`）为代理标准」；
  2. 逐条登记 `RES-15` 五项待补信息（`EXT-01`–`EXT-05`）及缺省保守策略；
  3. 固化三轮以内「减法送测」单变量变体矩阵（第一轮 `00-control` + `V1-01..V1-05` 一次探测是否读 `.pid`、是否强检管网拓扑、必填业务属性、BOM/缩进字节敏感度及自研 UID 接受度）与 `receipt.json` 标准回执格式（入库提交 `849133af1`）。

---

## 11. L0-5 / L3-0（#122）：全批有效 DXF 识别对真值现状基线报告（检查点 A 达成，2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `849133af1`（`main`） |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 识别入口程序 | `examples/dxf_legend.rs`（默认规则 `assets/pid-legend.json`） |
| 新增文件 | `scripts/sppid/legend_baseline.py`、`scripts/sppid/test_legend_baseline.py` |
| 证据目录子项 | `2026-11-20-issue122/`（`red.txt`、`green.txt`、`rec_cache/`、`run1/baseline-{summary.json,report.md}`、`run2/baseline-{summary.json,report.md}`） |

### 11.1 先红后绿与可复现性验证

- **先红后绿**：`red.txt` 2 组断言测试在骨架上变红（退出码 `1`）→ 实现后 `green.txt`：`python -m pytest scripts/sppid -q -p no:cacheprovider` **`181 passed`**（退出码 `0`）。
- **可复现性**：对 `90` 张有效非空导出 DXF（总 `94` 套剔除 §9 检出的 `4` 份 `0` 字节空 DXF，`0` 读取失败）连续执行 `run1` 与 `run2` 两遍评估，`baseline-summary.json` 逐字段 100% 相等。

### 11.2 90 张有效图纸识别对真值（`_Data.xml`）核心基线读数

| 维度 | 指标 | 实测数值 | 口径与根因说明 |
|---|---|---:|---|
| SPPID 真值分母 | 图上 10 类可标记符号总数 | **`15,957`** | 设备、管件、仪表、控制功能、在线仪表、管口、页间连接符 |
| SPPID 真值分母 | 其中带非空位号符号数 | **`9,536`** | `IObject/@Name` 或分段属性非空 |
| 现有识别器输出 | 检出图块候选总数 | **`17,185`** | 含已知规则块 **`7`** 个、未登记 `unknown` 块 **`17,178`** 个（其中含说明框 `REMARKS*` `759` 个，净业务符号块 `16,426` 个，块级几何检出覆盖已超真值总数的 97%） |
| 现有识别器输出 | 已配对位号数 / 孤立位号数 | **`0` / `197`** | `unknown` 块默认不触发位号配对（`wants_tag=false`），且旧规则位号序号写死 4 位而本批为 7 位 |
| 对真值比对指标 | 类映射后符号召回率 / 精确率 | **`0.000188` / `0.000175`** | `3 / 15,957`（旧 `assets/pid-legend.json` 仅含早期消防水系统的 15 个 `$VALVE$...` 天正块名，与本批标准图块名完全正交） |
| 对真值比对指标 | 匹配项位号准确率 | **`0.000000`** | 同上，`unknown` 块未进入位号配对且位号位数不匹配 |

### 11.3 按影响实例数排序的 Top 缺口与阶段 3/4 突破路径

1. **未召回真值对象类分布（共 `15,954` 个）**：`PIDPipingComponent`（`6,713`）、`PIDInstrument`（`2,881`）、`PIDControlSystemFunction`（`1,947`）、`PIDInlineInstrument`（`1,877`）、`PIDBranchPoint`（`834`）、`PIDNozzle`（`784`）、`PIDProcessEquipment`（`422`）、`PIDMechanicalEquipment`（`268`）、`PIDProcessVessel`（`174`）、`PIDHeatTransferEquipment`（`54`）。
2. **Top 12 未登记 DXF 块名（直接指向 `L3-1` 高收益突破口）**：
   - `DCS FUNC ACCESS IN PRIME LOC`（`1,653` 次）
   - `BALL VALVE TYPE 2`（`1,511` 次）
   - `DISC SINGLE-FUNC FIELD MOUNTED`（`924` 次）
   - `_OFF-UNIT SQ`（`831` 次）
   - `2 WAY GENERIC BODY TYPE 1`（`714` 次）
   - `FLANGE TYPE 2`（`712` 次）
   - `FLANGED NOZZLE WITH BLIND`（`638` 次）
   - `PG-PRESSURE GAUGE`（`610` 次）
   - `GLOBE VALVE TYPE 1`（`487` 次）/ `GLOBE VALVE TYPE 2`（`450` 次）
   - `CONCENTRIC REDUCER`（`389` 次）
   - `BALL VALVE TYPE 1`（`349` 次）/ `PT-PRESSURE TRANSMITTER`（`300` 次）
3. **关键发现与结论（检查点 A「能认得」正式通过）**：
   - 导出 DXF 中的块名去图层后缀后（如 `BALL VALVE TYPE 2`），正是 §8 `assets/pid-class-map.json` 中 `.sym` 文件名的大写主干（`Ball Valve Type 2.sym`）！前 15 个高频块即覆盖超过 `10,000` 个实例；
   - 因此后续 `L3-1`（图例映射）与 `L3-2`（位号增强）只需：① 将块名主干与 `assets/pid-class-map.json` 建立大小写无关自动映射（过滤 `REMARKS*` 注释锚点块），② 将位号序号模式放宽至兼容 4–7 位序号与圈内双行拼接，即可一步打通主体召回与位号配对。
   - 至此，**检查点 A 三项判据（现状基线报告已出、Q1–Q13 源码问答已完、L4/L5 技术选型已定）全部达成**（入库提交 `833eb92e9`）。

---

## 12. L4-1 / L4-2 / L4-3（#123）：自有模型导出 publish XML 底座（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `833eb92e9`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/mod.rs`、`src/io/pid_publish/{mod,uid,model,classes,write}.rs` |
| 证据目录子项 | `2026-11-20-issue123/`（`red.txt`、`green-fast.txt`、`roundtrip.txt`、`roundtrip-real.txt`、`py-spec-check.txt`、`xml-diff-real.tsv`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 12.1 模块设计与先红后绿验证

- **五子模块职责落地**：
  1. `src/io/pid_publish/uid.rs`（`L4-3`）：确定性 `UUID v5` 主对象 UID 与单调不重用 `GraphicOID` 共享分配器（供 `L4` XML 与后续 `L5` `.pid` 共用），端口 `.1/.2`、分支点 `.BPT`、工艺点 `.PPT` 派生，原生端复用 `pid_parse::publish::pipeline::pipeline_uid` 合成管线 UID，按 `assets/pid-publish-spec.json` `uid_prefix` 生成 `<PREFIX>_<UID1>_<UID2>` 关系 UID，以及严格匹配 `AAAD...` 文件标识规则的 `_Meta.xml` 信封 UID 派生；
  2. `src/io/pid_publish/model.rs`（`L4-1`）：脱离 `.pid` 与数据库的自有模型发布输入 DTO（`ExportDrawing`、`ExportItem`、`ExportRelation`、`UnmappedItem`、`ExportBundle`）；
  3. `src/io/pid_publish/classes.rs`（`L4-2`）：联合加载 `assets/pid-publish-spec.json`（21 类接口/必填属性契约）与 `assets/pid-class-map.json`（237 种类变体码表元组），支持按显式 `variant_id`、`.sym` 相对路径或类高频默认变体解析接口顺序（保证 `IObject` 排首）与 `@...` 码表默认值；
  4. `src/io/pid_publish/write.rs`（`L4-1`）：严格厂商字节格式写出器（UTF-8 BOM `EF BB BF`、CRLF、`<?xml version ="1.0" encoding="UTF-8"?>`、固定 `<Container>` 属性保序、`PIDDrawing` 首元素、`0/3/6/3/2` 空格缩进），同时输出 `_Data.xml`、`_Meta.xml` 与 `_Coverage.json`（记录写出统计与未映射跳过清单）；
  5. `src/io/pid_publish/mod.rs`：对外统一入口 `export_drawing_bundle` 与完备单元测试集。
- **先红后绿**：
  - 先红（`red.txt`）：单测落盘后对骨架运行，`1 passed; 2 failed; 0 ignored`（退出码 `101`，全部命中目标断言）；
  - 转绿（`green-fast.txt`）：实现后 `cargo test --offline --locked --lib io::pid_publish::tests` 输出 **`3 passed; 0 failed; 1 ignored`**（退出码 `0`）；未设 `OCS_PID_PUBLISH_SAMPLE_XML` 时忽略测试亦干净打印跳过提示（`roundtrip.txt`）。

### 12.2 合成复杂图纸与真实单图回环导出校验

| 验证场景 | 实测读数 | 结论 |
|---|---|---|
| 合成全链路图纸（含设备、管口、阀门、在线仪表、仪表、管线、管线段、信号线段、端口、分支点、工艺点、注释及 10 类关系 + 未映射项） | Rust `StrictVendor` 校验 `_Data.xml` 与 `_Meta.xml` 均为 **`0` 违规**；`_Coverage.json` 准确列出 `items_written=15` 与 `unmapped_items` | 通过 |
| 真实样本单图回环重导出（`1,881` 个业务对象、`1,981` 条业务关系、`772` 个图形表示，产出 `_Data.xml` `1,822,449` 字节、`_Meta.xml` `1,698` 字节） | Rust `check_publish_xml_bytes`（`StrictVendor`）**`0` 违规**；Python `scripts/sppid/xml_spec_check.py`（严格模式）输出 **`checked 2 file(s), 0 violation(s)`**（退出码 `0`） | 双端严格校验器 **0 违规** |
| 真实单图重导出对参考 `_Data.xml` 的 `xml_diff.py` 逐项比对（`xml-diff-real.tsv`） | 全部 `1,881` 个业务对象 **0 缺失 / 0 多余**；全部 `1,981` 条业务关系 **0 缺失 / 0 多余**；已有属性值 **0 不一致（`DIFF_ATTR = 0`）**；共 `4,820` 行差异 100% 可解释：① `4,632` 行（`772 × 6`）来自无业务键的 `PIDRepresentation` 重新分配确定性 `UUID v5`（`GraphicOID` 100% 保持不变）；② 其余 `188` 行为回环测试未传 `variant_id` 时回退类默认首变体 `V001` 所补齐的可选接口/默认码表项 | 差异清单 100% 结构化可解释 |

### 12.3 固定门禁读数

| 门禁项 | 改前读数（§8.2） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,162` 条 | **`7,166` 条**（**`7,105` 过** / **`60` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+4` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告**（含 `4 duplicates`） | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告**（含 `4 duplicates`） | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/mod.rs` 及 `src/io/pid_publish/*.rs` 共 6 个文件全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `181 passed` | **`181 passed`** | 全绿 |

---

## 13. L3-1（#124）：外置图例到 SPPID 类变体映射规则与解析器（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `b49ed5274`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `assets/pid-sppid-legend-map.json`、`src/io/mod.rs`、`src/io/pid_convert/{mod,class_map}.rs` |
| 证据目录子项 | `2026-11-20-issue124/`（`red.txt`、`green-fast.txt`、`real-90dxf-audit.txt`、`block-audit-90dxf.json`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 13.1 先红后绿与零冲突外置架构

- **零并行分支冲突设计**：新建独立模块 `src/io/pid_convert/` 与纯 ASCII 外置规则 `assets/pid-sppid-legend-map.json`（不改动 `assets/pid-legend.json` 或 `src/io/pid_legend/*`），联合 `assets/pid-class-map.json`（237 种类变体）完成「DXF/DWG 图块与图层 → 忽略过滤 / 归一化主干 → `(sppid_class, variant_id, symbol_path)`」解析。
- **先红后绿**：
  - 先红（`red.txt`）：`0 passed; 2 failed; 1 ignored`（退出码 `101`，全部命中目标断言）；
  - 转绿（`green-fast.txt`）：`2 passed; 0 failed; 1 ignored`（退出码 `0`），验证精确主干命中、`__MIRROREDTEXT` / 前导 `_` / 尾部副本数字归一化、`DCS_` 别名、`DrawingBorder`/`REMARKS*`/`*_DWG` 过滤、显式 `block_overrides` 及未映射图层提示。

### 13.2 全批 `90` 张有效 DXF 业务图块映射覆盖率实测（`block-audit-90dxf.json`）

| 指标 | 实测数值 | 说明 |
|---|---:|---|
| 评估有效非空 DXF 图纸数 | `90` | 与 §9 / §11 识别有效分母完全一致 |
| 模型空间 `INSERT` 总数 | `17,178` | 全批图块放置总数 |
| 过滤非业务块（`ignored_inserts`） | `1,326` | 含 `DrawingBorder`、`HiddenObjects`、`Notes` 图框层与 `REMARKS*` 说明框等 |
| 净业务图块总数（`business_inserts`） | **`15,852`** | 全部进入类变体映射分母 |
| **成功映射至 SPPID 类变体数（`mapped_inserts`）** | **`15,852`** | **映射覆盖率 `100.0000%`（`unmapped_inserts = 0`）** |

按 SPPID 目标类分布：`PIDPipingComponent` `6,678`、`PIDInstrument` `2,877`、`PIDControlSystemFunction` `1,947`、`PIDInlineInstrument` `1,870`、`PIDBranchPoint` `834`、`PIDNozzle` `779`、`PIDProcessEquipment` `341`、`PIDNote` `288`（自动与 10 类可标记符号分离，不再污染符号精确率）、`PIDMechanicalEquipment` `147`、`PIDHeatTransferEquipment` `54`、`PIDProcessVessel` `37`。

### 13.3 固定门禁读数

| 门禁项 | 改前读数（§12.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,166` 条 | **`7,169` 条**（**`7,107` 过** / **`61` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/mod.rs`、`src/io/pid_convert/{mod,class_map}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |

---

## 14. L3-2 / L3-7（#125）：存量图位号识别与配对增强、三档置信度及 90 图复跑度量（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `1bb06191e`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{mod,recognize}.rs` |
| 证据目录子项 | `2026-11-20-issue125/`（`red.txt`、`green-fast.txt`、`arch.txt`、`real-90dxf-cache.txt`、`rec_cache/`、`run1/baseline-{summary.json,report.md}`、`run2/baseline-{summary.json,report.md}`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 14.1 先红后绿与四路位号配对 + 三档置信度实现

- **先红后绿**：
  - 先红（`red.txt`）：3 组合成 fixture 测试落盘对骨架运行，`0 passed; 3 failed`（退出码 `101`，全部命中目标断言）；
  - 转绿（`green-fast.txt`）：`3 passed; 0 failed; 1 ignored`（退出码 `0`），覆盖圈内双行拼接（`PG`+`0201501A` → `PG-0201501A`、`PIA`+`0201301D` → `PIA-0201301D`、`MOV`+`0201101C` → `MOV-0201101C`）、带空格 7 位阀门位号归一化（`BV 0201501B` → `BV0201501B`）及二分图最小距离唯一配对、设备包围盒配对与图层 `10` 松散几何容器恢复（`V-02019`）、页间连接符 `DWG-*` / 走向文本配对、斜杠/波浪号范围展开（`XV-0407A/0407B`）以及高/中/低三档置信度计数守恒。
- **可复现性**：对 `90` 张有效非空 DXF 生成识别缓存后连续执行 `legend_baseline.py` 两轮（`run1` 与 `run2`），产出的 `baseline-summary.json` 字节级 100% 相等（SHA-256 `e83f2aae...`）。

### 14.2 90 张有效 DXF 对 SPPID 真值（`_Data.xml`）复跑对比（#122 基线 vs #125）

| 度量项 | #122 旧基线（§11.2） | #125 新识别器实测 | 提升幅度与说明 |
|---|---:|---:|---|
| 评估有效图纸分母 | `90` | `90` | 同分母（剔除 4 份 0 字节空 DXF，`0` 读取失败） |
| SPPID 真值可标记符号分母 | `15,957`（带位号 `9,536`） | `15,957`（带位号 `9,536`） | 10 类图面符号真值不变 |
| 检出候选符号总数 | `17,185`（`unknown` `17,178`） | **`15,622`**（已知 `15,622`） | `unknown_blocks = 0`、`unmapped_rec_classes = 0` |
| **类映射符号召回率（`recall`）** | `0.000188`（`3 / 15,957`） | **`0.977941`**（**`15,605 / 15,957`**） | **`+97.78` 个百分点**（仅剩 `352` 个松散无块图形设备/管件待深化） |
| **类映射符号精确率（`precision`）** | `0.000175`（`3 / 17,185`） | **`0.998912`**（**`15,605 / 15,622`**） | **`99.89%`** |
| **匹配项位号精确一致率（`tag_accuracy`）** | `0.000000`（`0 / 3`） | **`0.895546`**（**`13,975 / 15,605`**） | 剩余差异中约 `834` 项为 SPPID 库内页间连接符内部序号（图面仅标 `DWG-*`），图面可见位号一致率约 **`94.6%`** |
| 纯位号文本层命中（`matched_on_symbol`） | `0 / 9,536` | **`8,182 / 9,536`**（`0.858012`） | 扣除图面不印出的内部 OPC 数字序号后覆盖率约 **`94.0%`** |
| 三档置信度分布（全量含 `PIDNote`） | — | `high = 12,174`、`medium = 3,736`、`low = 0` | 三档之和严格等于全量识别对象数 `15,910` |

### 14.3 固定门禁读数

| 门禁项 | 改前读数（§13.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,169` 条 | **`7,173` 条**（**`7,110` 过** / **`62` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+4` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_convert/{mod,recognize}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |

---

## 15. L4-4 / L4-5（#126）：管网派生对象合成与组合名称、公称直径换算规则（2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `76d734140`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_publish/{mod,names,relations}.rs` |
| 证据目录子项 | `2026-11-20-issue126/`（`red.txt`、`green-fast.txt`、`arch.txt`、`real-94xml-audit.txt`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 15.1 先红后绿与管网派生合成实现

- **先红后绿**：
  - 先红（`red.txt`）：`3 passed; 4 failed; 1 ignored`（退出码 `101`，全部命中目标断言）；
  - 转绿（`green-fast.txt`）：**`7 passed; 0 failed; 2 ignored`**（退出码 `0`），覆盖：
    1. `names.rs`（`L4-5`）：公制（`25` → `25 mm`）/ 英制（`6"` → 属性 `6 in`、名称内保留 `6"`；`1-1/2"` → `1-1/2 in`）及整数编码 `< 5000` / `>= 5000` 最大公约数约分换算、线号结构化拆解（兼容带保温与尾部悬空 `-`）、以及仪表/控制功能/在线仪表（`INamedInstrument`）和四类设备（`INamedEquipment`）分段属性与 `IObject/@Name` 双向回填；
    2. `relations.rs`（`L4-4`）：管网拓扑自动合成 `PIDPipeline`（确定性 `pipeline_uid`）、`PIDPipingConnector`、`PIDProcessPoint`（`.PPT` + `ProcessPointCollection`）、`PIDPipingPort`（`.1`/`.2` + `PipingPortComposition`）、三通节点 `PIDPipingBranchPoint`（`.BPT`）、管口挂设备 `EquipmentComponentComposition`、以及两端连通关系 `PipingEnd1Conn` / `PipingEnd2Conn`，合成图纸经 `export_drawing_bundle` 导出 100% 通过 `#111` `StrictVendor` 零违规校验。

### 15.2 全批 `94` 份真实 `_Data.xml` 名称与公称直径规则吻合率实测（`real-94xml-audit.txt`）

| 规则类别 | 核对实例数 | 规则精确吻合数 | 吻合率 | 不一致项归因 |
|---|---:|---:|---:|---|
| 公称直径规范化（`NominalDiameter`） | `19,671` | **`19,671`** | **`100.00%`** | 零误差（公制 `N mm` 与英制整数/带分数 `N in` 全部吻合） |
| 仪表/控制功能/在线仪表名称拼接 | `5,184` | **`5,157`** | **`99.48%`** | 其余 `27` 处为数据库历史改造遗留 `ItemTag` 与分段属性不一致（见 `03-parse-answers.md` Q5） |
| 四类设备名称拼接 | `347` | **`344`** | **`99.14%`** | 其余 `3` 处同上为数据库手工覆盖 `ItemTag` |
| 管线完整 4/5 槽位标准名称 | `4,118` | **`3,237`** | **`78.61%`** | 其余 `881` 条（`21.39%`）为数据库中未填齐公称直径或等级槽位的缺省半成品管线名（如 `-PG-1001105-F9`，见 Q5） |

### 15.3 固定门禁读数

| 门禁项 | 改前读数（§14.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,173` 条 | **`7,178` 条**（**`7,114` 过** / **`63` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+5` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_publish/{mod,names,relations}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |

---

## 16. L4-6 / L4-7（#127）：单图与批量 DWG/DXF 转 publish XML 导出入口及对账门禁（阶段 3 最小闭环打通，2026-11-20）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-20` |
| 基线提交 | `1afee04eb`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{mod,export}.rs`、`src/io/pid_publish/{classes,relations}.rs`、`examples/pid_convert.rs`、`assets/pid-xml-diff-allowlist.json`、`scripts/sppid/{convert_check,test_convert_check}.py` |
| 证据目录子项 | `2026-11-20-issue127/`（`red-py.txt`、`green-py.txt`、`red-rust.txt`、`green-fast.txt`、`arch.txt`、`real-90dxf-convert.txt`、`batch-convert-summary.json`、`strict-check-180xml.txt`、`convert-check.txt`、`convert-check-summary.json`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 16.1 双端先红后绿与对账驱动修复

- **Python 端先红后绿**：`red-py.txt` `4 failed`（退出码 `1`）→ 实现 `convert_check.py` 后 `green-py.txt` `python -m pytest scripts/sppid -q -p no:cacheprovider` 输出 **`185 passed`**（退出码 `0`）。
- **Rust 端先红后绿**：`red-rust.txt` `0 passed; 2 failed`（退出码 `101`）→ 实现 `src/io/pid_convert/export.rs`（含 2 度管段自动串联成逻辑 `PIDPipingConnector`、线号沿管段传播、`< min_tier` 跳过登记 `_Coverage.json` 及目录批量入口）与 `examples/pid_convert.rs` 后，`green-fast.txt` **`2 passed; 0 failed`**（退出码 `0`）。
- **对账门禁真实捕获并修复 3 项代码默认值偏差**：首次对全量 90 张真实 DXF 转换产物运行 `convert_check.py` 时，门禁捕获到 `IPIDTypical/@IsTypical`、`IConnector/@RepresentationsAreAllZeroLength` 默认 `"False"` 漏填以及带线号主工艺管段 `IPipingConnector/@PipingConnectorType` 默认应取 `@EE690` 三处偏差；在 `classes.rs` 与 `relations.rs` 修复后直接消除 **`13,341` 条**原始属性差异。

### 16.2 全批 `90` 张有效 DXF 一键转换与严格对账实测

| 验收环节 | 执行命令 | 实测读数 | 退出码 |
|---|---|---|---:|
| 整批转换（`L4-6`） | `cargo run --example pid_convert -- <DXF_DIR> --out <OUT>` | **`converted=90, failed=0, items=77,491, relations=71,415`**（自动跳过 4 份 0 字节空 DXF，产出 `90` 套 `_Data.xml` + `_Meta.xml` + `_Coverage.json` 共 `270` 个文件） | `0` |
| 严格厂商格式与结构门禁（`#111` `StrictVendor`） | `python scripts/sppid/xml_spec_check.py <OUT>` | **`checked 180 file(s), 0 violation(s)`**（`90` 份 `_Data.xml` + `90` 份 `_Meta.xml` 100% 零违规） | `0` |
| 覆盖报告守恒与参考 `_Data.xml` 白名单对账门禁（`L4-7`） | `python scripts/sppid/convert_check.py <OUT> --ref-dir <REF>` | **`sheets=90, spec_violations=0, coverage_errors=0, unexplained_diffs=0, allowlisted_diffs=11845, matched_named=10671/17582`**（白名单之外 **0 未解释差异**；`assets/pid-xml-diff-allowlist.json` 逐条写明数据库专有描述、建设状态、子变体码表等技术原因） | `0` |

### 16.3 固定门禁读数

| 门禁项 | 改前读数（§15.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,178` 条 | **`7,180` 条**（**`7,116` 过** / **`63` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `classes.rs`、`relations.rs`、`pid_convert/{mod,export}.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `181 passed` | **`185 passed`** | `+4` 条全绿 |

---

## 17. L5-1 / L5-3（#128）：CFB 写入面普查与空白模板种子流级往返验证（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `477b08b61`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 新增 / 修改文件 | `src/io/mod.rs`、`src/io/pid_write/{mod,surface,seed,verify}.rs` |
| 证据目录子项 | `2026-11-20-issue128/`（`red.txt`、`green-fast.txt`、`arch.txt`、`real-10seeds-audit.txt`、`seed-audit.json`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 17.1 先红后绿与 CFB 写入面分类台账（`L5-1`）

- **先红后绿**：`red.txt` `0 passed; 3 failed; 1 ignored`（退出码 `101`）→ 实现后 `green-fast.txt` **`3 passed; 0 failed; 1 ignored`**（退出码 `0`）。
- **18 个顶层流/存储写入面完整分类（未知流 `0` 个）**：
  1. `append_records`（`3` 项）：`Sheet*`（几何/文字/符号放置记录链）、`PSMcluster0`（图层与簇记录链）、`Unclustered Dynamic Attributes`（`0x0089` 属性行与 `0x00FA` 依赖组）；
  2. `sync_index`（`1` 项）：`PSMspacemap`（`'tseg'` 段头 `m_iNext` 持久 ID 分配与 `190`/`181`/`182` 反向入边槽）；
  3. `clone_symbol_site`（`2` 项）：`JSite*`（内嵌符号定义缓存存储）与 `JSitesList`（`'OLEM'` 站点 ID 表）；
  4. `rewrite_summary`（`2` 项）：`\x05SummaryInformation` 与 `\x05DocumentSummaryInformation`（保留第 1 节标准属性原字节，重写第 2 节用户字典 `_SPID = DocUID`、`_PlantName`、`_PIDTemplate`）；
  5. `passthrough_preserve`（`10` 项）：`StyleCluster`、`PSMroots`、`PSMclustertable`、`PSMsegmenttable`、`DocVersion2`、`DocVersion3`、`AppObject`、`JTaggedTxtStgList`、`Dynamic Attributes Metadata`、`TaggedTxtData`（含 0 字节 `Revision`）一律从种子原样字节保留。

### 17.2 参考数据 `10` 份真实空白模板 `.pid` 种子选定与无损往返验证（`L5-3`）

- **主选默认空白种子**：`RefData~4~682.zip` 内的通用 A1 横幅空白模板 **`A1-W-New.pid`**（`57,344` 字节，`45` 个 CFB 流，配图框模板 `A1-W - New.igr`；另备 `A0-W-New.pid`、`A2-W-New.pid`、`A3-W-New.pid` 及 `6` 份项目图框空白模板 `28,672–118,784` 字节）。
- **全量 `10 / 10` 份空白种子实测（`seed-audit.json`）**：
  1. 经 `PidWriter::write_to_bytes(&seed, &WritePlan::default())` 原样回写并用 `PidPackage::from_bytes` 重读对比 `diff_packages`：**`10 / 10` 份全部 `lossless_passthrough = true`**（`only_in_source = 0`、`only_in_written = 0`、`modified_streams = 0`、`root_clsid_match = true`、`storage_clsid_diffs = 0`、`state_bits_diffs = 0`）；
  2. 执行 `stamp_seed_drawing_identity` 注入第 2 节 `_SPID`、`_PlantName`、`_PIDTemplate` 后重打包重读：**`10 / 10` 份 `PidParser` 均精确读回注入的 32 位大写十六进制 `_SPID`**，其余非摘要流 100% 无损保留。

### 17.3 固定门禁读数

| 门禁项 | 改前读数（§16.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,180` 条 | **`7,184` 条**（**`7,119` 过** / **`64` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+4` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/mod.rs` 及 `src/io/pid_write/*.rs` 共 5 个文件全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |

---

## 18. L5-4 / L5-5（#129）：`.pid` 五族记录链增补写出器与索引一致性自检（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `c851fa214`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 新增 / 修改文件 | `src/io/pid_write/{mod,oid,records,index}.rs` |
| 证据目录子项 | `2026-11-20-issue129/`（`red.txt`、`green-fast.txt`、`arch.txt`、`real-a1-seed-roundtrip.txt`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 18.1 先红后绿、五族记录编码与 Q9 五步索引同步

- **先红后绿**：`red.txt` `3 passed; 2 failed; 2 ignored`（退出码 `101`）→ 实现后 `green-fast.txt` **`5 passed; 0 failed; 2 ignored`**（退出码 `0`）。
- **五族记录链编码（`src/io/pid_write/records.rs`，`L5-4`）**：
  1. `0x0018 igLine2d`（50B payload，毫米转图纸米坐标，写 `Default` 层 oid）；
  2. `0x0084 igLineString2d`（`24 + vc × 16`B payload，支持任意折线管段与多段线）；
  3. `0x004D igTextBox`（shape 1：UTF-16LE 文本 + 36B 放置与方向单位向量尾块，写 `Labels` 层 oid）；
  4. `0x00CE igSymbol2d`（113B payload：支持从外部 `.sym` 符号库直接克隆完整嵌套缓存存储 `/JSite<id>/*` 或无库时自动生成自包含缓存本体，实现「无缓存缺失 = 0」）；
  5. `0x0089 FreeFormAttrSet`（`P&IDAttributes`：写入与 publish XML 完全一致的 `ModelID = UID`、`DrawingID`、`ModelItemType`、`DrawingNo`、`ItemTag`）。
- **Q9 五步索引同步与一致性自检（`src/io/pid_write/{oid,index}.rs`，`L5-5`）**：
  - 扫描种子全量既有 OID 水位线（防撞号，支持跨 `8,192` 段扩展 `/PSMspacemap/0x00002000`）；
  - 同步 `/Sheet*` 与 `/Unclustered Dynamic Attributes` 链头 `live_record_count`、原地累加 `/PSMcluster0` 中 `0x0081 JSheetLayer` `+12` 对象计数、同步 `/JSitesList`（`'OLEM'`）以及 `/PSMspacemap/*` 的 `next_free_index` 与反向入边槽（`190` / `181` / `182`）；
  - 真实 `A1-W-New.pid` 空白模板 + 真实 `Ball Valve Type 2.sym` 增补实测（`real-a1-seed-roundtrip.txt`）：`chain_fault_count = 0`、`duplicate_oids = []`、`dangling_spacemap_refs = []`、`layer_count_mismatches = []`、`missing_jsites = []`；`build_normalized_geometry` 重读实体由种子 `195` 条增至 `328` 条；故意注入越界引用 `7999` 时自检器精确报错拦截。

### 18.2 固定门禁读数

| 门禁项 | 改前读数（§17.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,184` 条 | **`7,187` 条**（**`7,121` 过** / **`65` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_write/{mod,oid,records,index}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |

---

## 19. L5-6 / L5-8 / L5-9 / L6-1（#130）：DWG/DXF 一键双产物转换（`publish XML + .pid`）及 `a/b` 级往返与出图验证（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `4e115a2f8`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 新增 / 修改文件 | `src/io/pid_publish/uid.rs`、`src/io/pid_convert/{mod,export}.rs`、`examples/pid_convert.rs` |
| 证据目录子项 | `2026-11-20-issue130/`（`red.txt`、`green-fast.txt`、`real5_summary.json`、`real90_summary.json`、`real90_convert_check_ok.txt`、`arch.txt`、`pytest.txt`、`gate-cargo-test-lib.txt`、`gate-clippy-lib.txt`、`gate-clippy-test.txt`） |

### 19.1 先红后绿、跨文件 `UID`/`GraphicOID` 共享机制与三层校验闭环

- **先红后绿**：`red.txt` `2 passed; 2 failed`（退出码 `101`）→ 实现后 `green-fast.txt` **`4 passed; 0 failed`**（退出码 `0`）。
- **单次分配共享 `UID` 与 `GraphicOID`（`L5-8` / `L6-1`）**：
  1. `UidAllocator::reserve_graphic_oids` 预先合并种子 `.pid`（`SeedOidPool::from_seed`）中全部已用 OID 水位线并避开 `8,192` 段首槽位（`(oid & 0x1FFF) == 0`）；
  2. 对图幅自动从 `RefData~4~682.zip` 匹配 `A3/A2/A1/A0-W-New.pid` 空白模板种子与 `/StyleCluster` 线型/字样样式 ID，同步生成 `_Data.xml`、`_Meta.xml`、`.pid` 与 `_Coverage.json`；
  3. 同一图元在 `_Data.xml`（`PIDRepresentation.UID` / `GraphicOID` / `DrawingItems.UID2`）与 `.pid`（`/Sheet*` 图元 `oid` + `/Unclustered Dynamic Attributes` `0x0089 P&IDAttributes` 的 `described_oid` / `DrawingID` / `ModelID` + 第 2 节 `_SPID = DocUID`）中 **100% 严格相等**。

### 19.2 真实导出 DXF（5 图分位抽样 + 90 图有效全集）一键双产物与 `a/b` 级实测（`L5-6` / `L5-9` / `L6-1`）

| 批次 | 转换图数 / 失败 | 写出对象 / 关系 | 跨文件 `GraphicOID` / `ModelID` / `DrawingID` 对齐 | `_SPID == DocUID` | `a` 级索引自检 / 重读归一化实体 | `b` 级本仓重载 CAD 实体 | `b` 级 `pid-plot` PDF 图元 / 页内图元 / 总字节 | `convert_check.py` 对参考 XML | 用时 |
|---|---|---|---:|---:|---|---:|---|---|---:|
| 5 图规模分位抽样（min..max） | **`5 / 0`** | `3,572` / `2,901` | **`2,119 / 2,119`（`100%`）** | `5 / 5` | **`5 / 5` 通过** / `19,220` | `7,551` | `4,536` / `4,363` / `558,588 B` | `spec_violations=0` | `~10.6 s` |
| **90 图有效非空全集（`EXPORT_DXF`）** | **`90 / 0`** | **`77,491` / `71,415`** | **`42,861 / 42,861`（`100%`）** | **`90 / 90`** | **`90 / 90` 通过** / **`297,226`** | **`123,948`** | **`80,190` / `76,711` / `10,094,440 B`** | **`spec_violations=0`、`unexplained_diffs=0`** | **`148.9 s`（`1.65 s/图`）** |

- **关于 `c1`（SPPID 原生环境打开）状态说明**：当前机器未配置受控 SPPID 运行器（`OCS_PID_SPPID_RUNNER` 未设），按规程在每份 `_Coverage.json` 的 `pid_verification.sppid_native_c1_status` 与本账本中明确标注 **`unverified_no_sppid_runner`（SPPID 原生打开 `c1` 未验证）**，绝不冒充已过。

### 19.3 固定门禁读数

| 门禁项 | 改前读数（§18.2） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,187` 条 | **`7,189` 条**（**`7,123` 过** / **`65` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `uid.rs`、`pid_convert/{mod,export}.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `185 passed` | **`185 passed`** | **全绿** |

---

## 20. L1-2 / L1-4 / L1-5（#131）：94 张真实 `.pid` 批量打开性能、多样式字符 run 混排核查与渲染出图扩面对比（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `53ea94d76`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增文件 | `examples/pid_l1_bench.rs`、`scripts/sppid/batch_l1_eval.py`、`scripts/sppid/test_batch_l1_eval.py` |
| 证据目录子项 | `2026-11-20-issue131/`（`red.txt`、`green.txt`、`bench.json`、`bench_dev_opt0.json`、`pid_batch_report.csv`、`compare_runs.json`、`compares/`、`summary.{json,md}`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 20.1 先红后绿与评测方法说明

- **先红后绿**：`red.txt` 对骨架运行 `test_batch_l1_eval.py`（`3 failed`，退出码 `1`）→ 实现 `scripts/sppid/batch_l1_eval.py` 并补充加长图幅/符号归因单测后 `green.txt` **`4 passed`**（`pytest scripts/sppid` 全集 **`189 passed`**，退出码 `0`）。
- **评测口径**：
  1. `examples/pid_l1_bench.rs` 在单热进程中按 `examples/open_bench.rs` 相同生命周期先测量一次性字体预热（`lff + sysfont + cosmic-text`），再对 `EXPORT_SET` 全部 `94` 张真实 `.pid` 逐张独立计时 `io::load_file`（`cad_import_ms`）与编辑器场景准备（`scene_prepare_ms`：`repair_document + resolve_xrefs + build_derived_caches + prepare_open_geometry`），同步统计 `pid_parse::style_link::text_styles_for_document` 的 `TextRunStatus`（`L1-4`）并调用 `io::pid_pdf::plot_pdf` 渲染 PDF；
  2. 独立运行 `examples/pid_batch_report.rs` 交叉核验全部 `94` 张图纸导入行数与状态（`94 imported, 0 failed`）；
  3. 按 §9（`#120`）`correspondence.drawings`（`84` 张精确同名 + `10` 张近似改名候选），使用 `pid_plot_compare` 对 `94` 对渲染 PDF 与 `EXPORT_PDF` 参考图逐张测量覆盖率、多画长度、文字匹配与页面对位；所有落盘汇总均仅以 `S01..S94` 与 12 位 `pid_sha256_prefix` 标识图纸，零客户图名入库。

### 20.2 `L1-5` 94 张真实 `.pid` 批量打开与出图性能基线（`release` vs `dev`）

| 构建配置 | 图数 / 失败 | 预热 `warmup_ms` | CAD 导入总计 / 均值 / 中位数 / P95 / 最大 | 场景准备总计 / 均值 / P95 | 完整打开总计 / 均值 / 中位数 / P95 / 最大 | `plot_pdf` 出图总计 / 均值 / 中位数 / P95 | CAD 实体 / 内嵌缓存本体 / PDF 图元（页内） |
|---|---|---:|---|---|---|---|---|
| **`release`（`opt-level=3`）** | **`94 / 0`** | **`107.7 ms`** | **`153.25 s` / `1,630.3 ms` / `509.9 ms` / `7,608.7 ms` / `10,134.2 ms`** | **`5.93 s` / `63.1 ms` / `220.2 ms`** | **`159.18 s` / `1,693.4 ms` / `536.5 ms` / `7,696.0 ms` / `10,196.7 ms`** | **`92.23 s` / `981.2 ms` / `567.7 ms` / `3,371.9 ms`** | **`275,542` / `16,826` / `189,978`（`95,102`）** |
| `dev`（本仓 `opt-level=0`） | `94 / 0` | `291.0 ms` | `206.74 s` / `2,199.4 ms` / `795.9 ms` / `10,162.6 ms` / `12,972.6 ms` | `52.44 s` / `557.9 ms` / `2,101.7 ms` | `259.18 s` / `2,757.2 ms` / `1,108.2 ms` / `11,239.8 ms` / `13,175.0 ms` | `114.02 s` / `1,213.0 ms` / `783.7 ms` / `3,998.7 ms` | 同上（导出 PDF 逐项一致） |
| `pid_batch_report` 核验 | `94 / 0` | — | `180.48 s` / `1,920.0 ms` / `684.0 ms` | — | — | — | `drawn = 275,459`，`library_bodies = 0` |

- **对比 `732.1 ms/图` 基线（53 图全厂包 `38.8 s`）与热点定位**：
  1. **常规生产流程图打开速度优于基线**：`release` 下 94 张生产图完整打开**中位数为 `536.5 ms/图`**（纯导入中位数 `509.9 ms/图`），为 `732.1 ms` 基线的 **`0.733x`**（远低于 `1.5x = 1,098.2 ms` 上限）；本仓自身场景准备管线（`purge + xref + caches + prepare_open_geometry`）单图均值仅 **`63.1 ms`**（全批 `275,542` 个实体总计仅 `5.93 s`，占总打开时间 `3.7%`）。
  2. **长尾拉高算术均值的双层根因**：① 样本规模偏态——53 图全厂包中含 17 张小型测试/空壳图（总内嵌缓存 `8,757` 个，单张大型多回路图当时亦需 `4,100 ms`），而 `EXPORT_SET` 94 图全为生产交付图（总内嵌缓存 `16,826` 个，为前者的 `1.92x`），含 14 张高密度多模块图（如最慢图 `S05` `1a78323d8818` 含 `10,396` 个实体、`606` 个 `/JSite*` 子存储）；② 外部解析热点——`96.3%`（`153.25 s / 159.18 s`）的耗时位于上游依赖 `pid-parse @ a85fa10` 解析 CFB 内百量级 `/JSite*` 嵌套子存储目录项，本仓 `src/io/pid/` 与 `src/scene/` 侧无性能瓶颈。
  3. **`dev` 与 `release` 差异说明**：`Cargo.toml` 设 `[profile.dev.package] OpenCADStudio = { opt-level = 0 }` 以加速日常增量编译，导致 `dev` 下场景准备慢约 `8.8x`（`557.9 ms` vs `63.1 ms`）；评测性能一律以优化构建为准。

### 20.3 `L1-4` 多样式字符 run 混排核查结果

| 统计范围 | 文本记录总数 | `Uniform`（单样式 run） | `NoRuns`（段落默认） | `Flattened`（多样式展平） | `Unresolvable` / `LengthMismatch` | 含 `Flattened` 图纸数 |
|---|---:|---:|---:|---:|---:|---:|
| `EXPORT_SET` 全部 94 张真实 `.pid` | **`27,148`** | **`26,968`**（`99.34%`） | **`180`**（`0.66%`） | **`0`（`0.000%`）** | **`0` / `0`** | **`0 / 94`** |

- **结论**：全批 `94` 张真实生产 `.pid` 的 `27,148` 条文本记录中，不存在同一条 `TEXT` 内混合多种字符样式被展平的情形（`Flattened = 0`），结合单样式 run 早已在 `src/io/pid/styles.rs:101-136` 接通，无需额外做拆段或转 `MTEXT`。

### 20.4 `L1-2` 94 张渲染 PDF 对 `EXPORT_PDF` 参考图扩面对比与异常归因

| 子集分组 | 图纸数 | 对位通过（`within_threshold`） | 覆盖率均值 / 中位数 / P05 / 最低 | 多画长度均值 / 中位数 / P95 / 最大 (mm) | 覆盖率分桶（`=1.000` / `[0.980, 1.000)` / `<0.980`） | 文字对上 / 参考总数（比例） |
|---|---:|---:|---|---|---|---:|
| **全量 `EXPORT_SET` vs `EXPORT_PDF`** | **`94`** | **`94 / 94`（`100%`）** | **`0.995949` / `1.000000` / `0.980671` / `0.911705`** | **`5.141` / `0.000` / `21.907` / `122.764`** | **`69` / `20` / `5`**（其中 `>=0.995` 共 **`81`** 张） | **`27,062 / 27,300`（`99.13%`）** |
| 其中精确同名配对（`exact`） | `84` | `84 / 84` | `0.995566` / `0.999997` / — / `0.911705` | `5.753` / `0.000` / — / `122.764` | `62` / `17` / `5` | — |
| 其中近似改名候选（`fuzzy`） | `10` | `10 / 10` | **`0.999174` / `1.000000`** / — / **`0.995869`** | **`0.000`** / `0.000` / — / `0.000` | `7` / `3` / **`0`** | — |

- **额外验证结论**：§9（`#120`）登记的 `10` 张近似改名候选图在几何覆盖率上最低达 `0.995869`、中位数 `1.000000`、多画长度全为 `0.000 mm`，从图面几何上 100% 证实这 10 对近形字文件确系同版同图配套导出的参考 PDF。
- **`5` 张覆盖率 `< 0.980` 图纸逐张脱敏归因（全批无多画长度 `> 200 mm` 或对位失败项）**：

| 图纸编号 | `.pid` SHA-256 前缀 | 图幅 (mm) | 覆盖率 | 多画长度 (mm) | 文字匹配 | 归因层级 | 实测技术根因 |
|---|---|---|---:|---:|---|---|---|
| `S14` | `37d05c085f7e` | `1800×841` | `0.935594` | `80.581` | `782 / 818` | 参考数据 / 图框模板 | 加长 `A0+`（`1800×841 mm`）图幅：参考归档仅含标准 `A0..A3` `.igr` 模板，缺加长图框导致 `3,455.5 mm` 图框/外框线与右侧标题栏 `36` 条文字未画出且未被标准标题栏掩膜扣除；图面自身笔划配对 `9,617 / 9,642`（`99.74%`）一致 |
| `S30` | `73f4e5a08de9` | `1800×841` | `0.911705` | `0.000` | `202 / 238` | 参考数据 / 图框模板 + 嵌套 OLE | 同上缺 `1800×841 mm` 加长图框（`3,624.2 mm` 图框线 + `36` 条标题栏文字未掩膜），另有 `2` 条 `0x0013` 嵌套 OLE 框（`539.6 mm`）；图面已画笔划 `5,861 / 5,861`（**`100.00%`**）一致、`extra = 0.0 mm` |
| `S32` | `45521ea0760b` | `1800×841` | `0.942229` | `17.034` | `539 / 575` | 参考数据 / 图框模板 | 同上缺 `1800×841 mm` 加长图框（`3,624.2 mm` 图框线 + `36` 条标题栏文字未掩膜）；图面自身笔划 `8,887 / 8,889`（**`99.98%`**）一致 |
| `S74` | `d5412bd8ddfb` | `841×594` | `0.968969` | `0.000` | `144 / 150` | 标题栏副表掩膜 / 子集外符号 | 标准 `A1` 图幅左侧签署副表线（`/Sheet6` `252.7 mm` + `6` 个 2–3 字符短标注，超出标准标题栏掩膜左边界）及 `644` 子集库外 `Set Fire Point.sym`（`58.4 mm`）局部笔划差；`extra = 0.0 mm` |
| `S75` | `48338c91f1ec` | `841×594` | `0.968991` | `0.000` | `144 / 150` | 标题栏副表掩膜 / 子集外符号 | 与同系列姊妹图 `S74` 完全相同（左侧签署副表线 `252.7 mm` + `Set Fire Point.sym` `58.4 mm`，`extra = 0.0 mm`） |

### 20.5 固定门禁读数

| 门禁项 | 改前读数（§19.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,189` 条 | **`7,189` 条**（**`7,123` 过** / **`65` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | **0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告**（`--example pid_l1_bench` 亦为 **0 新增警告**） | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `examples/pid_l1_bench.rs` **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `185 passed` | **`189 passed`** | `+4` 条测试，**全绿** |

---

## 21. L3-5 / L3-6（#132）：设备与管口组合配对、规格继承及标题栏/线号属性提取核对（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `e2f43b91c`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/{mod,recognize,export}.rs`、`src/io/pid_publish/relations.rs` |
| 证据目录子项 | `2026-11-20-issue132/`（`red.txt`、`green-fast.txt`、`gen90_summary.json`、`convert_check_90.json`、`full90_audit.json`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 21.1 真值规格核实与先红后绿

- **94 份真值 `_Data.xml` 规格核实**：
  1. 全批共 `797` 个 `PIDNozzle`，**`797 / 797`（`100.00%`）** 的 `IObject/@Name` 均保持空串、全部通过 `EquipmentComponentComposition`（`UID1 = PIDNozzle, UID2 = Equipment`）挂接所属设备，其中 `514` 个带 `IPipeCrossSectionItem/@NominalDiameter`、`483` 个带 `IPipingSpecifiedItem/@PipingMaterialsClass`；
  2. `PIDDrawing` 的 `IObject/@Name` 为图纸中文标题，`IDocument/@DocTitle` 保持空串。
- **先红后绿**：`red.txt` 2 条目标断言测试在骨架上变红（`0 passed; 2 failed`，退出码 `101`）→ 实现图层 `"10"` 松散容器壳体几何泛洪重构、双层容差管口挂接、管口 `DN`/相连管段规格回填及右下角标题栏 `TitleBlockInfo` 提取后，`green-fast.txt` **`18 passed; 0 failed`**（退出码 `0`）。

### 21.2 90 张有效非空真实 DXF 全批对账结果（`L3-5 / L3-6`）

| 维度 | 指标 | 改前基线（#130） | 改后实测（#132） | 对账说明 |
|---|---|---:|---:|---|
| `L3-5` 设备与管口组合 | 检出并写出 `PIDNozzle` 数 | `779` | **`779`**（真值 `784`） | 保持召回不退化 |
| `L3-5` 设备与管口组合 | `EquipmentComponentComposition` 关系数 | `379`（`48.65%`） | **`629`（`80.74%`）** | 净增 `+250` 条；在含设备符号的图纸上挂接率达 **`629 / 700`（`89.86%`）**，另有 `79` 个位于图面无独立容器符号的纯管汇图 |
| `L3-5` 管口规格回填 | 带 `NominalDiameter` 的 `PIDNozzle` 数 | `0` | **`212`** | 来自管口旁 `DN`/寸制标注与相连已标线号 `PIDPipingConnector` |
| `L3-6` 标题栏提取 | 提取标题栏图号（`drawing_number`）图数 | `0 / 90` | **`82 / 90`（`91.11%`）** | 提取右下角标题栏图号编码并写入 `_Coverage.json` |
| `L3-6` 标题栏提取 | 提取标题栏图名并与真值 `PIDDrawing/@Name` 吻合 | `0` | **`48 / 49`（精确率 `97.96%`）** | 支持单行图名及跨行装置名+流程图名拼接；其余图纸标题栏字段存于未导出块属性内 |
| `L3-6` 线号属性拆解 | 按序号对齐 `5,678` 条 `PIDPipingConnector` 属性吻合率 | — | 等级 **`90.56%`** / 保温 **`87.76%`** / 公称直径 **`71.24%`** | 支管相对主管变径处若图面未重复标支管线号则产生直径差异（已在白名单说明） |
| 整批严格对账门禁 | `convert_check.py`（`180` 份 XML + `90` 份覆盖报告） | `0` 违规 / `0` 未解释差异 | **`spec_violations = 0`、`coverage_errors = 0`、`unexplained_diffs = 0`** | 总关系数由 `71,415` 增至 **`71,665`** |

### 21.3 固定门禁读数

| 门禁项 | 改前读数（§20.5） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,189` 条 | **`7,191` 条**（**`7,125` 过** / **`65` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_convert/{mod,recognize,export}.rs`、`relations.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `189 passed` | **`189 passed`** | **全绿** |

---

## 22. L3-3 / L3-4 / L3-8（#133）：管线族成链、端口连通与跨图页间连接符配对深化及整批回归门禁（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `c2b0c35f2`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{mod,recognize,export}.rs`、`scripts/sppid/{regression_gate,test_regression_gate}.py` |
| 证据目录子项 | `2026-11-20-issue133/`（`red-py.txt`、`green-py.txt`、`red-rs.txt`、`green-rs.txt`、`gen90_summary.json`、`convert_check_90.json`、`baseline-90.tsv`、`audit_133_summary.json`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 22.1 先红后绿与机制深化说明

- **Python 回归门禁先红后绿（`L3-8`）**：`red-py.txt` `3 failed`（退出码 `1`）→ 实现 `scripts/sppid/regression_gate.py` 后 `green-py.txt` **`3 passed`**（全集 `pytest` **`192 passed`**）。
- **Rust 管网与连通深化先红后绿（`L3-3 / L3-4`）**：`red-rs.txt` `0 passed; 2 failed`（退出码 `101`）→ 实现四向边缘中点端口、共线微断口桥接、微短刺/箭头碎片过滤、无歧义交点线号传播与跨图页间连接符配对后，`green-rs.txt` **`20 passed; 0 failed`**（退出码 `0`）。

### 22.2 90 张有效非空真实 DXF 全批管网、端口连通与跨图连接符实测（`L3-3 / L3-4 / L3-8`）

| 维度 | 指标 | 改前读数（#132） | 改后实测（#133） | 技术说明 |
|---|---|---:|---:|---|
| 整批写出总规模 | 写出对象总数 / 关系总数 | `77,491` / `71,665` | **`88,236` / `96,888`** | 净增 `+10,745` 个端口对象与 `+25,223` 条连通/归属关系 |
| `L3-4` 符号端口吸附 | 合成 `PIDPipingPort` 数 | `626` | **`11,420`（`18.2x`）** | 导出 DXF 块定义不含显式 `POINT` 图元，补齐包围盒四向边缘中点后精确吸附左右/上下接管端 |
| `L3-4` 管端连通关系 | `PipingEnd1Conn + PipingEnd2Conn` | `37,221` | **`48,243`** | 净增 `+11,022` 条管端到符号端口/连接符连通关系 |
| `L3-3` 三通与成链清理 | `PIDPipingBranchPoint` / 共线桥接 / 过滤短刺 | — / `0` / `0` | **`4,907` / `124` / `744`** | 三通分支点与真值（`5,044`）高度吻合；过滤 `744` 条流向箭头与短标引杂散线段 |
| `L3-3` 线号传播与对账 | 已标线号管段 / 对参考 XML 匹配命名对象 | — / `10,671` | **`9,526` / `10,708`** | 同层无歧义交点线号传播净增 `+37` 个命名对象精确对齐 |
| `L3-3` 管端断头守恒归因 | 全部 `27,070` 条管段共 `54,140` 个端点 | — | **`54,140 / 54,140`（`100%` 守恒）** | 接符号端口 **`13,184`**、接页间连接符 **`712`**（占 `834` 个连接符的 `85.4%`）、接三通 **`34,347`**、触设备壳体 **`809`**、开放排凝/放空自由端 **`5,088`** |
| `L3-4` 跨图页间连接符配对 | 总 `PIDBranchPoint` `834` 个（带图号 `617` 个） | `0` 对 | **本批互逆成对 `38` 对（`76` 个）** | 另含本批内单向引用 **`99`** 个、指向批外关联装置图 **`442`** 个、无图号公用工程/放空连接符 `217` 个；标题栏图号提取同步升至 **`83 / 90`（`92.22%`）** |
| `L3-8` 整批逐行回归门禁 | `regression_gate.py` + `convert_check.py` | — | **`baseline-90.tsv` 落盘，自比 `0` / 旧版异动拦截 `1`** | `180` 份 XML **`spec_violations = 0`、`coverage_errors = 0`、`unexplained_diffs = 0`** |

### 22.3 固定门禁读数

| 门禁项 | 改前读数（§21.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,191` 条 | **`7,193` 条**（**`7,127` 过** / **`65` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_convert/{mod,recognize,export}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `189 passed` | **`192 passed`** | `+3` 条测试，**全绿** |

---

## 23. LX-8 / LX-9 / L6-3（#135）：第一轮「减法送测」6 套受控包自动构建预检与阶段一总验收报告（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `dd5a498d8`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `scripts/sppid/{build_submission_round1,test_build_submission_round1}.py`、`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/05-phase1-acceptance-report.md` |
| 证据目录子项 | `2026-11-20-issue135/`（`red.txt`、`green.txt`、`round1_sanitized.json`、`arch.txt`、`pytest.txt`）及 `submissions/round-01-20261121/` |

### 23.1 先红后绿与第一轮 6 槽减法送测实物包预检读数

- **先红后绿**：`red.txt` 对骨架运行 `test_build_submission_round1.py`（`1 failed`，退出码 `1`）→ 实现 `scripts/sppid/build_submission_round1.py` 后 `green.txt` **`1 passed`**（`pytest scripts/sppid` 全集 **`193 passed`**，退出码 `0`）。
- **真实语料首轮受控送测包构建（`submissions/round-01-20261121/`）**：
  - 自动从 `EXPORT_SET` 94 套已通过真值样本中选取体积最小的三件套齐全样本（`source_pid_sha256_prefix = 81a99cefae55`），产出 6 个单变量受控槽位、`submission-manifest.json`（`manifest_sha256 = 26eb6189e08d506ac4be4828b40c607f2eea6e6c587573bb2398b7bc782e9eb8`）与 `receipt.json` 标准回填模板，**`precheck_passed = true`**：

| 槽位 | 含 `.pid` | 文件数 | 总字节数 | `StrictVendor` 违规数 | `SchemaOnly` 违规数 | 对照语义差异数 | 本地预检 |
|---|---|---:|---:|---:|---:|---:|---|
| `00-control` | 是 | `3` | `548,863` | **`0`** | **`0`** | **`0`** | **通过** |
| `01-var-xml-only`（`V1-01`） | **否** | `2` | `208,895` | **`0`** | **`0`** | **`0`** | **通过** |
| `02-var-no-topology`（`V1-02`） | 是 | `3` | `447,840` | **`0`** | **`0`** | — | **通过** |
| `03-var-minimal-attrs`（`V1-03`） | 是 | `3` | `548,283` | **`0`** | **`0`** | — | **通过** |
| `04-var-plain-xml-format`（`V1-04`） | 是 | `3` | `536,770` | **`10`**（预期格式探针） | **`0`** | **`0`** | **通过** |
| `05-var-synthetic-uids`（`V1-05`） | 是 | `3` | `548,346` | **`0`** | **`0`** | — | **通过** |

- **阶段一总验收报告落盘（`L6-3`）**：`05-phase1-acceptance-report.md` 已对照《实施方案》第 3 节全部五条总口径汇总全阶段 24 个原子提交与 §1–§23 读数，明确标注 `sppid_c1_d_precheck_status = unverified_no_sppid_runner` 及待 `RES-15` 回填的 `receipt.json` 清单。

### 23.2 门禁读数（本单仅新增纯 Python 标准库脚本与 Markdown 文档，未触碰 `.rs` 代码）

| 门禁项 | 改前读数（§22.3） | 改后实测 | 结论 |
|---|---|---|---|
| Rust 库与 `clippy`（未改 `.rs` 源码） | `7,193` 条测试，`clippy` `656` / `1,051` | 同 `dd5a498d8`（未动 `src/` 与 `examples/`） | **0 变化** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `192 passed` | **`193 passed`** | `+1` 条测试，**全绿** |

---

## 24. L2-1 M1..M5 / L2-5 / L2-6 / L2-7 / L6-2（#134）：`PID_AUTHOR` 统一模型无冲突升格引擎与编辑后存回 `.pid` 全链路闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `3ba5c3c2e`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{mod,recognize,export,promote}.rs`（零改动 `src/pid/*`、`src/io/pid/*`、`src/app/*`） |
| 证据目录子项 | `2026-11-20-issue134/`（`red.txt`、`green-fast.txt`、`real134_test.log`、`real_out/real134_summary.json`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 24.1 先红后绿与契约核验

- **先红后绿**：`red.txt` 4 条核心闭环断言在骨架上全部变红（`0 passed; 4 failed`，退出码 `101`）→ 实现 `src/io/pid_convert/promote.rs` 后 `green-fast.txt` **`24 passed; 0 failed`**（退出码 `0`）：
  1. **`M1 + M2` 幂等升格与隔离契约**：重复调用 `promote_sheet_to_author` 实测 `newly_promoted = 0`、`updated_in_place = N`；`tag_source = "manual"` 手工位号与自定义扩展属性 100% 保留不被覆盖；`props` 超 `2,048` 字节自动溢出至模型空间扩展字典分片 `XRecord`（`props_ref=`）；`io::pid_legend::purge` 仅清 `PID_SEMANTICS` 中 `legend:` 记录，`PID_AUTHOR` 毫发无损；
  2. **`M3 + L2-5` 拓扑写入与增删移同步**：管线、管路、管段（带 `SegmentEnd::joined` 端口绑定）、管件与页间连接符同步写入 `PID_AUTHOR_TOPOLOGY`；删除符号后 `sync_author_after_edit` 自动修剪记录并清除管段端点的悬挂 `peer` 引用，移动符号后自动刷新管段端点坐标，重号符号自动标 `tag_status = "duplicated"`；
  3. **`L2-6` 导入 `.pid` 语义升格**：`promote_semantics_to_author` 支持按句柄集合选择性升格或全图批量升格，在旁侧无 `_Data.xml` 时仍可从 `instance` 符号路径推断类型；
  4. **`M5 + L2-7 + L6-2` 单源导出与编辑存回 `.pid`**：`save_author_document_to_dual` 直接以 `PID_AUTHOR + TopologyTable` 为唯一权威数据源同步生成 `_Data.xml + _Meta.xml + .pid + _Coverage.json`。

### 24.2 真实中位规模生产图纸「升格 → 编辑属性与新增符号 → 存回 `.pid` → `a/b` 级闭环」实测

| 环节 | 实测指标 | 结果 |
|---|---|---|
| 第 1 遍升格（`promote_pass1`） | 升格符号 **`115`** 个、管线 **`5`** 条、管路 **`5`** 条、管段 **`50`** 条、管件 **`54`** 个、页间连接符 **`16`** 个 | `unmapped_classes = 0` |
| 第 2 遍重跑（`promote_pass2`） | `newly_promoted = 0`、**`updated_in_place = 115`** | **100% 幂等** |
| 编辑与新增对象（`L6-2`） | 修改既有阀门位号为手工 `BV-EDITED-134`，新增阀门 `BV-ADDED-134` 并执行 `sync_author_after_edit` | `duplicated_tags = 0` |
| 存回真实空白模板 `.pid` + XML | 写出对象 **`236`** 个、关系 **`184`** 条；跨文件 `GraphicOID` / `ModelID` / `DrawingID` 对齐 **`166 / 166`（`100%`）**，`_SPID == DocUID` | `StrictVendor` 零违规 |
| `a` 级（重读与 Q9 索引自检） | `a_level_index_consistent = true`，重读归一化几何实体 **`2,824`** 条 | **通过（零悬挂）** |
| `b` 级（CAD 重载与 `plot_pdf` 出图） | 本仓重载 CAD 实体 **`943`** 个，写出有效 PDF `114,084 B`（图元 **`573`**、页内图元 **`509`**） | **通过**（`c1` 标「SPPID 未验证」） |

### 24.3 固定门禁读数

| 门禁项 | 改前读数（§23.2） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,193` 条 | **`7,198` 条**（**`7,131` 过** / **`66` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+5` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/io/pid_convert/{mod,recognize,export,promote}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `193 passed` | **`193 passed`** | **全绿** |

---

## 25. L2-1 M4 / L2-2 / L2-3 / L2-4 / L3-7（#136）：属性面板读写联动、来源证据只读组与三档置信度交互校核存回闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `ac6527ca1`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/app/commands/pidprops.rs`、`src/io/pid_convert/{mod,recognize,promote}.rs`（零触碰并行活跃分支 `pid-symbol-on-main` 与 `pid-stage-c` 的全部修改文件） |
| 证据目录子项 | `2026-11-21-issue136/`（`red.txt`、`green-fast.txt`、`real136_test.log`、`real_out/real136_summary.json`、`fmt.txt`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 25.1 先红后绿与交互契约核验

- **先红后绿**：`red.txt` 4 条应用内交互单测在骨架上全部变红（`0 passed; 4 failed`，退出码 `101`）→ 实现后 `green-fast.txt` 模块内 **`9 passed; 0 failed`**（退出码 `0`）：
  1. **`L2-1 M4 + L2-2 + L2-3` 属性面板双分组与溢出保护**：选中升格或导入对象后，属性面板呈现可编辑 `P&ID 属性`（仅列位号与非下划线前缀业务属性如 `公称直径`、`对端图号`、`说明`）与只读 `P&ID 来源证据`（来源、置信度、置信度分档、SPPID 类、变体编码、符号路径、`GraphicOID`；注：因缺 `RES-12` SPPID 界面截图，按本平台标准双分组自设计并注明未对照实物）；编辑业务属性时自动透传 `>2,048 B` XRecord 分片且完整保留内部证据键；
  2. **`L2-4` DWG/DXF 图面位号标注双向联动与单步撤销**：`recognize.rs` 与 `promote.rs` 追踪符号配对的图面文字句柄 `_tag_handles`（含单行设备/阀门位号及圈内上下双行仪表位号）；面板或 `PIDSETPROP` 修改 `pid_tag` 时同步更新图面 `TEXT` / `MTEXT`（冲突显示 `？`，双行仪表圈自动拆分上下行），`UNDO` / `REDO` 一步同时回滚 `PID_AUTHOR` 与图面文字；
  3. **`L3-7` 应用内一键升格与三档置信度人工确认/驳回**：落地 `PIDPROMOTE [ALL | SELECTED | SEMANTICS]` 与 `PIDREVIEW [SUMMARY | HIGH | MEDIUM | LOW | DUPLICATES | ACCEPT | REJECT]`，支持按档位一键画布选中、`ACCEPT` 人工确认（转 `manual` + `confirmed`）与 `REJECT` 剔除假阳性（同步清理 `TopologyTable` 管件/连接符及悬挂 `SegmentEnd.peer`），均支持单步撤销；
  4. **`L6-2` 应用内 `PIDSAVEPID` 前置重号门禁与双产物写出**：`PIDSAVEPID` 前置调用 `gate_save`（存在 `duplicated` 位号立即以 `TAG_DUPLICATED_BLOCKS_SAVE` 阻断保存且不写文件），冲突消除后直接写出 `.pid + _Data.xml + _Meta.xml + _Coverage.json`。

### 25.2 真实中位规模生产图纸在 `OpenCADStudio` 应用内全链路交互验证

| 交互步骤 | 应用内命令 / 面板操作 | 实测指标与结果 |
|---|---|---|
| 1. 一键升格 | `PIDPROMOTE` | 升格业务符号 **`115`** 个（`high = 103`、`medium = 12`、`low = 0`、`duplicated_tags = 0`） |
| 2. 筛选中置信度 | `PIDREVIEW MEDIUM` | 画布自动选中全部 **`12 / 12`** 个中置信度待校核符号 |
| 3. 批量人工确认 | `PIDREVIEW ACCEPT` | `medium` 归零（`0`），**`confirmed = 12`**、`manual_tags = 12`，三档总数 `103 + 12 = 115` 严格守恒 |
| 4. 面板校核与改位号 | 选中阀门校验 `P&ID 来源证据` 并改 `pid_tag = BV-INAPP-136` | `pid_ev_source = convert:dxf` 只读组就位；配对图面 `TEXT` 实体同步更新为新位号 |
| 5. 应用内直接存回 | `PIDSAVEPID "<out>.pid" SEED "<seed_zip>" SYMDIR "<sym_dir>"` | 写出 `.pid`（`671,744 B`）与 `_Data.xml`（`338,546 B`），跨文件 `GraphicOID` / `ModelID` / `DrawingID` **`165 / 165`（`100%`）** 对齐 |
| 6. `a / b` 级闭环校验 | `verify_dual_bundle`（`PidParser` + Q9 索引 + CAD 重载 + `plot_pdf`） | `a` 级重读归一化实体 **`2,822`** 条且 `a_level_index_consistent = true`；`b` 级重载 **`940`** 个 CAD 实体并写出有效 PDF `114,039 B`（图元 **`572`**、页内 **`508`**；`c1` 标「SPPID 未验证」） |

### 25.3 固定门禁读数

| 门禁项 | 改前读数（§24.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,198` 条 | **`7,203` 条**（**`7,135` 过** / **`67` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+5` 条测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `src/app/commands/pidprops.rs`、`src/io/pid_convert/{mod,recognize,promote}.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `193 passed` | **`193 passed`** | **全绿** |

---

## 26. LX-6..LX-9 / L4-2 / #117（#137）：送测三关预检与回执收敛 CLI、类变体兜底可观测性及分级来源调查（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `13635d1f1`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `scripts/sppid/{precheck_and_receipt,test_precheck_and_receipt}.py`、`src/io/pid_publish/{classes,write,mod}.rs`、`src/io/pid_convert/{export,promote}.rs`、`examples/pid_convert.rs`、`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/06-lx-compliance-and-codelist-audit.md` |
| 证据目录子项 | `2026-11-21-issue137/`（`probe_117_report.json`、`red-py.txt`、`green-py.txt`、`round1_control_precheck.json`、`red-rs.txt`、`green-rs.txt`、`gen90_summary.json`、`fmt.txt`、`arch.txt`、`pytest.txt`、`gate-*.txt`） |

### 26.1 双端先红后绿与三关预检 / 回执收敛验证

- **Python 端先红后绿（`LX-8 / LX-9`）**：`red-py.txt` `3 failed`（退出码 `1`）→ 实现 `scripts/sppid/precheck_and_receipt.py` 后 `green-py.txt` **`196 passed`**（退出码 `0`）：
  1. `precheck` 子命令：串联第①关（`StrictVendor` 校验）、第②关（`$OCS_PID_SPPID_RUNNER open` 解析 `open-result.json`）、第③关（`$OCS_PID_SPPID_RUNNER publish` 重发布 XML 与本方 XML 逐项 `xml_diff` 对账）；未配置运行器时默认返回退出码 `2` 阻断盲目送测（显式传入 `--allow-unverified-sppid` 时验证静态第①关并标注 `unverified_no_sppid_runner`）；已在真实首轮送测包 `round-01-20261121/00-control` 上实测 `gate1 = True`、`sppid = unverified_no_sppid_runner`；
  2. `evaluate-receipt` 子命令：核对 `manifest_sha256`、待定槽位与 `00-control` 阳性对照状态，自动推导 `R1..R5` 五项平台要求并输出下一轮减法变体清单。
- **Rust 端先红后绿（`L4-2` 衔接 `#117`）**：`red-rs.txt` `0 passed; 1 failed`（退出码 `101`）→ 实现 `VariantResolutionSummary` 与 `load_class_map_from_json` / `--class-map` 后 `green-rs.txt` 全绿（退出码 `0`）。

### 26.2 全批 90 张真实 DXF 类变体兜底可观测性实测与 `#117` 全包来源调查结论

| 指标 | 90 张真实 DXF 全批实测值 | 说明 |
|---|---:|---|
| 写出对象总数（`total_items_written`） | **`88,236`** | 与 §22.2 完全一致，零字节漂移 |
| 精确变体命中（`exact_variant_id`） | **`15,910`** | 全部已导出业务符号 `100%` 精确命中 `assets/pid-class-map.json` 变体 |
| 符号路径命中（`symbol_path_match`） | `0` | 存量 DXF 已全部先经 `class_map.rs` 解析到精确 `variant_id` |
| 结构派生默认（`structural_default`） | **`72,326`** | 管段、管线、端口、工艺点、分支点等无独立符号变体的派生结构对象（`15,910 + 72,326 = 88,236` 100% 守恒） |
| **表外类默认兜底（`class_default_fallback`）** | **`0`** | **全批 90 图零静默表外兜底**（`fallback_by_class = {}`，恒定写出至 `_Coverage.json`） |
| **无变体类计数（`unmapped_class_variant`）** | **`0`** | 零缺口 |

- **`#117` 第 2 步全厂备份包实查核心结论**（全文见同目录 `06-lx-compliance-and-codelist-audit.md` §1）：
  - 扫描 `BACKUP_ORACLE` 全部 `16` 个顶层文件（含 `Export.dmp` `126` 张表、全部 `10` 卷 `RefData~4~*`、`PlantConfig.xml` 及 `SPPIDDataMap.xml` `12,087` 条 `<Rel>`）：`SPPIDDataMap.xml` 仅含工具侧 3 层 `MapEnumMapEnum` 父子边（`1,573` 条），无法推出目标 `EFSchema.xml` 的 6 层设备分级链（`EqType0..EqType5`）及跳层管件父链，且 `SPECIALTY_ITEM` 两枚举 GUID 与仪表 `@EE3F8.1` 在包内均为 `0` 字节命中；因此分级表不能从备份包单独推出，须采用「**表外计数 100% 可观测 + 外置 JSON 按厂热替换**」方案（阶段一侧已在本单全部落地）。

### 26.3 固定门禁读数

| 门禁项 | 改前读数（§25.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,203` 条 | **`7,204` 条**（**`7,136` 过** / **`67` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+1` 条 Rust 测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `classes.rs`、`write.rs`、`mod.rs`、`export.rs`、`promote.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `193 passed` | **`196 passed`** | `+3` 条 Python 测试，**全绿** |

---

## 27. L3-1..L3-4 / L4-5 / L6-1（#138）：原生存量 AutoCAD DWG/DXF 多模态符号识别融合与 2/3 段存量线号转换闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `1b1495c37`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `assets/pid-sppid-legend-map.json`、`src/io/pid_convert/{class_map,recognize,export}.rs`、`src/io/pid_publish/names.rs` |
| 证据目录子项 | `2026-11-21-issue138/`（`red.txt`、`green-fast.txt`、`legacy12_summary.json`、`legacy12_check.json`、`baseline-legacy-12.tsv`、`gen90_reg_summary.json`、`current-90.tsv`、`sanitized_138_report.json`、`cargo_test.txt`、`clippy_lib2.txt`、`clippy_test2.txt`） |

### 27.1 先红后绿与设计摘要

- **问题根因**：阶段一前序 `L3/L4/L5` 在 90 张 SPPID 导出 DXF（图块名直接对应英文 `.sym` 主干、线号为 4–6 段 SPPID 格式）上闭环，但实测 `SOURCE_DWG` 批次 12 张真实原生 AutoCAD 存量图（涵盖两套非 SPPID 图例标准：`L01..L04, L11..L12` 为天正 `$VALVE$*` 图块 + 散圆仪表圈/容器/泵；`L05..L10` 为完全炸散成散线的 49 种形状指纹图）时，改前 `pid_convert` 仅扫描 `INSERT` 图块匹配英文 `.sym` 名，导致 **12 图精确变体映射数为 `0`（`variant_exact = 0`）**，且两段式（如 `80-FS`、`150-FW`）与三段式（如 `150-FW-31001`）存量线号因段数不足 4 段被 `parse_sppid_line_number` 拒绝。
- **先红阶段**（`red.txt`，退出码 `101`）：新增 `parses_two_part_and_three_part_legacy_line_numbers` 与 `converts_legacy_autocad_blocks_circles_and_two_part_line_numbers_to_valid_dual_bundle` 两条单测，按预期因断言失败变红。
- **转绿阶段**（`green-fast.txt`，`PUB_RC=0`、`CONV_RC=0`）：
  1. 在 `assets/pid-sppid-legend-map.json` 新增纯 ASCII `legacy_ignore_classes`（过滤非 P&ID 电器辅助类 `ignore / motor / eh-switch`）与 `legacy_class_map`（将 `io::pid_legend` 产出的全部 45 个业务类别映射到 `assets/pid-class-map.json` 中带真实库内 `.sym` 的精确 `variant_id`）；
  2. 在 `src/io/pid_convert/recognize.rs` 新增 `fuse_legacy_autocad_recognition`：仅当图纸无任何命中 SPPID `.sym` 的图块（`!symbols.iter().any(|s| s.known)`）时，只读复用 `crate::io::pid_legend::recognise_with_units`（零改动 `src/io/pid_legend/*`）融合块、圆与散线形状符号、位号句柄 `tag_handles`、页间连接符对端图号及 `legacy.pipes.runs` 管段成链；并在 `export.rs` 支持无预置线号图层时的 `"PIPE"` 管段兜底采集；
  3. 在 `src/io/pid_publish/names.rs` 扩展 `parse_sppid_line_number` 与 `ParsedLineNumber::pipeline_name()` 兼容 2 段（`<公称直径>-<介质>`）与 3 段（`<公称直径>-<介质>-<序号>`）存量线号，4+ 段 SPPID 线号行为保持不变。

### 27.2 12 张真实原生 AutoCAD 存量 DXF（`L01..L12`）双产物实测与 90 张 SPPID 基准零回归验证

| 汇总指标 | 改前（`1b1495c37`） | 改后（#138） | 说明 |
|---|---:|---:|---|
| 转换成功 / 失败图数 | `12 / 0`（空壳） | **`12 / 0`** | 全部 12 张原生存量 DXF 一次产出 `_Data.xml` + `_Meta.xml` + `_Coverage.json` + `.pid` + `.pidplot.pdf` |
| **精确变体映射数（`exact_variant_id`）** | **`0`** | **`1,619`** | 覆盖 8 大 SPPID 业务类：`PIDPipingComponent=610`、`PIDInstrument=308`、`PIDInlineInstrument=250`、`PIDBranchPoint=174`、`PIDNote=136`、`PIDControlSystemFunction=101`、`PIDProcessVessel=30`、`PIDMechanicalEquipment=10` |
| **表外类默认兜底（`class_default_fallback`）** | `0` | **`0`** | `unmapped_class_variant = 0`，100% 精确命中库内 `.sym` 变体 |
| 合成管线 / 端口 / 管端连通关系 | — | **`54` / `1,124` / `3,302`** | 两段与四段存量线号全部进入 `PIDPipeline` 合成；跨图页间连接符 `174` 个（本批内互逆成对 **`12` 对 = `24` 个**，`one_way_in_batch = 0`） |
| 写出总对象数 / 总关系数 | — | **`6,867` / `7,147`** | `convert_check.py` 实测 `24 / 24` 份 XML **`spec_violations = 0`、`coverage_errors = 0`** |
| 跨文件 `GraphicOID` 对齐（`matched / xml_reps`） | — | **`3,454 / 3,454`（`100%`）** | `12 / 12` 张 `.pid` 全部通过 `a` 级（重读 `20,808` 条归一化实体 + Q9 索引零故障）与 `b` 级（CAD 重载 `10,505` 实体 + `pid-plot` PDF 页内图元 `6,972`）；`c1` 标 `unverified_no_sppid_runner` |
| **90 张 SPPID DXF 回归门禁（`baseline-90.tsv`）** | 基准 | **`passed=True, unexpected=0, expected=0`** | `items=88,236`、`relations=96,888`、`exact_variant_id=15,910` 逐图逐列 **100% 零差异**（退出码 `0`） |

#### 12 张原生 AutoCAD 存量图纸脱敏逐图明细（`L01..L12`）

| 代号 | 源 DXF SHA-256 前缀 | 高置信度 | 中置信度 | 精确变体数 | 合成管线 | 端口数 | 对象总数 | 关系总数 | `GraphicOID` 对齐 | `a/b` 级验证 | PDF 图元数 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|
| `L01` | `a0f05f81a655` | `107` | `1` | `108` | `7` | `96` | `483` | `554` | `227 / 227` | `true / true` | `560` |
| `L02` | `66913e5a4dcb` | `145` | `0` | `145` | `7` | `130` | `686` | `789` | `319 / 319` | `true / true` | `648` |
| `L03` | `28ed389e23cb` | `118` | `0` | `118` | `5` | `114` | `493` | `562` | `236 / 236` | `true / true` | `579` |
| `L04` | `c43bd94ee217` | `155` | `0` | `155` | `6` | `150` | `745` | `880` | `347 / 347` | `true / true` | `736` |
| `L05` | `4f2200b7c055` | `209` | `13` | `222` | `0` | `67` | `836` | `700` | `449 / 449` | `true / true` | `720` |
| `L06` | `135b6bf6b0a6` | `90` | `37` | `127` | `5` | `73` | `673` | `747` | `345 / 345` | `true / true` | `642` |
| `L07` | `4051ce7189a6` | `168` | `40` | `208` | `4` | `147` | `850` | `844` | `437 / 437` | `true / true` | `727` |
| `L08` | `7553b30957f1` | `180` | `39` | `219` | `5` | `151` | `849` | `854` | `444 / 444` | `true / true` | `734` |
| `L09` | `8379ca9156bb` | `143` | `30` | `173` | `5` | `123` | `692` | `694` | `356 / 356` | `true / true` | `642` |
| `L10` | `5a2218c7924d` | `68` | `44` | `112` | `2` | `49` | `415` | `382` | `225 / 225` | `true / true` | `483` |
| `L11` | `fc7451dd86cb` | `8` | `3` | `11` | `3` | `0` | `49` | `41` | `27 / 27` | `true / true` | `233` |
| `L12` | `2e16d71c2b6f` | `18` | `3` | `21` | `5` | `24` | `96` | `100` | `42 / 42` | `true / true` | `268` |

### 27.3 固定门禁读数

| 门禁项 | 改前读数（§26.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,204` 条 | **`7,206` 条**（**`7,138` 过** / **`67` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `class_map.rs`、`recognize.rs`、`export.rs`、`names.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `196 passed` | **`196 passed`** | **全绿** |

---

## 28. L2-1..L2-7 / L3-7 / L6-2（#139）：原生存量多图元/散圆/多段线图纸 `PID_AUTHOR` 升格、整组校核与 `PIDSAVEPID` 12 图全批闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `b152958c1`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_write/{oid,index}.rs`、`src/io/pid_convert/{recognize,promote,mod}.rs`、`src/app/commands/pidprops.rs` |
| 证据目录子项 | `2026-11-21-issue139/`（`red.txt`、`green_pidwrite2.txt`、`green_convert2.txt`、`green_pidprops2.txt`、`real12_inapp/real139_legacy12_inapp_summary.json`、`cargo_test.txt`、`clippy_lib.txt`、`clippy_test.txt`、`gen90_reg_summary.json`） |

### 28.1 先红后绿与四项真实断链修复

- **先红阶段**（`red.txt`，`RED139_RC=101`）：构造含散圆储罐（`Circle`）、圈内双行散圆仪表（`Circle` + 双行 `Text`）、无 `Insert` 炸散散线阀门（`Line` 簇）与多顶点 `LwPolyline` 两段式线号（`80-FS`）管线的合成原生存量图纸，运行 `promote_sheet_to_author` + `save_author_document_to_dual` 按预期因 `pipe_segments_promoted == 0` 及非 `Insert` 符号存回断链变红。
- **转绿与实测捕获修复**：
  1. **多图元符号与多折线管段保真升格（`recognize.rs` + `promote.rs`）**：`ConvertedSymbol` 新增 `member_handles`；`promote_sheet_to_author` 在 `PidAuthor.props` 以字符串保留键记录 `_at`、`_bbox`、`_member_handles`（兼容 `split_props` 属性编辑写回），屏蔽全部符号成员图元免受管段覆盖，并将 `rec.pipe_segments` 中的 `Line` / `LwPolyline` 折线段写入 `_segments` 与 `TopologyTable`；
  2. **非 `Insert` 符号与世界坐标等比映射存回（`promote.rs`）**：`save_author_document_to_dual` 优先读取 `_at` / `_bbox` 及 `Circle` / `Arc` / `LwPolyline` / `Line` 世界锚点，并在图纸世界坐标超出种子图幅时自动按包围盒等比居中映射至图框内，消除硬钳位零长线；
  3. **`SeedOidPool` 显式 `preferred_oid` 水位预留（`pid_write/{oid,index}.rs`）**：在 `apply_increments_to_seed` 入口调用 `advance_watermark_past(max_preferred)`，消除克隆 `/JSite*` 或辅助文字 `alloc_oid(None)` 提前占用后续符号 `preferred_oid` 的碰撞隐患（实测 `L01` `144 / 144` `GraphicOID` 恢复 100% 命中）；
  4. **整组图元高亮、成员散线归并确认与一键消重（`promote.rs` + `pidprops.rs`）**：`PIDREVIEW HIGH/MEDIUM/LOW/DUPLICATES` 自动展开 `_member_handles` 整组高亮，点选任一成员散线执行 `ACCEPT / REJECT` 自动归并主句柄，并新增单步可撤销 `PIDREVIEW DEDUP` 自动消解原生存量图历史同名位号冲突。

### 28.2 12 张真实原生 AutoCAD 存量图（`L01..L12`）应用内交互全批闭环实测

在 `OpenCADStudio` 应用内逐张加载全部 12 张真实原生 AutoCAD 存量图，依次执行真实命令流 `PIDPROMOTE` → `PIDREVIEW MEDIUM` → `PIDREVIEW ACCEPT` → `PIDREVIEW DEDUP` → `PIDSAVEPID`（写出 `.pid` + `_Data.xml` + `_Meta.xml` + `_Coverage.json`），并逐张执行 `#111` `StrictVendor` 校验与 `#130` `a/b` 级重读/索引/PDF 出图校验：

| 汇总指标 | 全批 12 图应用内实测值 | 说明 |
|---|---:|---|
| 跑通应用内闭环图数 | **`12 / 12`** | 含 6 张天正图块+散圆仪表图（`L01..L04, L11..L12`）与 6 张全散线形状图（`L05..L10`） |
| 升格业务符号数 / 存回精确变体数 | **`1,619` / `1,619`（`100.00%`）** | 散圆仪表/容器/泵与炸散散线阀门/仪表/DCS 功能块 **零丢失**，**`class_default_fallback = 0`** |
| `PIDREVIEW MEDIUM` 人工确认数 | **`210` 个符号（高亮选中 `914` 个成员图元）** | 炸散形状符号按整组散线在画布同步高亮选中并一次确认转 `confirmed` |
| `PIDREVIEW DEDUP` 消解历史重号数 | **`18` 个**（`L02=2, L07=12, L08=4`） | 消解后全批 `12 / 12` 通过 `gate_save` 重号门禁 |
| `PIDSAVEPID` 写出对象总数 / 关系总数 | **`5,197` / `5,076`** | `24 / 24` 份 XML 通过 `StrictVendor` **0 违规** |
| 跨文件 `GraphicOID` 对齐（`matched / xml_reps`） | **`3,044 / 3,044`（`100.00%`）** | `12 / 12` 通过 `a` 级（Q9 索引零故障）与 `b` 级（`pid-plot` PDF 页内图元合计 `6,037`）；`c1` 标 `unverified_no_sppid_runner` |
| 90 张 SPPID 基准图回归门禁（`baseline-90.tsv`） | **`passed=True, unexpected=0, expected=0`** | 逐图逐列 **100% 零差异**（退出码 `0`） |

#### 12 张原生 AutoCAD 存量图应用内 `PIDPROMOTE → PIDREVIEW → PIDSAVEPID` 脱敏逐图明细

| 代号 | 源 DXF SHA-256 前缀 | 升格符号数 | `MEDIUM` 确认数（选中图元数） | `DEDUP` 消重数 | 存回精确变体 | 写出对象 / 关系 | `GraphicOID` 对齐 | `a/b` 级验证 | PDF 图元数 |
|---|---|---:|---:|---:|---:|---:|---:|---|---:|
| `L01` | `a0f05f81a655` | `108` | `1`（`1`） | `0` | `108` | `201 / 126` | `144 / 144` | `true / true` | `380` |
| `L02` | `66913e5a4dcb` | `145` | `0`（`0`） | `2` | `145` | `316 / 241` | `211 / 211` | `true / true` | `450` |
| `L03` | `28ed389e23cb` | `118` | `0`（`0`） | `0` | `118` | `241 / 168` | `166 / 166` | `true / true` | `407` |
| `L04` | `c43bd94ee217` | `155` | `0`（`0`） | `0` | `155` | `266 / 148` | `199 / 199` | `true / true` | `428` |
| `L05` | `4f2200b7c055` | `222` | `13`（`41`） | `0` | `222` | `1,075 / 1,124` | `603 / 603` | `true / true` | `874` |
| `L06` | `135b6bf6b0a6` | `127` | `37`（`150`） | `0` | `127` | `496 / 557` | `275 / 275` | `true / true` | `558` |
| `L07` | `4051ce7189a6` | `208` | `40`（`160`） | `12` | `208` | `637 / 644` | `365 / 365` | `true / true` | `642` |
| `L08` | `7553b30957f1` | `219` | `39`（`168`） | `4` | `219` | `693 / 701` | `392 / 392` | `true / true` | `667` |
| `L09` | `8379ca9156bb` | `143` -> `173` | `30`（`130`） | `0` | `173` | `556 / 546` | `315 / 315` | `true / true` | `588` |
| `L10` | `5a2218c7924d` | `112` | `44`（`258`） | `0` | `112` | `557 / 657` | `288 / 288` | `true / true` | `538` |
| `L11` | `fc7451dd86cb` | `11` | `3`（`3`） | `0` | `11` | `53 / 52` | `28 / 28` | `true / true` | `230` |
| `L12` | `2e16d71c2b6f` | `21` | `3`（`3`） | `0` | `21` | `106 / 112` | `58 / 58` | `true / true` | `275` |

### 28.3 固定门禁读数

| 门禁项 | 改前读数（§27.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,206` 条 | **`7,209` 条**（**`7,140` 过** / **`68` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条 Rust 测试（`+2` 常驻 + `+1` 12 图实测套件），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `oid.rs`、`index.rs`、`recognize.rs`、`promote.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `196 passed` | **`196 passed`** | **全绿** |

---

## 29. LX-8 / LX-9 / L6-1 / L6-3（#140）：五类真实存量图转换件配套送测包构建器、二进制 `.dwg` 直转核验与转换回执收敛（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `5c8fdbe65`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `scripts/sppid/{build_submission_converted,test_build_submission_converted,precheck_and_receipt}.py`、`src/io/pid_convert/{export,mod}.rs`、`examples/pid_convert.rs` |
| 外部送测包与证据目录 | `submissions/round-01b-converted-20261121/`（`manifest_sha256 = e40be5b2d915fafb...`）、`2026-11-21-issue140/`（`red-py.txt`、`green-py.txt`、`red-rs.txt`、`round1b_final.txt`、`cargo_test.txt`、`clippy_lib.txt`、`clippy_test.txt`） |

### 29.1 双端先红后绿与二进制 `.dwg`（`AC1032`）无损直转核验

- **Python 端先红后绿**：`red-py.txt` `2 failed`（退出码 `1`）→ 实现 `build_submission_converted.py` 与扩展 `precheck_and_receipt.py`（支持 `package_kind = "converted_pilot"` 推导 `C1..C5` 五类转换原型验收矩阵）后 `green-py.txt` **`198 passed`**（退出码 `0`）。
- **Rust 端先红后绿**：`red-rs.txt` `0 passed; 1 failed`（退出码 `101`）→ 实现 `save_cad_file_as_binary_dwg`（校验 `AC10*` 二进制头魔数）与 `examples/pid_convert.rs --save-dwg` 后 `converts_binary_dwg_file_directly_to_valid_dual_bundle` 一次通过。
- **真实二进制 `.dwg`（`AC1032`）对原 `.dxf` 转换一致性核验**：将原生 AutoCAD 存量图 `L01` 存为二进制 `AC1032` `.dwg`（`binary_dwg_sha256_prefix = e605ccf6d6f0`）后经 `pid_convert` 直转双产物，产出 **`483` 个对象、`554` 条关系、`108` 个精确变体、`0` 表外兜底、`_Data.xml` `588,255` 字节、`227 / 227` `GraphicOID` 100% 对齐**——与原 `.dxf` 转换结果逐项完全相等。

### 29.2 五槽「真实存量图转换件」送测就绪包（`submissions/round-01b-converted-20261121/`）实测表

- 送测包清单摘要：`manifest_sha256 = e40be5b2d915fafbef97bff9f2e7e6debc442850184418fde73045c84a46e9b9`，`package_kind = "converted_pilot"`，`precheck_passed = true`，`sppid_c1_d_precheck_status = "unverified_no_sppid_runner"`（全文零绝对路径、零客户图名，统一脱敏主干 `CONV-01..CONV-05`）。

| 槽位 | 交付主干 | 源 `.pid` SHA-256 前缀 | 精确变体数 | 表外兜底 | `StrictVendor` 违规数 | `GraphicOID` 对齐 | `a/b` 级验证 | 覆盖转换原型 |
|---|---|---|---:|---:|---:|---:|---|---|
| `01-sppid-dxf-direct` | `CONV-01` | `4fa01b17fe81` | `43` | `0` | `0` | `80 / 80` | `true / true` | SPPID 导出拆分 DXF → `pid_convert` 直出双产物 |
| `02-legacy-block-circle-direct` | `CONV-02` | `6bd7bed9d245` | `108` | `0` | `0` | `227 / 227` | `true / true` | 原生 AutoCAD 图块+散圆存量图 → `pid_convert` 直出双产物 |
| `03-legacy-exploded-shape-direct` | `CONV-03` | `972d3ddb6ec0` | `127` | `0` | `0` | `345 / 345` | `true / true` | 原生 AutoCAD 全散线形状存量图 → `pid_convert` 直出双产物 |
| `04-legacy-inapp-pidsavepid` | `CONV-04` | `f6f0720170a0` | `127` | `0` | `0` | `275 / 275` | `true / true` | 原生 AutoCAD 存量图 → 应用内 `PIDPROMOTE → PIDREVIEW → PIDSAVEPID` 存回双产物 |
| `05-binary-dwg-direct` | `CONV-05` | `f5d544e5aa52` | `108` | `0` | `0` | `227 / 227` | `true / true` | 二进制 `.dwg`（`AC1032`，`e605ccf6d6f0`）→ `pid_convert` 直转双产物 |

### 29.3 固定门禁读数

| 门禁项 | 改前读数（§28.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,209` 条 | **`7,210` 条**（**`7,141` 过** / **`68` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+1` 条 Rust 测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `export.rs`、`mod.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `196 passed` | **`198 passed`** | `+2` 条 Python 测试，**全绿** |

---

## 30. L4-6 / L5-8 / L6-1（#141）：应用内标准转换命令 `PIDCONVERT`（单图/整批双产物导出、`CLASSMAP` 覆盖与 `VERIFY` 自检）闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `6e0037a59`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{export,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据目录 | `$OCS_PID_EVIDENCE_DIR/2026-11-21-issue141/`（`red.txt`、`green.txt`、`real141_test.log`、`real_out/real141_summary.json`、`cargo_test.txt`、`clippy_lib.txt`、`clippy_test.txt`、`fmt_arch_pytest.txt`） |

### 30.1 先红后绿与命令契约核验

- **先红阶段（`red.txt`）**：新增 `l4_6_pidconvert_exports_current_unpromoted_sheet_xml_and_dual_verify_without_mutating_canvas` 与 `l4_6_pidconvert_batch_converts_mixed_dxf_and_binary_dwg_directory_with_summary_and_verify` 两条单测，实测 `0 passed; 2 failed`（`RED_RC=101`）。
- **落地实现与转绿（`green.txt`）**：
  1. `src/io/pid_convert/{export,mod}.rs`：新增 `verify_published_xml_pair`、`export_document_to_dir` 与 `verify_batch_dir_strict`，统一封装内存 `Document` 单图落盘（`_Data.xml` + `_Meta.xml` + `_Coverage.json` + 可选 `.pid` + `.pidplot.pdf`）及 `#111` `StrictVendor` + `a/b` 级双端核验；转换或映射校验失败时在创建目录前立即阻断，零半成品残留。
  2. `src/app/commands/pidprops.rs`：零触碰并行工作树（未改 `utilities.rs` 与 `commands/mod.rs`），注册并实现 `PIDCONVERT`：
     - 单图模式：`PIDCONVERT "<输出目录 | 输出.pid | HERE>" [STEM <主干>] [PLANT <装置>] [SEED "<种子.pid|zip>"] [DUAL] [SYMDIR "<目录>"] [CLASSMAP "<映射.json>"] [VERIFY]`（只读转换当前活动画布 `Document`，不写入 `PID_AUTHOR` XDATA、不置 `dirty`、不污染撤销栈）；
     - 批量模式：`PIDCONVERT BATCH "<输入文件或目录>" "<输出目录>" [PLANT <装置>] [SEED "<种子.pid|zip>"] [DUAL] [SYMDIR "<目录>"] [CLASSMAP "<映射.json>"] [VERIFY] [SUMMARY "<汇总.json>"]`（自动递归遍历非空 `.dxf` 与二进制 `.dwg`，跳过 `0` 字节空文件，输出跨图连接符配对与汇总 JSON）。
  3. 复跑 `app::commands::pidprops::tests::`：**`12 passed; 0 failed`**（退出码 `0`）。

### 30.2 真实多源图纸应用内 `PIDCONVERT` 单图与 `PIDCONVERT BATCH` 端到端实测表

在 `OpenCADStudio` 应用内直接对未升格真实图纸运行 `PIDCONVERT ... VERIFY` 与 `PIDCONVERT BATCH ... VERIFY SUMMARY`（全文采用纯 ASCII 脱敏主干，`sppid_native_c1_status = "unverified_no_sppid_runner"`）：

| 执行模式 | 脱敏主干 | 源图 SHA-256 前缀 | 精确变体数 | 表外兜底 | 写出对象 / 关系 | `StrictVendor` 违规数 | `GraphicOID` 对齐 | `a` 级 / `b` 级 PDF 图元 | 原型说明 |
|---|---|---|---:|---:|---:|---:|---:|---|---|
| 单图 `PIDCONVERT` | `INAPP-SINGLE-01` | `c0dd2cc4c75d` | `115` | `0` | `645 / 685` | `0` | `302 / 302` | `true` / `727` | 中位规模真实 SPPID 拆分 DXF（未升格画布零侵入直出双产物） |
| 批量 `PIDCONVERT BATCH` | `BATCH-01-SPPID` | `75d6f761fd13` | `43` | `0` | `160 / 153` | `0` | `80 / 80` | `true` / `406` | SPPID 导出拆分 DXF |
| 批量 `PIDCONVERT BATCH` | `BATCH-02-LEG-BLK` | `a0f05f81a655` | `108` | `0` | `483 / 554` | `0` | `227 / 227` | `true` / `560` | 原生 AutoCAD 图块+散圆存量图（`.dxf`） |
| 批量 `PIDCONVERT BATCH` | `BATCH-03-LEG-EXP` | `135b6bf6b0a6` | `127` | `0` | `673 / 747` | `0` | `345 / 345` | `true` / `642` | 原生 AutoCAD 全散线形状存量图（`.dxf`） |
| 批量 `PIDCONVERT BATCH` | `BATCH-04-BIN-DWG` | `e605ccf6d6f0` | `108` | `0` | `483 / 554` | `0` | `227 / 227` | `true` / `560` | 二进制 `AC1032` `.dwg`（与原 `.dxf` 转换结果 100% 相等） |
| **批量合计（含跳过 1 份 `0 B` 空文件）** | **`4 / 4` 成功（`failed = 0`）** | — | **`386`** | **`0`** | **`1,799 / 2,008`** | **`0`（`8 / 8` XML）** | **`879 / 879`** | **`4 / 4` 通过（`2,168` 图元）** | 单条应用内命令完成 `.dxf` + `.dwg` 混合整批双产物转换与自检 |

### 30.3 固定门禁读数

| 门禁项 | 改前读数（§29.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,210` 条（`7,141` 过 / `68` 忽略 / `1` 既有 `.pen`） | **`7,213` 条**（**`7,143` 过** / **`69` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条 Rust 测试（`+2` 常规 + `+1` 真实多源集成），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `pidprops.rs`、`export.rs`、`mod.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `198 passed` | **`198 passed`** | **全绿** |

---

## 31. L2-2 / L2-6 / L2-7 / L6-2（#142）：真实 `.pid` 原图应用内 `PIDPROMOTE` 按 `OID` 归并升格、面板/`PIDINSERT` 编辑与 `PIDSAVEPID`/`PIDCONVERT` 存回双产物闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `b6ade3c73`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{promote,export,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据目录 | `$OCS_PID_EVIDENCE_DIR/2026-11-21-issue142/`（`red.txt`、`green_promote.txt`、`green_pidprops.txt`、`real142_test.log`、`real_out/real142_summary.json`、`cargo_test.txt`、`clippy_lib_final.txt`、`clippy_test_final.txt`、`fmt_arch_pytest.txt`） |

### 31.1 先红后绿与 4 处真实 `.pid` 交互断链修复

- **先红阶段（`red.txt`）**：
  - `l2_6_real_pid_stroke_group_merges_by_oid_resolves_exact_variant_and_preserves_polyline_pipes`：`RED1_RC=101`（改前 2 个多笔画符号 + 1 条 `LwPolyline` 管线被裂变为 `10` 个符号对象、`9` 个假重号冲突、`0` 条管段）；
  - `l6_2_in_app_pid_import_promote_panel_edit_pidinsert_and_pidconvert_roundtrip`：`RED2_RC=101`。
- **落地修复与转绿**：
  1. **按 `oid` 多笔画归并、精确变体映射与 `LwPolyline` 管网构建（`src/io/pid_convert/promote.rs`，零改动 `src/io/pid/*`）**：
     - 对携带 `oid` 的原生 `.pid` 导入图元按 `oid` 聚合成单个主句柄（收集 `_member_handles`、联合 `_bbox` 与中心 `_at`），过滤纯派生连接点对象（`PIDPipingPort` / `PIDPipingBranchPoint` / `PIDProcessPoint`），并将独立位号文字组自动关联进对应符号 `_tag_handles`；
     - 利用 `PID-SYMBOL-LABEL` 图层上的 `.sym` 主干名匹配 `default_legend_class_map()` 与 `default_class_map()`，获得精确 `(sppid_class, variant_id, symbol_path)`（无 `oid` 单实体保持既有行为向后兼容）；
     - 将 `.pid` 工艺管线（`Line` 与多折线 `LwPolyline`，自动剔除复杂线型短刻度）升格为 `PIPE_SEGMENT` 并写入 `TopologyTable`；扩展 `save_author_document_to_dual` 原生支持 `LwPolyline` 折线管段与新建 `PIDINSERT` 符号的目录 `.sym` 默认路径。
  2. **成员笔画面板联动、原生 `.pid` 自动路由与 `PIDCONVERT` 已编辑模型优先导出（`src/app/commands/pidprops.rs` + `src/io/pid_convert/export.rs`）**：
     - `pid_author_section` 与 `commit_pid_author_property` 通过 `resolve_owning_author_handles` 反查主句柄，使点选多笔画符号任意一根笔画均可读写其 `PID_AUTHOR`；
     - 默认 `PIDPROMOTE` 检测到 `has_native_pid_semantics` 时直接执行 `promote_semantics_to_author`；
     - 单图 `PIDCONVERT` 当画布存在已校核/手建 `PID_AUTHOR` 对象（且未指定 `RAW`）时前置执行 `gate_save` 并调用 `export_author_document_to_dir`（在克隆副本上同步，保持活动画布只读零污染）。
  3. 复跑单测：`promote::tests` **`6 passed; 0 failed`**，`pidprops::tests` **`13 passed; 0 failed`**。

### 31.2 3 张真实 `.pid` 原图应用内「打开 → `PIDPROMOTE` → 面板改位号 + `PIDINSERT` → `PIDCONVERT` & `PIDSAVEPID`」实测表

对 `EXPORT_SET` 生产 `.pid`（`P01`、`P02`）与 `VENDOR_REF` 厂商参考 `.pid`（`P03`）逐张在 `OpenCADStudio` 内执行完整交互与存回核验（`sppid_native_c1_status = "unverified_no_sppid_runner"`）：

| 脱敏编号 | 源 `.pid` SHA-256 前缀 | 原始展开图元数 | 按 `oid` 归并符号数 | 面板改位号 + `PIDINSERT` 后精确变体数 | 表外兜底 | 写出对象 / 关系 | `StrictVendor` 违规数 | `GraphicOID` 对齐 | `a` 级 / `b` 级 PDF 图元 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `P01`（`EXPORT_SET`） | `81a99cefae55` | `519` | `119`（重号 `0`） | `120` | `0` | `259 / 197` | `0` | `164 / 164` | `true` / `367` |
| `P02`（`EXPORT_SET`） | `a7c3cfe616cb` | `1,661` | `298`（历史重号 `3` 经 `DEDUP` 消解） | `299` | `0` | `711 / 559` | `0` | `442 / 442` | `true` / `713` |
| `P03`（`VENDOR_REF`） | `c568d23f3992` | `973` | `213`（历史重号 `2` 经 `DEDUP` 消解） | `214` | `0` | `438 / 320` | `0` | `291 / 291` | `true` / `534` |
| **合计（`3 / 3` 通过）** | — | **`3,153`** | **`630`** | **`633 / 633`（`100%`）** | **`0`** | **`1,408 / 1,076`** | **`0`（`12 / 12` XML）** | **`897 / 897`（`100%`）** | **`3 / 3` 通过（`1,614` 图元）** |

- **90 张 SPPID 基准图回归门禁（`baseline-90.tsv`）**：`regression_gate.py diff` **`passed=True, unexpected=0, expected=0`**（退出码 `0`）。

### 31.3 固定门禁读数

| 门禁项 | 改前读数（§30.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,213` 条（`7,143` 过 / `69` 忽略 / `1` 既有 `.pen`） | **`7,216` 条**（**`7,145` 过** / **`70` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条 Rust 测试（`+2` 常规 + `+1` 真实 `.pid` 集成），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `promote.rs`、`export.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `198 passed` | **`198 passed`** | **全绿** |

---

## 32. LX-8 / LX-9 / L6-2 / L6-3（#143）：六槽全原型转换与编辑存回试点送测包（新增 `CONV-06`）及双形态回执收敛加固（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `39f6bd939`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `scripts/sppid/{build_submission_converted,test_build_submission_converted,precheck_and_receipt,test_precheck_and_receipt}.py` |
| 外部送测包与证据目录 | `submissions/round-01b-converted-20261121/`（`manifest_sha256 = bb39b67f93d8c64d...`）、`$OCS_PID_EVIDENCE_DIR/2026-11-21-issue143/`（`red-py.txt`、`green-py.txt`、`round1b_6slots.txt`） |

### 32.1 先红后绿与双形态回执兼容核验

- **先红阶段（`red-py.txt`）**：`3 failed, 195 passed`（`RED_PY_RC=1`，验证未接入第 6 槽 `--pid-inapp-bundle` 及布尔 `"accepted": true/false` 回执字段被判为 `pending`）。
- **落地实现与转绿（`green-py.txt`）**：
  1. `scripts/sppid/build_submission_converted.py`：新增第 6 槽 `06-pid-inapp-edit-save`（脱敏主干 `CONV-06`，`archetype_key = "C6_pid_inapp_edit_save_accepted"`，CLI 参数 `--pid-inapp-bundle`），向后兼容 5 槽与完整 6 槽打包；
  2. `scripts/sppid/precheck_and_receipt.py`：新增 `_slot_status_lower`，使减法包（`R1..R5`）与转换试点包（`C1..C6`）在 `evaluate-receipt` 下同时兼容 `"status": "accepted"/"rejected"` 与协议文档布尔 `"accepted": true/false` 两种回执回填写法；
  3. 复跑 `pytest scripts/sppid`：**`198 passed`**（退出码 `0`）。

### 32.2 六槽「真实存量图转换与交互编辑件」送测就绪包（`submissions/round-01b-converted-20261121/`）实测表

- 送测包清单摘要：`manifest_sha256 = bb39b67f93d8c64daa90b06b4377ce19b5cee55efa3ea29a4e92fcdf815f8397`，`package_kind = "converted_pilot"`，`precheck_passed = true`，`sppid_c1_d_precheck_status = "unverified_no_sppid_runner"`（共 6 槽 18 个交付文件，全文零绝对路径、零客户图名）。

| 槽位 | 交付主干 | 源 `.pid` SHA-256 前缀 | 精确变体数 | 表外兜底 | `StrictVendor` 违规数 | `GraphicOID` 对齐 | `a/b` 级验证 | 覆盖转换 / 编辑原型 |
|---|---|---|---:|---:|---:|---:|---|---|
| `01-sppid-dxf-direct` | `CONV-01` | `92c09b250f80` | `43` | `0` | `0` | `80 / 80` | `true / true` | SPPID 导出拆分 DXF → `pid_convert` 直出双产物 |
| `02-legacy-block-circle-direct` | `CONV-02` | `7a817a6626a5` | `108` | `0` | `0` | `227 / 227` | `true / true` | 原生 AutoCAD 图块+散圆存量图 → `pid_convert` 直出双产物 |
| `03-legacy-exploded-shape-direct` | `CONV-03` | `17b4c5bcba05` | `127` | `0` | `0` | `345 / 345` | `true / true` | 原生 AutoCAD 全散线形状存量图 → `pid_convert` 直出双产物 |
| `04-legacy-inapp-pidsavepid` | `CONV-04` | `f6f0720170a0` | `127` | `0` | `0` | `275 / 275` | `true / true` | 原生 AutoCAD 存量图 → 应用内 `PIDPROMOTE → PIDREVIEW → PIDSAVEPID` 存回双产物 |
| `05-binary-dwg-direct` | `CONV-05` | `83d282d79557` | `108` | `0` | `0` | `227 / 227` | `true / true` | 二进制 `.dwg`（`AC1032`，`e605ccf6d6f0`）→ `pid_convert` 直转双产物 |
| `06-pid-inapp-edit-save` | `CONV-06` | `fc7b3bfb080d` | `299` | `0` | `0` | `442 / 442` | `true / true` | 既有真实 `.pid` 原图 → 应用内 `PIDPROMOTE → 面板改位号 + PIDINSERT → PIDSAVEPID` 存回双产物 |
| **合计（`6 / 6` 槽通过）** | **`CONV-01..06`** | — | **`812`** | **`0`** | **`0`（`12 / 12` XML）** | **`1,596 / 1,596`** | **`6 / 6` 通过** | 逐槽执行 `precheck_and_receipt.py precheck --allow-unverified-sppid` 全部 `gate1=True` |

### 32.3 固定门禁读数

| 门禁项 | 改前读数（§31.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,216` 条（`7,145` 过 / `70` 忽略 / `1` 既有 `.pen`） | **`7,216` 条**（本单未改动 `.rs` 源码，与 `39f6bd939` 一致） | **0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | 无 `.rs` 修改（`new=0`） | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `198 passed` | **`198 passed`** | **全绿** |

---

## 33. LX-2 / LX-4 / LX-9 / L6-3（#144）：第二轮二分送测包构建器（`V2-01..04`）、`LX-2` 运行器脚手架与 `LX-4` `E1..E3` 探针及回执收敛闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `2098e5ff8`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_write/{verify,mod}.rs`、`examples/pid_round2_probes.rs`、`scripts/sppid/{build_submission_round2,test_build_submission_round2,sppid_runner_template,precheck_and_receipt}.*` |
| 外部送测包与证据目录 | `submissions/round-02-bisect-20261121/`（`manifest_sha256 = 905ad0bd5c0ed0c8...`）、`submissions/lx4-sppid-probes-20261121/`（`manifest_sha256 = 7b6d314670908336...`）、`$OCS_PID_EVIDENCE_DIR/2026-11-21-issue144/` |

### 33.1 双端先红后绿与 `LX-2` 运行器契约核验

- **Python 端先红后绿**：`red-py.txt` `2 failed, 198 passed`（`RED_PY_RC=1`）→ 落地 `sppid_runner_template.ps1`（100% 7-bit ASCII Windows PowerShell 5.1 脚手架，支持 `open / publish / restore` 与无 BOM JSON 输出）、`build_submission_round2.py` 与 `precheck_and_receipt.py` 扩展（支持 `round2_bisect` `B1..B4` 与 `lx4_acceptance` `E1..E3` 收敛）后 `green-py.txt` **`200 passed`**（退出码 `0`）。
- **Rust 端先红后绿**：`red-rs.txt` `0 passed; 1 failed`（`RED_RS_RC=101`）→ 落地 `repack_pid_bytes_lossless`、`stamp_pid_summary_probe` 与 `examples/pid_round2_probes.rs` 后 `io::pid_write::` **`6 passed; 0 failed`**（退出码 `0`）。

### 33.2 第二轮定向二分送测包（`submissions/round-02-bisect-20261121/`）实测表

- 清单摘要：`manifest_sha256 = 905ad0bd5c0ed0c88c9abb743f9f6a0e71e4a5b7a6c77cd185149760f53dc676`，`package_kind = "round2_bisect"`，`precheck_passed = true`（5 槽 15 文件，全文零绝对路径、零客户图名）。

| 槽位 | 交付主干 | `.pid` 字节数（SHA-256 前缀） | `_Data.xml` 字节数 | `StrictVendor` 违规数 | 本地预检 | 二分探测目标 |
|---|---|---|---:|---:|---|---|
| `00-control` | `R2-CTRL-00` | `339,968`（`81a99cefae55`） | `206,753` | `0` | **通过** | 零改动原样阳性对照 |
| `01-v2-cfb-repack` | `R2-V2-01` | `339,968`（`74dbb9e6181b`） | `206,749` | `0` | **通过** | 流级无损 `PidWriter` 重打包 `.pid`（探测平台对 `cfb` 目录重排接受度 `B1`） |
| `02-v2-single-vessel-seed` | `R2-V2-02` | `57,344`（`26077035e5d6`） | `2,309` | `0` | **通过**（`1 / 1` `GraphicOID` 对齐） | 空白模板 `A1-W-New.pid` + 单台容器 `V-1001` 最小双产物（`B2` / `RES-14`） |
| `03-v2-piping-no-signal` | `R2-V2-03` | `339,968`（`81a99cefae55`） | `168,535` | `0` | **通过** | 保留全部工艺管网，单变量剥离仪表信号拓扑（`B3`） |
| `04-v2-leaf-codelist-only` | `R2-V2-04` | `339,968`（`81a99cefae55`） | `205,588` | `0` | **通过** | 保留末级类型码表，单变量置空上级分类父链属性（`B4` / `#117`） |

### 33.3 `LX-4` SPPID 接受度递进实验探针包（`submissions/lx4-sppid-probes-20261121/`）实测表

- 清单摘要：`manifest_sha256 = 7b6d3146709083361a82c4c2dab595dcb5ab45809f9a7ff2cf2ff809ec4ca013`，`package_kind = "lx4_acceptance"`，`precheck_passed = true`（3 槽 9 文件，全部通过 `sppid_runner_template.ps1 --dry-run` 三关契约验证）。

| 递进实验槽位 | 交付主干 | `.pid` 字节数（SHA-256 前缀） | `StrictVendor` 违规数 | 实验目标 |
|---|---|---|---:|---|
| `E1-byte-identical` | `LX4-E1` | `339,968`（`81a99cefae55`） | `0` | 字节完全相同副本放回，验证受控运行器与项目环境基线 |
| `E2-metadata-stamp` | `LX4-E2` | `339,968`（`0bf5ac880bcc`） | `0` | 仅改第 2 节 `_PlantName` 单点摘要属性，探测 SPPID 是否强检文件校验和/修改戳 |
| `E3-foreign-single-vessel` | `LX4-E3` | `57,344`（`26077035e5d6`） | `0` | 从未在数据库登记的空白模板 + 单容器 `.pid`，直接验证 `c1` 外来文件可打开性 |

### 33.4 固定门禁读数

| 门禁项 | 改前读数（§32.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,216` 条（`7,145` 过 / `70` 忽略 / `1` 既有 `.pen`） | **`7,217` 条**（**`7,146` 过** / **`70` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+1` 条 Rust 测试，**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `verify.rs`、`mod.rs`、`examples/pid_round2_probes.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `198 passed` | **`200 passed`** | `+2` 条 Python 测试，**全绿** |

---

## 34. L3-6 / RES-11 / V1-03（#145）：外置设备表/管线表（`XLSX/CSV/TSV/JSON`）属性回填接口与 `PIDProcessPoint` 温压自动路由闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `f3b2c556a`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/external_props.rs`、`src/io/pid_convert/{mod,export,promote}.rs`、`examples/pid_convert.rs`、`src/app/commands/pidprops.rs` |
| 外部证据目录 | `$OCS_PID_EVIDENCE_DIR/2026-11-21-issue145/`（`red.txt`、`green_extprops.txt`、`green_pidprops.txt`、`real145_test.log`、`real_out/real145_summary.json`、`reg90_diff.txt`、`cargo_test.txt`、`clippy_lib.txt`、`clippy_test.txt`、`fmt_arch_pytest.txt`） |

### 34.1 先红后绿与多格式外置工程表 + `.PPT` 温压自动路由设计

- **先红阶段（`red.txt`）**：`loads_multisheet_xlsx_csv_and_json_routes_process_point_temp_pressure_and_keeps_strict_vendor` `0 passed; 1 failed`（`RED_RC=101`）。
- **落地实现与转绿**：
  1. `src/io/pid_convert/external_props.rs`：零新增外部 crate（复用 `calamine` 与 `serde_json`），原生支持 `.xlsx` / `.xlsm` / `.xls`（自动扫描全部工作表）、`.csv`、`.tsv`、`.json`；同时支持精确 `<Interface>.<Attribute>` 表头与中英双语工程表头（`位号/ItemTag/LineNumber`、`设备名称/Description`、`公称直径/DN`、`管道等级/Spec`、`保温规格/InsulSpec`、`介质/FluidCode`、`设计压力/PressureMax`、`设计温度/PhaseTemperatureMax`、`操作压力/PressureBase`、`操作温度/PhaseTemperatureBase`）；
  2. **SPPID `PIDProcessPoint` 温压路由与 `StrictVendor` 白名单守门**：管线表命中 `PIDPipeline` 时，自动沿 `PipingConnectors` + `ProcessPointCollection` 关系链将温压属性写入 `<conn_uid>.PPT`（`IBulkMaxProcessPoint` / `IBulkBaseProcessPoint` / `IBulkMinProcessPoint`），将管道等级/保温规格传播至所属 `PIDPipingConnector`，并由 `default_publish_spec()` 严格校验类/接口允许集，自动过滤无关杂列；
  3. **全入口接线**：`ConvertOptions::external_props_path`、`examples/pid_convert.rs --external-props <FILE>` 以及应用内 `PIDCONVERT`（单图与 `BATCH`）和 `PIDSAVEPID` 的 `PROPS "<FILE>"`，结果统计写入 `_Coverage.json` `external_props_applied`；
  4. 复跑单测：`external_props::tests` **`1 passed; 0 failed`**，`pidprops::tests` **`14 passed; 0 failed`**。

### 34.2 真实生产 DXF + 双工作表 `.xlsx`（设备表 + 管线表）CLI 与应用内双路径实测

| 验证项 | 未加 `PROPS` 基线 | 加双工作表 `.xlsx`（CLI `--external-props` / 应用内 `PIDCONVERT ... PROPS`） | 说明 |
|---|---:|---:|---|
| 源图 SHA-256 前缀 | `c0dd2cc4c75d` | `c0dd2cc4c75d` | 中位规模真实 SPPID 导出拆分 DXF |
| 工程表加载行数 / 匹配图面对象数 | `0 / 0` | **`127` 行 / `183` 个对象** | 同时覆盖 `EquipmentAndValves` 与 `LineSchedule` 两个工作表 |
| 更新 `<conn_uid>.PPT` 工艺点数 | `0` | **`59` 个** | 非空 `PressureMax` 工艺点由 **`0` 升至 `59` 个** |
| 合规注入属性数 / 安全过滤杂列次数 | `0 / 0` | **`153` 项 / `135` 次** | 全部输出 XML 通过 `#111` `StrictVendor` **0 违规** |
| 双产物对齐与 `a/b` 级验证 | `302 / 302` | **`302 / 302`（`100%`）** | `a_valid = true`，`b` 级 PDF 页内图元 `727`，`class_default_fallback = 0` |
| 默认配置 90 张基准图回归门禁 | `baseline-90.tsv` | **`passed=True, unexpected=0, expected=0`** | 未传 `external_props_path` 时逐图逐列 **100% 零差异**（退出码 `0`） |

### 34.3 固定门禁读数

| 门禁项 | 改前读数（§33.4） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,217` 条（`7,146` 过 / `70` 忽略 / `1` 既有 `.pen`） | **`7,220` 条**（**`7,148` 过** / **`71` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+3` 条 Rust 测试（`+2` 常规 + `+1` 真实 `.xlsx` 集成），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | 6 个新增与修改 `.rs` 文件全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `200 passed` | **`200 passed`** | **全绿** |

---

## 35. L2-6 / L2-7 / L6-2（#146）：无伴随 XML 纯裸 `.pid` 放置边界归并升格与 `VENDOR_REF` + `BACKUP_ORACLE` 8 图应用内全批核验闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `d3de3b0cd`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/promote.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-21-issue146/`（`red.txt`、`green_promote.txt`、`green_pidprops.txt`、`real_vendor_and_bare_pids.txt`、`real_out/real146_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 35.1 先红后绿与设计摘要

- **问题根因**：`#142` 已打通带伴随 `<stem>_Data.xml` 的真实 `.pid` 原图按 `oid` 归并升格，但《智能PID平台-阶段一实施方案.md》`L2-6` 明确要求「`_Data.xml` 缺省时仍能显示基本身份并升格编辑存回」（典型场景为全厂备份包 `BACKUP_ORACLE` 解包出的纯裸 `.pid` 文件）。在无伴随 `_Data.xml` 时，`load_pid` 产出的 `PID_SEMANTICS` 全部 `oid == None`，原回退分支逐笔画按 `"ent:<handle>"` 裂变（例如 1 台 4 笔画阀门裂变为 4 个重号符号）、未按 `LegendClassMap` 过滤忽略类符号、未就近配对散落位号文字，也未将无 `oid` 的管线实体配对进入 `TopologyTable`。
- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/io/pid_convert/promote.rs` 新增 `l2_6_xml_free_bare_pid_merges_placement_runs_pairs_nearby_tags_and_rebuilds_dual`（构造无 `oid` 纯裸 `.pid` 展开实体：容器 5 笔画 + 结尾 `role=symbol-label` + 邻近位号文字 `V-3301`、阀门 3 笔画 + 邻近位号 `XV-3302`、忽略类标题栏符号 `TITLEBLOCK` 及带线号 `100-PW-3301-CS150` 的管线段），改前因符号裂变为 `8` 个（预期 `2` 个）断言失败变红。
- **转绿阶段**（`green_promote.txt` `7 passed; 0 failed`、`green_pidprops.txt` `14 passed; 0 failed`）：
  1. **纯裸 `.pid` 放置边界归并**：在 `promote_semantics_to_author` 中识别无 `oid` 纯裸 `.pid` 实体——`load_pid` 将每次 `.sym` 放置展开为连续带相同 `extent=(x1,y1,x2,y2)` 的几何笔画并在末尾紧跟 `role=symbol-label` 隐藏 `Text`（携带 `.sym` 主干名），按该放置边界将整组笔画归并为单一 `AuthorSymbol`（`group_key = "bare_sym:..."`，写入完整 `_member_handles`）；
  2. **忽略类过滤与精确变体映射**：利用结尾 `symbol-label` `.sym` 主干名查询 `LegendClassMap`，自动跳过 `is_ignored` 非业务符号并获得精确 `variant_id`（`class_default_fallback = 0`）；
  3. **可见位号/线号文字配对与逆向拓扑重建**：对无 `extent`、无 `role` 的散落 `Text`/`MText`（`BareFreeText`），在无预设位号时按包围盒距离贪心一对一绑定可见设备/仪表位号并写入 `_tag_handles`，同时将无 `extent` 的 `Line`/`LwPolyline` 管线段配对邻近线号文字升格进入 `TopologyTable`，支持应用内 `PIDSAVEPID` 逆向重建完整 `_Data.xml` + `_Meta.xml` + `.pid` 双产物。

### 35.2 全批 5 张厂商验收参考 `.pid`（`V01..V05`）+ 3 张无 XML 纯裸备份 `.pid`（`B01..B03`）应用内实测

| 代号 | 样本类别 | 源 `.pid` SHA-256 前缀 | 展开模型实体数 | 归并升格符号数 | 精确变体数 / 兜底 | 写出对象数 | 写出关系数 | `GraphicOID` 对齐 | `a/b` 级验证 | PDF 图元数 |
|---|---|---|---:|---:|---:|---:|---:|---:|---|---:|
| `V01` | `VENDOR_REF`（含超大型全集） | `c568d23f3992` | `973` | `62` | `62 / 0` | `374` | `452` | `178 / 178` | `true / true` | `570` |
| `V02` | `VENDOR_REF`（含超大型全集） | `69d8bdff3aaa` | `1,182` | `72` | `72 / 0` | `494` | `600` | `227 / 227` | `true / true` | `659` |
| `V03` | `VENDOR_REF`（含超大型全集） | `778c9395d439` | `1,331` | `83` | `83 / 0` | `477` | `534` | `226 / 226` | `true / true` | `679` |
| `V04` | `VENDOR_REF`（含超大型全集） | `655e7281f51a` | `2,167` | `154` | `154 / 0` | `845` | `978` | `392 / 392` | `true / true` | `886` |
| `V05` | `VENDOR_REF`（超大型 `5,576` 实体） | `ecc602494c4d` | `5,576` | `325` | `325 / 0` | `2,120` | `2,504` | `977 / 977` | `true / true` | `1,638` |
| `B01` | `BACKUP_ORACLE`（**纯裸无 XML**） | `837d439e2e52` | `899` | `61` | `61 / 0` | `343` | `385` | `157 / 157` | `true / true` | `493` |
| `B02` | `BACKUP_ORACLE`（**纯裸无 XML**） | `6f83a78c5445` | `1,028` | `62` | `62 / 0` | `499` | `642` | `231 / 231` | `true / true` | `578` |
| `B03` | `BACKUP_ORACLE`（**纯裸无 XML**） | `a7c3cfe616cb` | `1,661` | `110` | `110 / 0` | `706` | `848` | `344 / 344` | `true / true` | `711` |
| **合计（8 图）** | **`5` 参考 + `3` 纯裸无 XML** | — | **`14,817`** | **`929`** | **`929 / 0`** | **`5,858`** | **`6,943`** | **`2,732 / 2,732`（`100%`）** | **`8/8` 全过** | **`6,214`** |

- **`StrictVendor` 合规性**：全部 `16 / 16` 份生成的 `_Data.xml` 与 `_Meta.xml`（含由纯裸 `.pid` 逆向重建的 `B01..B03` 6 份 XML）通过 `#111` `StrictVendor` **0 违规**（`c1` 按规程标 `unverified_no_sppid_runner`）。

### 35.3 固定门禁读数

| 门禁项 | 改前读数（§34.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,220` 条（`7,148` 过 / `71` 忽略 / `1` 既有 `.pen`） | **`7,222` 条**（**`7,149` 过** / **`72` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 8 图真实 `.pid` 集成），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `promote.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `200 passed` | **`200 passed`** | **全绿** |

---

## 36. LX-8 / LX-9 / L3-6 / L2-6 / L6-3（#147）：八槽全原型转换试点送测包升级（新增 `CONV-07` 外置工程表温压回填件与 `CONV-08` 纯裸 `.pid` 逆向双产物件）及 `C1..C8` 跨槽诊断收敛闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `f7ad35999`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `scripts/sppid/{build_submission_converted,test_build_submission_converted,precheck_and_receipt}.py` |
| 外部证据子项 | `2026-11-21-issue147/`（`red-py.txt`、`green-py.txt`、`round1b_8slots.txt`、`cargo_test.txt`）与 `submissions/round-01b-converted-20261121/`（8 槽 24 文件） |

### 36.1 先红后绿与设计摘要

- **先红阶段**（`red-py.txt`，`RED_RC=1`）：在 `scripts/sppid/test_build_submission_converted.py` 新增 `test_build_submission_converted_supports_eight_slots_gates_external_props_and_derives_cross_slot_diagnostics`，验证 `--external-props-bundle`（`CONV-07`）与 `--bare-pid-bundle`（`CONV-08`）打包、外置属性注入强检及跨槽对比诊断归因，运行按预期失败变红。
- **转绿阶段**（`green-py.txt`，`201 passed`）：
  1. 扩展 `scripts/sppid/build_submission_converted.py`（向后兼容 5/6/7/8 槽）：新增第 7 槽 `07-sppid-dxf-external-props`（`CONV-07`，`C7_external_props_schedule_accepted`，强检 `_Coverage.json` `external_props_applied.attributes_injected > 0` 并记录 `external_props_process_points_updated`）与第 8 槽 `08-bare-pid-inapp-rebuild`（`CONV-08`，`C8_bare_pid_rebuild_accepted`，记录 `bare_pid_rebuilt_xml = true`）；
  2. 扩展 `scripts/sppid/precheck_and_receipt.py` `evaluate-receipt`：对 `converted_pilot` 包输出 `C1..C8` 全量判定并自动派生跨槽对比 `diagnostic_hints`（例如当 `01-sppid-dxf-direct` 被拒而 `07-sppid-dxf-external-props` 通过时给出 `"external_schedule_props_required_for_dxf"`；当 `06-pid-inapp-edit-save` 通过而 `08-bare-pid-inapp-rebuild` 被拒时给出 `"companion_xml_or_schedule_needed_for_bare_pid"`）。

### 36.2 重建八槽全原型转换试点送测包（`submissions/round-01b-converted-20261121/`，8 槽 24 文件）实测

- 清单摘要：**`manifest_sha256 = 325551c26454b7810fde673ad67639dd0259368caf5c5b3512a5ed3a6fa5a854`**，`precheck_passed = true`（零本机盘符路径、零客户图名，全部 `8 / 8` 槽通过 `precheck --allow-unverified-sppid` Gate 1 零违规）。

| 槽位 | 交付主干 | 原型验收键 | 精确变体数 / 兜底 | `StrictVendor` 违规 | `GraphicOID` 对齐 | `a/b` 级验证 | 新增专属核验读数 |
|---|---|---|---:|---:|---:|---|---|
| `01-sppid-dxf-direct` | `CONV-01` | `C1_sppid_dxf_accepted` | `43 / 0` | `0` | `80 / 80` | `true / true` | 与 `CONV-07` 构成外置表对照基线 |
| `02-legacy-block-circle-direct` | `CONV-02` | `C2_legacy_block_circle_accepted` | `108 / 0` | `0` | `227 / 227` | `true / true` | 与 `CONV-05` 构成 `.dxf`/`.dwg` 对照 |
| `03-legacy-exploded-shape-direct` | `CONV-03` | `C3_legacy_exploded_shape_accepted` | `127 / 0` | `0` | `345 / 345` | `true / true` | 炸散多散线形状直转 |
| `04-legacy-inapp-pidsavepid` | `CONV-04` | `C4_inapp_pidsavepid_accepted` | `127 / 0` | `0` | `275 / 275` | `true / true` | 原生存量图应用内交互存回 |
| `05-binary-dwg-direct` | `CONV-05` | `C5_binary_dwg_accepted` | `108 / 0` | `0` | `227 / 227` | `true / true` | `binary_dwg_header = "AC1032"` |
| `06-pid-inapp-edit-save` | `CONV-06` | `C6_pid_inapp_edit_save_accepted` | `299 / 0` | `0` | `442 / 442` | `true / true` | 既有带 XML `.pid` 应用内编辑存回 |
| **`07-sppid-dxf-external-props`** | **`CONV-07`** | **`C7_external_props_schedule_accepted`** | **`115 / 0`** | **`0`** | **`302 / 302`** | **`true / true`** | **`attributes_injected = 153`、`.PPT = 59`** |
| **`08-bare-pid-inapp-rebuild`** | **`CONV-08`** | **`C8_bare_pid_rebuild_accepted`** | **`110 / 0`** | **`0`** | **`344 / 344`** | **`true / true`** | **`bare_pid_rebuilt_xml = true`** |
| **合计（8 槽 24 文件）** | `CONV-01..08` | `C1..C8` | **`1,037 / 0`** | **`0`（`16/16` XML）** | **`2,242 / 2,242`（`100%`）** | **`8/8` 全过** | **覆盖全部 8 类真实工程输入形态** |

### 36.3 固定门禁读数

| 门禁项 | 改前读数（§35.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,222` 条（`7,149` 过 / `72` 忽略 / `1` 既有 `.pen`） | **`7,222` 条**（**`7,149` 过** / **`72` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | **0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告**（零 `.rs` 改动） | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告**（零 `.rs` 改动） | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | 本单零 `.rs` 改动（`new=0`） | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `200 passed` | **`201 passed`** | `+1` 条 Python 测试，**全绿** |

---

## 37. LX-8 / LX-9 / L6-3（#148）：四套送测与探针实物包一键完整性、密码学哈希自洽及脱敏零泄漏总审计 CLI（`audit-packages`）闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `2672a54d6`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `scripts/sppid/{precheck_and_receipt,test_precheck_and_receipt}.py` |
| 外部证据子项 | `2026-11-21-issue148/`（`red-py.txt`、`green-py.txt`）与 `submissions/delivery-readiness-summary.json` |

### 37.1 先红后绿与设计摘要

- **先红阶段**（`red-py.txt`，`RED_RC=1`）：在 `scripts/sppid/test_precheck_and_receipt.py` 新增 `test_audit_packages_verifies_multi_package_integrity_and_catches_tampering_or_leaks`（覆盖多包批量审计、单字节交付物篡改拦截与 `receipt.json` 主机路径泄漏拦截），按预期失败变红。
- **转绿阶段**（`green-py.txt`，`202 passed`）：
  1. 在 `scripts/sppid/precheck_and_receipt.py` 落地 `audit_submission_packages` 与 CLI 子命令 `audit-packages --submissions-root <DIR> [--out-json <FILE>]`；
  2. 自动完成四重独立审计：① 重算 `slots` 规范化 JSON 的 SHA-256 并与 `manifest_sha256` 及 `receipt.json` 指纹、槽位列表交叉核对；② 逐槽逐文件核验相对路径安全性（禁盘符、禁 `..`）、磁盘存在性、精确字节长度与 SHA-256 哈希；③ 对 `submission-manifest.json`、`receipt.json` 与 XML（豁免 SPPID 标准 `<IFile FilePath="..."/>` 规格属性）执行主机路径零泄漏扫描；④ 对全部 `_Data.xml` / `_Meta.xml` 独立重跑 `SchemaOnly` 与 `StrictVendor`（按槽位 `expect_strict_vendor_pass` 契约）零违规校验，并输出纯 ASCII 脱敏总交接单 `delivery-readiness-summary.json`。

### 37.2 阶段一全部 4 套送测与探针实物包（`submissions/`，22 槽 65 文件）总审计实测

| 包目录名 | `package_kind` | `manifest_sha256` 前 16 位 | 槽位数 | 文件数 | 总字节数 | 回执状态 | 独立审计结果 |
|---|---|---|---:|---:|---:|---|---|
| `round-01-20261121` | `round1_subtraction` | `26eb6189e08d506a` | `6` | `17` | `2,838,997` | `pending` | **`audit_passed = true`** |
| `round-01b-converted-20261121` | `converted_pilot` | `325551c26454b781` | `8` | `24` | `9,973,718` | `pending` | **`audit_passed = true`** |
| `round-02-bisect-20261121` | `round2_bisect` | `905ad0bd5c0ed0c8` | `5` | `15` | `2,215,756` | `pending` | **`audit_passed = true`** |
| `lx4-sppid-probes-20261121` | `lx4_acceptance` | `7b6d314670908336` | `3` | `9` | `1,158,135` | `pending` | **`audit_passed = true`** |
| **合计（4 套实物包）** | — | — | **`22`** | **`65`** | **`16,186,606`** | `pending` | **`errors = []`（`100%` 通过）** |

### 37.3 固定门禁读数

| 门禁项 | 改前读数（§36.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,222` 条（`7,149` 过 / `72` 忽略 / `1` 既有 `.pen`） | **`7,222` 条**（**`7,149` 过** / **`72` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | **0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告**（零 `.rs` 改动） | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告**（零 `.rs` 改动） | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | 本单零 `.rs` 改动（`new=0`） | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `201 passed` | **`202 passed`** | `+1` 条 Python 测试，**全绿** |

---

## 38. L3-4 / L2-2 / L6-2（#149）：应用内多标签页跨图页间连接符（`Off-Page Connector`）互逆配对校核、断链定位与一键跳转聚焦命令 `PIDOPC` 闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `0fbe04710`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{opc,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-21-issue149/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_opc.txt`、`real_out/real149_summary.json`、`fmt_arch_pytest.txt`、`clippy_counts.json`） |

### 38.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidopc_pairs_multi_tab_connectors_selects_broken_and_jumps_camera_to_peer`（构造双标签页图纸 `DWG-2101-01` 与 `DWG-2101-02`，覆盖互逆配对、单向断链、外部未打开及升格前后双向跨标签页跳转与相机聚焦），运行按预期在 `PIDOPC EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`15 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/opc.rs`（`analyze_open_sheets_opc`）：跨所有打开图纸标签页自动提取标题栏图号与文件名前缀候选码，统一兼容**未升格存量 `.dxf`/`.dwg`**（只读调用 `recognise_sppid_sheet`）与**已升格 `PID_AUTHOR` + `TopologyTable` 模型**，将全工作区连接符分类为 `Paired`（互逆配对）、`OneWayOpen`（目标图纸已打开但缺反向连接符）、`ExternalUnopened`（目标图纸未打开）、`MissingTarget`（缺目标图号）；
  2. 在 `src/app/commands/pidprops.rs` 注册并分发 `PIDOPC`：支持 `SUMMARY`、`ALL`、`PAIRED`、`UNPAIRED`（整组高亮选中本图单向断链/缺目标连接符）、`JUMP`（切换至对端标签页、整组选中对端连接符并将视口相机精准聚焦至对端坐标）及 `EXPORT "<json>"`。

### 38.2 真实双标准成对图纸（SPPID 生产图对 + 原生 AutoCAD 存量图对）多标签页跳转核验

| 标签页代号 | 样本类别 | 源图 SHA-256 前缀 | 跨标签页实测行为与核验结果 |
|---|---|---|---|
| `SP01` | `EXPORT_DXF`（SPPID 拆分生产图） | `2164f88bbb57` | `PIDOPC PAIRED -> PIDOPC JUMP` 精准切换至 `SP02` 并选中聚焦对端连接符 |
| `SP02` | `EXPORT_DXF`（SPPID 拆分生产图） | `fc2c812dc182` | 执行 `PIDPROMOTE` 升格进 `PID_AUTHOR` 后反向 `PIDOPC JUMP` 精准返回 `SP01` |
| `LG01` | `SOURCE_DWG`（原生 AutoCAD 存量图） | `a0f05f81a655` | `PIDOPC PAIRED -> PIDOPC JUMP` 精准切换至 `LG02` 并选中聚焦对端连接符 |
| `LG02` | `SOURCE_DWG`（原生 AutoCAD 存量图） | `28ed389e23cb` | 4 图同开共识别 `43` 个连接符，自动锁定 **`8` 对（`16` 个）互逆连接符**，`one_way_open = 0` |

### 38.3 固定门禁读数

| 门禁项 | 改前读数（§37.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,222` 条（`7,149` 过 / `72` 忽略 / `1` 既有 `.pen`） | **`7,224` 条**（**`7,150` 过** / **`73` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 4 图多标签页跳转），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `opc.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 39. L3-6 / L4-6 / L6-1 / L6-2（#150）：应用内设备/仪表/管线清册一键提取导出命令 `PIDBOM` 与 CLI `--export-schedule`（与 `PROPS` 外置工程表同构往返闭环）（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `0fdad0d35`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{bom,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-21-issue150/`（`red.txt`、`green_pidprops.txt`、`real_multi_source_bom.txt`、`cli_export_schedule.txt`、`real_out/real150_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 39.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidbom_exports_isomorphic_schedule_and_roundtrips_through_pidconvert_props`（测试双标签页 `PIDBOM ALLTABS` 合并导出 `.csv` / `.json`、直接兼容 `load_external_property_table` 加载、补填温压/描述后经 `PIDCONVERT ... PROPS ... VERIFY` 回填通过 `StrictVendor` 零违规），运行按预期在 `PIDBOM must write CSV schedule` 变红。
- **转绿阶段**（`green_pidprops.txt`，`16 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/bom.rs`：零新增外部依赖，支持从单张或多张打开图纸（兼容未升格 `.dxf`/`.dwg` 与已升格 `PID_AUTHOR` 模型）以及批处理输出目录 `_Data.xml` 提取 `Equipment`、`Pipeline`、`Instrument`、`Valve` 四大类带位号对象，自动沿 `PIDPipeline -> PIDPipingConnector -> PIDProcessPoint` 汇总公称直径、管道等级、流体代号、保温规格与温压，跨多图按规范化位号去重归并所属图号与出现频次；
  2. 支持导出 14 列 UTF-8 BOM `.csv`、`.tsv` 与带 `"items"` 映射的 `.json`，列头与 `#145` `external_props` 解析器 **100% 同构兼容**；
  3. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDBOM [SUMMARY | "<输出.csv|.tsv|.json>" [ALLTABS]]`，并在 `examples/pid_convert.rs` 接入 `--export-schedule <FILE>`（最小真实 SPPID 图实测 `csv_rows = 29`，退出码 `0`）。

### 39.2 真实多源图纸「`PIDBOM ALLTABS` 提取清册 → 补填温压 → `PIDCONVERT PROPS` 双产物」往返实测

| 验证项 | 实测读数 | 说明 |
|---|---:|---|
| 扫描打开图纸 | `2` 张（`c0dd2cc4c75d` + `a0f05f81a655`） | 同时覆盖 SPPID 中位规模拆分图与原生 AutoCAD 存量图 |
| 去重清册总条目（`total_unique_rows`） | **`122` 条** | `Equipment = 7`、`Pipeline = 25`、`Instrument = 55`、`Valve = 35` |
| 工艺补填管线温压行数 | **`25` 条** | 在导出 CSV 的管线行填入保温规格、设计压力与设计温度 |
| `PROPS` 回填结果 | **`122` 行加载 / `85` 对象命中** | 自动更新 **`59` 个 `.PPT` 工艺点**、合规注入 **`103` 项属性**，安全过滤只读汇总列 `345` 次 |
| `StrictVendor` 与 `a/b` 级双产物验证 | **`302 / 302`（`100%`）** | `StrictVendor` **0 违规**、`class_default_fallback = 0`、`a_valid = true`、`b` 级 PDF 页内图元 `727` |

### 39.3 固定门禁读数

| 门禁项 | 改前读数（§38.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,224` 条（`7,150` 过 / `73` 忽略 / `1` 既有 `.pen`） | **`7,226` 条**（**`7,151` 过** / **`74` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 真实多源清册往返），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `bom.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 40. L3-3 / L3-5 / L3-7 / L6-2（#151）：应用内 P&ID 交付前设计规则一键体检、分类高亮与逐项巡检聚焦命令 `PIDDRC` 闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `f0c7199f0`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{drc,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-21-issue151/`（`red.txt`、`green_pidprops.txt`、`real_multi_source_drc.txt`、`real_out/real151_summary.json`、`fmt_arch_pytest.txt`、`clippy_clean_counts.json`） |

### 40.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `piddrc_detects_duplicates_orphan_nozzles_deadends_steps_camera_and_clears_after_fix`（构造重复位号、无位号阀门、孤立管口与悬空开放管段四类典型问题，校验 `PIDDRC` 分类选中、`PIDDRC NEXT` 视口聚焦以及 `PIDREVIEW DEDUP + ACCEPT` 后告警自动归零），运行按预期在 `PIDDRC EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`17 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/drc.rs`（`audit_sheet_drc`）：统一兼容未升格 `.dxf`/`.dwg` 与已升格 `PID_AUTHOR` 模型，串联五大工程体检项：`DuplicateTag`（`Error`）、`OneWayOpc`（`Error`）、`OrphanNozzle`（`Warning`）、`OpenPipeDeadEnd`（`Warning`）与 `UntaggedComponent`（`Warning`），给出 `ready_for_export = (error_count == 0)` 判定；
  2. 在 `src/app/commands/pidprops.rs` 注册并分发 `PIDDRC`：支持 `SUMMARY`、`ALL / ERRORS / WARNINGS / DUPLICATES / ONEWAYOPC / ORPHANNOZZLES / DEADENDS / UNTAGGED` 分类整组高亮选中、无状态游标 `PIDDRC NEXT [分类]`（逐项推进选中并将视口相机精准聚焦至问题图元坐标）及 `EXPORT "<json>"`。

### 40.2 真实双源工程图纸应用内 `PIDDRC` 体检与巡检实测

| 代号 | 样本类别 | 源图 SHA-256 前缀 | `ready_for_export` | `Errors` | `orphan_nozzles` | `open_pipe_dead_ends` | `untagged_components` | `PIDDRC NEXT` 巡检验证 |
|---|---|---|---:|---:|---:|---:|---:|---|
| `SP01` | `EXPORT_DXF`（SPPID 中位规模生产图） | `c0dd2cc4c75d` | `true` | `0` | `10` | `1` | `12`（与 §25 中置信度阀门数精确一致） | **通过** |
| `LG01` | `SOURCE_DWG`（原生 AutoCAD 散线存量图） | `135b6bf6b0a6` | `true` | `0` | `0` | `11` | `28` | **通过** |

### 40.3 固定门禁读数

| 门禁项 | 改前读数（§39.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,226` 条（`7,151` 过 / `74` 忽略 / `1` 既有 `.pen`） | **`7,228` 条**（**`7,152` 过** / **`75` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 真实多源 DRC 巡检），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `drc.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 41. L2-2 / L3-2 / L3-3 / L6-2（#152）：应用内跨标签页按位号/线号智能检索、整条管线全段高亮与视口秒级定位命令 `PIDFIND` 闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `7ac42d319`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{find,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-21-issue152/`（`red.txt`、`green_pidprops.txt`、`real_multi_source_find.txt`、`real_out/real152_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 41.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidfind_searches_tags_and_full_pipelines_across_tabs_and_focuses_camera`（构造未升格 DXF 与已升格 `PID_AUTHOR` 混合双标签页，验证跨标签页去连字符位号检索跳转、双段管线子串全段高亮选中与双行仪表圈跳转聚焦），运行按预期在 `PIDFIND ALLTABS` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`18 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/find.rs`（`search_pid_entities`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图与已升格 `PID_AUTHOR` 模型；支持四级精度排序（`0`=完全一致、`1`=忽略连字符/空格一致、`2`=前缀一致、`3`=子串命中）以及 `parse_sppid_line_number` 英制/公制规范化管线号双向等价匹配（如用清册公制线号 `150-PG-...` 精准命中图面英寸标注 `6"-PG-...`）；
  2. **整条管线连通 BFS 全段聚拢**：当命中管线号时，从标注种子管段出发按 `6.5 mm` 端点连通容差向相连管段自动传播，一键聚拢整条管线的全部管段图元并计算联合重心；
  3. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDFIND "<位号或线号关键字>" [ALLTABS] [NEXT]`，支持跨标签页自动切换、成员整组选中、视口相机平移聚焦及多匹配项无状态循环跳转。

### 41.2 真实三源异构工程图纸（SPPID DXF + 原生 AutoCAD DXF + 超大型 `.pid` 原图）多标签页跳转实测

| 目标标签页 | 样本形态 | 源图 SHA-256 前缀 | 跨标签页检索类型 | 自动切换与整组选中图元数 |
|---|---|---|---|---|
| `SP01` | 未升格 SPPID 拆分生产图 | `c0dd2cc4c75d` | 规范化工艺管线号 | **自动切换并全选 `6` 段相连管段** |
| `LG01` | 未升格原生 AutoCAD 存量图 | `a0f05f81a655` | 散圆仪表位号 | **自动切换并整组选中 `2` 个成员图元** |
| `PD01` | 已升格超大型真实 `.pid`（`5,576` 实体） | `ecc602494c4d` | 工艺设备位号 | **自动切换并整组选中 `4` 个多笔画成员图元** |

### 41.3 固定门禁读数

| 门禁项 | 改前读数（§40.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,228` 条（`7,152` 过 / `75` 忽略 / `1` 既有 `.pen`） | **`7,230` 条**（**`7,153` 过** / **`76` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 三源跨标签页检索），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `find.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 42. L3-3 / L3-4 / L2-2 / L6-2（#153）：应用内跨符号/跨标签页工艺流路拓扑连通追踪与起止点路径溯源命令 `PIDTRACE` 闭环（2026-11-21）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-21` |
| 基线提交 | `c12f5e348`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{trace,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-21-issue153/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_trace.txt`、`real_out/real153_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 42.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidtrace_traces_connected_subnet_and_cross_tab_opc_shortest_path`（构造双标签页跨图工艺流程 `P-1531A -> BV153101 -> 互逆 OPC -> BV153201 -> V-1532` 与同图孤立隔离阀 `BV999999`，验证单起点跨图连通子网审查、双位号跨图最短流路寻径、孤立支路不可达拦截及 `PIDPROMOTE` 升格前后一致性），运行按预期在 `PIDTRACE EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`19 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/trace.rs`（`trace_subnet_from_handles`、`trace_subnet_by_query`、`trace_shortest_path_by_query`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图与已升格 `PID_AUTHOR` 模型，串联管段端点/三通交点、行内阀门/仪表包围盒与端口、设备壳体/管口及多标签页互逆 `PIDOPC`（`Paired`）连接符构建无向拓扑图；
  2. **行内阀门 `6 mm` 端口间隙桥接避让与未裁剪贯通管段增强**：严格采用 `< 0.0` 非共线交叉判据，对 `2.0..=6.5 mm` 微断口桥接避开行内符号包围盒以确保最短流路必经在线切断阀，并同步捕获 AutoCAD 未裁剪直通管段上骑跨的在线阀门/仪表；
  3. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDTRACE [<起点位号> [TO] [<终点位号>]] [ALLTABS] [EXPORT "<json>"]`，支持跨标签页高亮流路图元、自动切换目标图并聚焦视口相机。

### 42.2 真实双标准成对工程图纸（SPPID 生产图对 + 原生 AutoCAD 存量图对）多标签页连通追踪实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 跨标签页数 / 互逆 `OPC` 桥 | 连通子网访问节点与管段 | 可达设备 / 阀门 / 仪表 / 管线 | 跨图双位号最短寻径 |
|---|---|---|---|---|---|---|
| `SP01 <-> SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | `2` 图 / `2` 桥 | **`966` 节点**（`704` 管段） | 设备 `6` / 阀门 `59` / 仪表 `87` / 管线 `37` | **通过（`12` 步跨图序列）** |
| `LG01 <-> LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | `2` 图 / `6` 桥 | **`508` 节点**（`282` 管段） | 设备 `14` / 阀门 `0` / 仪表 `56` / 管线 `11` | **连通桥全通** |

### 42.3 固定门禁读数

| 门禁项 | 改前读数（§41.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,230` 条（`7,153` 过 / `76` 忽略 / `1` 既有 `.pen`） | **`7,232` 条**（**`7,154` 过** / **`77` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页流路追踪），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `trace.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 43. L3-8 / L2-2 / L3-6 / L6-2（#154）：应用内 P&ID 新旧版次图纸语义级差异比对、分类巡检聚焦与变更清册导出命令 `PIDDIFF` 及 CLI `--diff-with` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `ea4d276ea`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{diff,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue154/`（`red.txt`、`green_pidprops.txt`、`real_multi_source_diff.txt`、`cli_diff_with.txt`、`real_out/real154_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 43.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_154_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `piddiff_ignores_layout_shifts_detects_added_removed_modified_and_steps_camera`（构造 `R0` 基准版与 `RA` 当前版双标签页：验证泵符号纯排版平移零误报、删除阀门 `BV154102`、新增容器 `V-1549`、同序号管线等级由 `CS150` 升级至 `SS300`、页间连接符目标图号变更、`PIDDIFF ADDED / MODIFIED / NEXT` 视口聚焦以及 `PIDPROMOTE` 跨形态一致性），运行按预期在 `PIDDIFF EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`20 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/diff.rs`（`diff_pid_documents`、`diff_pid_files`、`write_pid_diff_file`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图与已升格 `PID_AUTHOR` 模型（含 `PidAuthor` 面板属性叠加），统一抽取主干名消除版次文件名后缀假差异，按精确规范化位号 + 同 `(fluid_code, seq_no)` 管线主干 + 同槽位页间连接符三级配对，精准归类 `Added`、`Modified`（逐字段 `old -> new` 明细）与 `Removed`，支持导出 `.json` 与 UTF-8 BOM `.csv` / `.tsv` 设计变更清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDDIFF "<基准图纸路径或已打开标签页>" [SUMMARY | ALL | ADDED | MODIFIED | NEXT] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--diff-with` 与 `--diff-out`（最小真实 SPPID 图自比对校验 `total_changes = 0`、`unchanged = 38`，退出码 `0`）。

### 43.2 真实双源工程图纸纯排版平移零误报与模拟升版校审实测

| 代号 | 样本类别 | 源图 SHA-256 前缀 | 纯排版微移误报数（基线未变对象数） | 模拟升版 `Added / Modified / Removed` | `.csv` 变更单与 `PIDDIFF NEXT` 巡检 |
|---|---|---|---:|---|---|
| `SP01` | `EXPORT_DXF`（SPPID 中位规模生产图） | `c0dd2cc4c75d` | **`0`**（`101` 项未变） | `1` 新增 / `1` 修改 / `14` 删除（`86` 未变） | **通过** |
| `LG01` | `SOURCE_DWG`（原生 AutoCAD 存量图） | `a0f05f81a655` | **`0`**（`47` 项未变） | `4` 新增 / `8` 修改 / `7` 删除（`32` 未变） | **通过** |

### 43.3 固定门禁读数

| 门禁项 | 改前读数（§42.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,232` 条（`7,154` 过 / `77` 忽略 / `1` 既有 `.pen`） | **`7,234` 条**（**`7,155` 过** / **`78` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 真实双源升版差异比对），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `diff.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 44. L3-3 / L3-4 / L2-2 / L6-2（#155）：应用内 P&ID 设备检修能量隔离边界（LOTO 首道关断阀清单与无阀直连预警）求解与隔离单导出命令 `PIDISOLATE` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `f1c34a0d5`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{isolate,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-22-issue155/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_isolate.txt`、`real_out/real155_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 44.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_155_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidisolate_solves_loto_boundary_valves_across_tabs_and_flags_unvalved_hazards`（构造含本图入口阀 + 二级阀、跨标签页互逆 `OPC` 对端出口阀及无阀直连相邻容器的三支路泵系统，验证首道关断阀精准截断不误纳二级阀、无阀直连风险预警、补加切断阀并 `PIDPROMOTE` 后 `fully_isolatable = true` 收敛及跨标签页 `PIDISOLATE NEXT` 聚焦），运行按预期在 `PIDISOLATE EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`21 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/isolate.rs`（`solve_pid_isolation_from_handles`、`solve_pid_isolation_by_query`、`write_pid_isolation_file`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图与已升格 `PID_AUTHOR` 模型；自动区分可关断在线阀门（`IsoKind::Valve`）与被动导通管件/纯检测变送器（`REDUCER / FLANGE / STRAINER / PT` 等），沿相连管段及跨标签页互逆 `PIDOPC` 向外传播并在首道隔离阀处精准截断（同步支持 AutoCAD 未裁剪直通管段上骑跨阀门截断）；
  2. 自动检测三类隔离失效风险：`UnvalvedPeerEquipment`（无阀直连相邻设备）、`UnvalvedExternalOpc`（无阀直通外部未配对页间连接符）与 `UnvalvedOpenDeadEnd`（包络内无阀敞口管端），支持导出 `.json` 与 UTF-8 BOM `.csv` / `.tsv` 9 列 LOTO 检修能量隔离挂牌清册；
  3. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDISOLATE [<设备位号>] [ALLTABS] [SUMMARY | VALVES | ENVELOPE | HAZARDS | ALL | NEXT] [EXPORT "<.json|.csv|.tsv>"]`。

### 44.2 真实双标准成对工程图纸（SPPID 生产图对 + 原生 AutoCAD 存量图对）多标签页设备隔离审查实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 跨标签页数 | 首道关断阀数（`boundary_valves`） | 包络管段数 | 无阀风险（相邻设备 / 外部 OPC / 敞口） |
|---|---|---|---:|---:|---:|---|
| `SP01 <-> SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | `2` 图 | **`80` 台** | `568` 段 | `13` 处（设备 `5` / 外部 OPC `8` / 敞口 `0`） |
| `LG01 <-> LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | `1` 图 | **`8` 台** | `8` 段 | `2` 处（设备 `2` / 外部 OPC `0` / 敞口 `0`） |

### 44.3 固定门禁读数

| 门禁项 | 改前读数（§43.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,234` 条（`7,155` 过 / `78` 忽略 / `1` 既有 `.pen`） | **`7,236` 条**（**`7,156` 过** / **`79` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页设备隔离审查），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `isolate.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 45. L3-2 / L3-6 / L2-2 / L6-2（#156）：应用内 ISA-5.1 自控仪表回路跨标签页自动聚合、信号链校核与回路索引表导出命令 `PIDLOOP` 及 CLI `--export-loops` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `38b905764`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{loops,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue156/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_loops.txt`、`cli_export_loops.txt`、`real_out/real156_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 45.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_156_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidloop_aggregates_isa_loops_across_tabs_detects_incomplete_and_steps_camera`（构造跨双标签页的完整闭环回路 `02013` = `PT-02013 + PIC-02013 + PV-02013`、缺主变送元件的残缺回路 `02099` = `LIC-02099 + LV-02099` 以及手动球阀干扰项 `BV0201399`，验证跨图回路聚合、手动阀过滤、`INCOMPLETE` 残缺回路识别、跨标签页 `PIDLOOP NEXT` 视口跳转聚焦及补齐 `LT-02099` + `PIDPROMOTE` 后清零残缺项），运行按预期在 `PIDLOOP EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`22 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/loops.rs`（`parse_isa_instrument_tag`、`analyze_pid_loops`、`extract_loops_from_batch_dir`、`write_pid_loops_file`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图、已升格 `PID_AUTHOR` 模型与 `_Data.xml` 批处理目录；按 ISA-5.1 拆解被测变量、三类功能角色（`Sensor / Controller / FinalElement`，严格排除手动工艺阀门）与回路号，自动校核信号链完整性（`CompleteClosedLoop / MonitoringLoop / Incomplete`），导出 `.json` 与 UTF-8 BOM `.csv` / `.tsv` 10 列自控仪表回路索引表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDLOOP [<回路号或仪表位号>] [ALLTABS] [SUMMARY | INCOMPLETE | COMPLETE | ALL | NEXT] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-loops <FILE>`（最小真实 SPPID 图实测导出 `4` 行回路索引表，退出码 `0`）。

### 45.2 真实双标准成对工程图纸（SPPID 生产图对 + 原生 AutoCAD 存量图对）多标签页回路聚合实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 归组仪表总数 | 聚合 ISA-5.1 回路数 | 完整闭环回路 / 监测回路 / 残缺误报数 | `.csv` 索引表与 `PIDLOOP NEXT` |
|---|---|---|---:|---:|---|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`93` 台** | **`17` 个** | `5` 闭环 / `12` 监测 / **`0` 残缺** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`84` 台** | **`28` 个** | `0` 闭环 / `28` 监测 / **`0` 残缺** | **通过** |

### 45.3 固定门禁读数

| 门禁项 | 改前读数（§44.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,236` 条（`7,156` 过 / `79` 忽略 / `1` 既有 `.pen`） | **`7,238` 条**（**`7,157` 过** / **`80` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页回路聚合），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `loops.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 46. L3-3 / L3-4 / L3-6 / L6-2（#157）：应用内 P&ID 管道等级与公称直径一致性校核（漏画变径器 / 跨等级无分界直连 / 跨图 OPC 规格失配）及巡检命令 `PIDSPEC` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `0df907b00`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{spec_check,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-22-issue157/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_spec.txt`、`real_out/real157_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 46.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_157_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidspec_detects_missing_reducers_spec_breaks_and_opc_mismatches_then_clears_after_fix`（构造合法三通异径支管豁免对照、`DN100->DN50` 1-对-1 直连缺变径器、`CS150->SS300` 无分界跨等级直连以及跨双标签页互逆 `OPC` 两端规格失配四类场景，验证精准检出、分类高亮、`PIDSPEC NEXT` 聚焦以及补齐 `CONCENTRIC REDUCER` / 分界阀门 / 修正对端线号并 `PIDPROMOTE` 后告警全部清零），运行按预期在 `PIDSPEC EXPORT` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`23 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/spec_check.rs`（`audit_pid_spec_consistency`、`write_pid_spec_file`）：统一兼容未升格 `.dxf`/`.dwg`、未升格 `.pid` 原图与已升格 `PID_AUTHOR` 模型，基于 `parse_sppid_line_number` 公制/英制规范化直径与管道材质等级拆解，串联检测 `MissingReducer`（自动豁免 `>=3` 管段汇交或主管内插三通支管的合法异径三通）、`UnmarkedSpecBreak`（区分仅变径的大小头与可分界等级的阀门/法兰/设备）与 `OpcSpecMismatch`（多标签页互逆 `PIDOPC` 两端接续管径/等级对账），支持导出 `.json` 与 UTF-8 BOM `.csv` / `.tsv` 配管规格一致性校核报告；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDSPEC [SUMMARY | ALL | REDUCERS | SPECBREAKS | OPCMISMATCH | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`。

### 46.2 真实双标准成对工程图纸（SPPID 生产图对 + 原生 AutoCAD 存量图对）多标签页规格对账实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 带线号管段数 | `missing_reducers` | `unmarked_spec_breaks` | `opc_spec_mismatches` | `.csv` 报告与 `PIDSPEC NEXT` |
|---|---|---|---:|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`390` 段** | **`0`** | **`0`** | `1` | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`282` 段** | `1` | **`0`** | `6` | **通过** |

### 46.3 固定门禁读数

| 门禁项 | 改前读数（§45.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,238` 条（`7,157` 过 / `80` 忽略 / `1` 既有 `.pen`） | **`7,240` 条**（**`7,158` 过** / **`81` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页配管规格对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `spec_check.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 47. L6-1 / L6-2 / L6-3 / L3-7 / L4-6（#158）：应用内多标签页/整批一键数字化交付成套打包与总校审门禁命令 `PIDPACKAGE` 及 CLI `--export-package` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `10647f8ba`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{package,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue158/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_package.txt`、`cli_export_package.txt`、`real_out/real158_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 47.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_158_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidpackage_builds_verified_handover_bundle_blocks_strict_errors_and_hashes_all_artifacts`（构造含重复位号 `Error` 的双标签页成对图纸，先验证 `PIDPACKAGE ... STRICT` 阻断拦截并输出 `handover_ready = false`，再经 `PIDPROMOTE + PIDREVIEW DEDUP` 修复后生成全套交付包并逐文件复验字节数与 SHA-256 指纹），运行按预期在 `handover_manifest.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`24 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/package.rs`（`export_handover_package_from_sheets`、`export_handover_package_from_path`）：一站式编排生成 `drawings/`（`StrictVendor` 零违规 `_Data.xml` + `_Meta.xml` + `_Coverage.json` 及可选 `.pid` + `.pidplot.pdf`）、`schedules/01_bom_schedule.csv/.json`、`schedules/02_instrument_loops.csv/.json`、`audits/03_opc_pairing.json`、`audits/04_drc_and_spec_audit.json` 与纯 POSIX 相对路径密码学清单 `handover_manifest.json`；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDPACKAGE "<输出目录>" [ALLTABS] [PLANT <装置>] [SEED "<种子>"] [SYMDIR "<目录>"] [CLASSMAP "<json>"] [PROPS "<外置表>"] [VERIFY] [STRICT]`，并在 `examples/pid_convert.rs` 新增 `--export-package <DIR>` 与 `--strict-gate`（最小真实 SPPID 图 CLI 实测产出 `9` 个交付文件且 `handover_ready = true`，退出码 `0`）。

### 47.2 真实双标准四图成对双产物成套打包与密码学自检实测

| 指标项 | 实测读数 |
|---|---|
| 输入多标签页图纸 | `SP01=2164f88bbb57` + `SP02=fc2c812dc182`（SPPID 生产图对）+ `LG01=a0f05f81a655` + `LG02=28ed389e23cb`（原生 AutoCAD 存量图对） |
| `handover_ready` / `strict_vendor_passed` | **`true` / `true`**（`drc_total_errors = 0`） |
| 双产物与 PDF 出图校验 | `sheets_exported = 4`、`pid_files_written = 4`、`pdf_files_plotted = 4` |
| 汇总清册 / 仪表回路 / 互逆 OPC | 综合清册 **`249` 条** / ISA-5.1 回路 **`49` 个** / 互逆 `OPC` **`8` 对** |
| 成套产出总文件数 / 字节数 | **`26` 个文件** / **`4,109,985` B**（`manifest_sha256 = dc57c9742fba...`，逐文件 SHA-256 100% 对齐，零盘符路径泄漏） |

### 47.3 固定门禁读数

| 门禁项 | 改前读数（§46.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,240` 条（`7,158` 过 / `81` 忽略 / `1` 既有 `.pen`） | **`7,242` 条**（**`7,159` 过** / **`82` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图双产物成套交付包），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `package.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 48. L2-3 / L2-4 / L3-6 / L6-2（#159）：面向模块化多系列复制的应用内批量智能位号/线号重编号、图面单双行文字联动、冲突预检与单步可撤销命令 `PIDRENUM` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `2e9e8604d`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{renumber,mod}.rs`、`src/app/commands/pidprops.rs` |
| 外部证据子项 | `2026-11-22-issue159/`（`red.txt`、`green_pidprops.txt`、`real_multi_source_renum.txt`、`real_out/real159_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 48.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_159_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidrenum_dryruns_blocks_conflicts_updates_single_two_line_and_pipe_texts_and_undoes`（构造含目标系列同位号阀门 `BV0301501A` 的测试图纸，依次校验 `SELECTED` 局部重编号前置冲突拦截与零脏状态保护、`DRYRUN` 零侵入预演、`0201 -> 0401` 正式执行同步更新单行阀门文字 + 仪表圈内上下双行文字 + 工艺管线标注及 `PIDFIND` 可检索性、以及单步 `UNDO` 原子完整回退），运行按预期在 `conflict.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`25 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/renumber.rs`（`plan_or_apply_sheet_renumber`、`write_pid_renumber_file`）：支持全图、`SELECTED` 选中子集与 `ALLTABS` 跨标签页按大小写无关子串批量重编号设备/阀门/仪表位号与工艺管线序号；前置重号冲突非 `FORCE` 阻断；通过预检后在原 `Document` 原地更新 `PidAuthor`、`Insert.attributes["PID_TAG"]`、单行 `TEXT`/`MTEXT`、仪表圈内上下双行文字、管段 `_line_label` 与 `TopologyTable`（完整接入 `EntityChangeRecorder` 增量撤销栈），并支持导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 6 列新旧位号映射对照表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现两阶段预检与单步可撤销命令 `PIDRENUM "<旧编码>" "<新编码>" [DRYRUN] [SELECTED | ALLTABS] [FORCE] [EXPORT "<.json|.csv|.tsv>"]`。

### 48.2 真实双源工程图纸（SPPID 生产图 + 原生 AutoCAD 存量图）系列复制重编号、导出与单步撤销实测

| 图纸代号 | 样本形态 | 源图 SHA-256 前缀 | 批量重编号符号数 | 批量重编号管线数 | 同步画布图元数 | 改后 `StrictVendor` XML 校验 | 单步 `UNDO` 原子回退 |
|---|---|---|---:|---:|---:|---|---|
| `SP01` | SPPID 拆分生产 DXF | `c0dd2cc4c75d` | **`68`** | **`18`** | **`204`** | **通过（`0` 违规）** | **通过（100% 还原）** |
| `LG01` | 原生 AutoCAD 存量 DXF | `a0f05f81a655` | **`36`** | **`4`** | **`92`** | **通过（`0` 违规）** | **通过（100% 还原）** |

### 48.3 固定门禁读数

| 门禁项 | 改前读数（§47.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,242` 条（`7,159` 过 / `82` 忽略 / `1` 既有 `.pen`） | **`7,244` 条**（**`7,160` 过** / **`83` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 双源系列克隆重编号与撤销），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `renumber.rs`、`mod.rs`、`pidprops.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 49. L3-3 / L3-4 / L3-5 / L3-6 / L6-2（#160）：应用内 P&ID 自动 HAZOP 审查节点划界、设备-管线-自控保护层关联聚合与审查工作底稿导出命令 `PIDHAZOP` 及 CLI `--export-hazop` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `522066c87`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{hazop,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue160/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_hazop.txt`、`cli_export_hazop.txt`、`real_out/real160_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 49.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_160_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidhazop_partitions_multi_tab_equipment_nodes_links_safeguards_flags_unprotected_and_steps_camera`（构造跨双标签页互逆 `OPC` 的机泵 `P-1601`、下游容器 `V-1602` 与无保护盲区容器 `V-1609`，验证跨图节点划界、相邻设备边界截断防串扰、同 ISA-5.1 回路远传控制器 `PIC-1601` 自动归组、`UNPROTECTED` 盲区筛选高亮与 `PIDHAZOP NEXT ALLTABS` 跨标签页聚焦巡检），运行按预期在 `hazop.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`26 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/hazop.rs`（`analyze_pid_hazop_nodes`、`extract_hazop_from_path`、`write_pid_hazop_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，以核心设备为中心跨互逆 `PIDOPC` 自动划定 HAZOP 节点直至相邻设备边界，联动 `analyze_pid_loops` 聚合关联工艺管线、阀门、安全泄放元件与 ISA-5.1 检测/报警/控制保护层，推导 IEC 61882 偏离引导词并导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 11 列 HAZOP 审查工作底稿；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDHAZOP [SUMMARY | ALL | UNPROTECTED | PROTECTED | NODE "<设备位号或节点号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-hazop <PATH>`（真实中位规模 SPPID 图 CLI 独立导出 `2` 个 HAZOP 审查节点，退出码 `0`）。

### 49.2 真实双标准四图成对跨标签页 HAZOP 节点划界与保护层对账实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | HAZOP 节点总数 | 跨图节点数 | `Protected` 节点 | `Unprotected` 节点 | 关联工艺管线数 | 关联保护仪表数 | `.csv` 底稿与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`8`** | **`8`** | **`8`** | `0` | **`37`** | **`91`** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`14`** | **`14`** | **`14`** | `0` | **`11`** | **`56`** | **通过** |

### 49.3 固定门禁读数

| 门禁项 | 改前读数（§48.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,244` 条（`7,160` 过 / `83` 忽略 / `1` 既有 `.pen`） | **`7,246` 条**（**`7,161` 过** / **`84` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页 HAZOP 节点划界与保护层聚合），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `hazop.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 50. L3-3 / L3-4 / L3-6 / L6-2（#161）：应用内 P&ID 公用工程介质分类汇总与装置界区外接接口条件表提取及巡检命令 `PIDUTILITY` 与 CLI `--export-utilities` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `4d759eca2`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{utility,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue161/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_utility.txt`、`cli_export_utilities.txt`、`real_out/real161_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 50.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_161_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidutility_classifies_utility_services_extracts_battery_limits_with_boundary_valves_and_steps_camera`（构造跨双标签页的外接氮气总管 `50-N2-16101-CS150` + 界区阀 `BV16101`、内部互逆配对主工艺线 `100-PG-16102-CS150` 与外接低压蒸汽总管 `80-LS-16103-CS300` + 界区阀 `BV16103`，验证公用工程/主工艺介质归类、内部互逆 `OPC` 自动豁免、外接界区接口管径/等级及首道关断阀回溯、`UTILITIES / SERVICE` 筛选高亮与 `PIDUTILITY NEXT ALLTABS` 跨标签页聚焦巡检），运行按预期在 `utility.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`27 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/utility.rs`（`analyze_pid_utilities_and_interfaces`、`extract_utilities_from_path`、`write_pid_utility_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，基于 `parse_sppid_line_number` 自动归类四大公用工程子系统（蒸汽/凝液、水系统、气/风系统、排污/放空系统）与主工艺介质，筛选指向图集外部的装置界区 `OPC` 接口并沿无歧义管段回溯管线号、公称直径、管道等级及近端首道关断阀/流量仪表，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 10 列条件表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDUTILITY [SUMMARY | ALL | UTILITIES | BATTERYLIMIT | SERVICE "<介质代码>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-utilities <PATH>`（真实中位规模 SPPID 图 CLI 独立识别 `6` 类介质与 `16` 个界区外接接口，退出码 `0`）。

### 50.2 真实双标准四图成对跨标签页公用工程统计与装置界区接口对账实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 识别介质种类 | 公用工程介质 / 主工艺介质 | 标记管线数 | 界区外接接口数（公用工程接口） | `.csv` 条件表与 `NEXT` 巡检 |
|---|---|---|---:|---|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`6`** | `0` / `6` | **`37`** | **`23`**（`0`） | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`1`** | `1` / `0` | **`11`** | **`4`**（`4`） | **通过** |

### 50.3 固定门禁读数

| 门禁项 | 改前读数（§49.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,246` 条（`7,161` 过 / `84` 忽略 / `1` 既有 `.pen`） | **`7,248` 条**（**`7,162` 过** / **`85` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页公用工程与界区接口对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `utility.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 51. L3-3 / L3-4 / L3-6 / L6-2（#162）：应用内 P&ID 阀门专业材料统计表 Valve MTO、连接管线规格自动继承、大宗采购汇总与缺规格阀巡检命令 `PIDVALVE` 及 CLI `--export-valves` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `2b7b92b81`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{valve_mto,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue162/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_valve.txt`、`cli_export_valves.txt`、`real_out/real162_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 51.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_162_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidvalve_inherits_pipe_specs_rolls_up_mto_flags_unresolved_and_steps_camera`（构造跨双标签页的同规格球阀 `BV16201A + BV16202A`、自控阀 `FV16201`、非阀门同心大小头 `CONCENTRIC REDUCER` 与无标线号支管上的孤立闸阀 `GV16299`，验证非阀门管件精确剔除、沿相连管段自动继承 `100 mm / CS150`、跨标签页大宗采购汇总 `quantity = 2`、`UNRESOLVED / ACTUATED` 分类高亮与 `PIDVALVE NEXT ALLTABS` 跨标签页聚焦巡检），运行按预期在 `valves.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`28 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/valve_mto.rs`（`analyze_pid_valve_mto`、`extract_valves_from_path`、`write_pid_valve_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，自动排除大小头/法兰/过滤器/管帽/流量计等非阀门管件，细分八类阀型与三大请购类别（`manual_bulk`、`actuated_control`、`safety_relief`），沿相连管段自动继承所在管线号、公称直径、介质代号与管道材质等级，聚合产出 `(请购类别 × 阀型 × 公称直径 × 管道等级)` 采购汇总料表（`mto_rollup`）并标记缺规格阀门，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 10 列料表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDVALVE [SUMMARY | ALL | MANUAL | ACTUATED | RELIEF | UNRESOLVED | TYPE "<阀型>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-valves <PATH>`（真实中位规模 SPPID 图 CLI 独立提取 `39` 台阀门、聚合 `12` 行 MTO 采购项，退出码 `0`）。

### 51.2 真实双标准四图成对跨标签页阀门规格自动继承与采购料表汇总实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 提取总阀门数 | 手动大宗阀 / 自控阀 / 安全阀 | 已自动继承规格数 | 待补规格数 | MTO 采购汇总行数 | `.csv` 料表与 `NEXT` 巡检 |
|---|---|---|---:|---|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`84`** | `74` / `4` / `6` | **`84`** | `0` | **`23`** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`126`** | `112` / `14` / `0` | **`126`** | `0` | **`10`** | **通过** |

### 51.3 固定门禁读数

| 门禁项 | 改前读数（§50.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,248` 条（`7,162` 过 / `85` 忽略 / `1` 既有 `.pen`） | **`7,250` 条**（**`7,163` 过** / **`86` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页阀门规格继承与 MTO 汇总），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `valve_mto.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 52. L6-1 / L6-2 / L6-3 / L3-6 / L4-6（#163）：升级一站式数字化交付打包命令 `PIDPACKAGE` 及 CLI `--export-package` 全专业五维清册/审计集成与密码学门禁闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `ed334c4ea`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/package.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue163/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_package_v2.txt`、`cli_export_package_v2.txt`、`real_out/real163_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 52.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_163_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidpackage_v2_emits_valve_mto_utility_and_hazop_artifacts_and_verifies_all_sha256_entries`（构造跨双标签页的机泵 `P-1631`、下游容器 `V-1632`、界区外接氮气总管 `50-N2-16301-CS150` 与 3 台阀门，验证 `PIDPACKAGE` 输出 `schema_version = 2` 及全套 `18` 个交付文件逐项 SHA-256 指纹自洽），运行按预期在 `schema_version == 2` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`29 passed; 0 failed`）：
  1. 升级 `src/io/pid_convert/package.rs`（`HandoverManifest` `schema_version = 2`）：在 `schedules/` 下新增生成 `03_valve_mto.csv/.json`（`#162` 阀门规格自动继承与采购料表）与 `04_utility_and_battery_limits.csv/.json`（`#161` 公用工程分类与界区外接接口条件表），在 `audits/` 下新增生成 `05_hazop_worksheet.csv/.json`（`#160` 自动 HAZOP 节点划界与保护层底稿），并将全部新增交付文件纳入纯 POSIX 相对路径密码学哈希清单；
  2. 同步升级 `src/app/commands/pidprops.rs`（`PIDPACKAGE`）与 `examples/pid_convert.rs`（`--export-package`）汇总回显指标（最小真实 SPPID 图 CLI 独立产出 `15` 个交付文件且 `handover_ready = true`，退出码 `0`）。

### 52.2 真实双标准四图成对 32 文件五维全清册成套交付包与 SHA-256 密码学自检实测

| 指标项 | 实测读数 |
|---|---|
| 输入多标签页图纸 | `SP01=2164f88bbb57` + `SP02=fc2c812dc182`（SPPID 生产图对）+ `LG01=a0f05f81a655` + `LG02=28ed389e23cb`（原生 AutoCAD 存量图对） |
| 清单版本 / 总门禁状态 | `schema_version = 2`、**`handover_ready = true`**、`strict_vendor_passed = true`（`drc_total_errors = 0`） |
| 双产物与 PDF 出图校验 | `sheets_exported = 4`、`pid_files_written = 4`、`pdf_files_plotted = 4` |
| 五维工程清册与审计汇总 | 综合清册 **`249` 条** / 仪表回路 **`49` 个** / 阀门 MTO **`210` 台（`7` 组）** / 界区接口 **`27` 个** / HAZOP 节点 **`22` 个** / 互逆 `OPC` **`8` 对** |
| 成套产出总文件数 / 字节数 | **`32` 个文件** / **`4,266,407` B**（`manifest_sha256 = eda5389a5dcc...`，逐文件 SHA-256 100% 对齐，零盘符路径泄漏） |

### 52.3 固定门禁读数

| 门禁项 | 改前读数（§51.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,250` 条（`7,163` 过 / `86` 忽略 / `1` 既有 `.pen`） | **`7,252` 条**（**`7,164` 过** / **`87` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图 32 文件五维交付包密码学自检），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `package.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 53. L3-5 / L3-6 / L2-2 / L6-2（#164）：应用内 P&ID 设备管口条件表提取、接管规格自动继承与备用口/孤立管口巡检命令 `PIDNOZZLE` 及 CLI `--export-nozzles` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `962a34c5c`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{nozzle,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue164/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_nozzle.txt`、`cli_export_nozzles.txt`、`real_out/real164_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 53.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_164_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidnozzle_extracts_explicit_and_implicit_nozzles_orientations_specs_spare_and_orphans_and_steps_camera`（构造跨双标签页的立式罐 `V-1641` 右侧接管口 + 顶部备用盲口 + 孤立管口，以及无显式管口图块的离心泵 `P-1642` 左侧隐式接管口，验证等比包围盒方位判定 `right/top/left`、相连管线 `100 mm / CS150` 与根部阀 `BV16401` 回溯、`SPARE / ORPHAN / EQUIPMENT` 筛选高亮与 `PIDNOZZLE NEXT ALLTABS` 跨标签页巡检），运行按预期在 `nozzles.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`30 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/nozzle.rs`（`analyze_pid_equipment_nozzles`、`extract_nozzles_from_path`、`write_pid_nozzle_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，联合提取显式 `PIDNozzle` 图块与直触设备壳体的无块隐式接管点（按半宽/半高归一化向量计算 `top/bottom/left/right` 壳体方位），沿无歧义相连管段回溯管线号、公称直径、管道等级与近端根部阀，精准区分 `connected`、`spare_or_manway` 与 `orphan_nozzle`，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 10 列设备管口条件表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDNOZZLE [SUMMARY | ALL | CONNECTED | SPARE | ORPHAN | EQUIPMENT "<设备位号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-nozzles <PATH>`（真实中位规模 SPPID 图 CLI 独立提取 `2` 台设备的 `18` 个管口，退出码 `0`）。

### 53.2 真实双标准四图成对跨标签页设备管口条件表提取与巡检实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 带管口设备数 | 总管口数（显式 / 隐式合成） | `connected` 已接管 | `spare_or_manway` 备用口 | `orphan_nozzle` 孤立口 | `.csv` 条件表与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`8`** | **`80`**（`12` / `68`） | **`80`** | `0` | `0` | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`14`** | **`56`**（`0` / `56`） | **`56`** | `0` | `0` | **通过** |

### 53.3 固定门禁读数

| 门禁项 | 改前读数（§52.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,252` 条（`7,164` 过 / `87` 忽略 / `1` 既有 `.pen`） | **`7,254` 条**（**`7,165` 过** / **`88` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页显隐式设备管口对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `nozzle.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 54. L3-6 / L4-6 / L6-1 / L6-2（#165）：应用内 P&ID 多图纸总目录与标题栏元数据对账、缺号/重号校核及跨图跳转命令 `PIDINDEX` 与 CLI `--export-index` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `0f503a30a`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{drawing_index,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue165/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_index.txt`、`cli_export_index.txt`、`real_out/real165_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 54.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_165_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidindex_extracts_title_blocks_detects_missing_and_duplicate_numbers_and_jumps_tabs`（构造 4 标签页图纸集：正常图纸 `DWG-165-01` + 中文图名 + 版次 `0A`、两张重图号 `DWG-165-DUP` 图纸与一张标题栏漏填图号图纸，验证三态文控校核、按中文图名关键字 `PIDINDEX JUMP` 秒级切换标签页与 `PIDINDEX ISSUES NEXT` 逐异常巡检），运行按预期在 `index.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`31 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/drawing_index.rs`（`analyze_pid_drawing_index`、`extract_drawing_index_from_path`、`write_pid_drawing_index_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，自动提取右下角标题栏图号、图名、版次以及单图设备/阀门/仪表/管线/页间连接符数量，自动核查 `ok`、`missing_drawing_number` 与 `duplicate_drawing_number` 三态文控状态，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 11 列 P&ID 图纸总目录；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDINDEX [SUMMARY | ALL | ISSUES | JUMP "<图号或图名关键字>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-index <PATH>`（真实中位规模 SPPID 图 CLI 独立统计 `1` 张图 `39` 台阀门，退出码 `0`）。

### 54.2 真实双标准四图成对跨标签页总目录提取与 `JUMP` 跳转实测

| 图纸代号 | 源图 SHA-256 前缀 | 文控状态 | 检出图号 / 图名 | 设备数 | 阀门数 | 仪表数 | 标记管线数 | 连接符数 |
|---|---|---|---|---:|---:|---:|---:|---:|
| `SP01` | `2164f88bbb57` | `duplicate_drawing_number` | `True` / `True` | `4` | `42` | `57` | `22` | `14` |
| `SP02` | `fc2c812dc182` | `duplicate_drawing_number` | `True` / `True` | `4` | `42` | `57` | `20` | `13` |
| `LG01` | `a0f05f81a655` | `ok` | `True` / `True` | `6` | `62` | `18` | `7` | `10` |
| `LG02` | `28ed389e23cb` | `ok` | `True` / `True` | `8` | `64` | `24` | `5` | `6` |

### 54.3 固定门禁读数

| 门禁项 | 改前读数（§53.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,254` 条（`7,165` 过 / `88` 忽略 / `1` 既有 `.pen`） | **`7,256` 条**（**`7,166` 过** / **`89` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页总目录对账与跳转），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `drawing_index.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 55. L3-3 / L3-4 / L3-6 / L6-2（#166）：应用内 P&ID 管道特殊件与异径管件统计清册、大小头双管径自动提取及巡检命令 `PIDSPECIALTY` 与 CLI `--export-specialties` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `0abc0f41e`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{specialty,valve_mto,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue166/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_specialty.txt`、`cli_export_specialties.txt`、`real_out/real166_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 55.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_166_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidspecialty_extracts_strainers_dual_size_reducers_and_spectacle_blinds_excluding_valves_and_steps_camera`（构造跨双标签页的 Y 型过滤器 `SR-16601`、跨 `100 mm -> 50 mm` 管段的同心大小头 `CONCENTRIC REDUCER`、8 字盲板 `BLANK OPEN SPECTACLE` 与对照球阀 `BALL VALVE TYPE 2`，验证阀门正交剔除、大小头双管径 `100 mm x 50 mm` 降序合成、`REDUCERS / SPECIALTIES` 分类高亮与 `PIDSPECIALTY NEXT ALLTABS` 跨标签页巡检），运行按预期在 `specialties.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`32 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/specialty.rs`（`analyze_pid_specialty_items`、`extract_specialties_from_path`、`write_pid_specialty_file`）并同步增强 `valve_mto.rs` 原生存量炸散符号 `layer + symbol_path` 联合描述符分流：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，与 `#162` `PIDVALVE` 严格正交互补，细分三大请购类别与八类子型（过滤器、阻火器、软管/膨胀节/接头、盲板/孔板/垫环、疏水阀/视镜、杂项特殊件、异径大小头、法兰/管帽），在大小头处阻断跨径线号传播以独立采集两侧管径并合成 `LargeDN x SmallDN` 规格，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 10 列管道特殊件清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDSPECIALTY [SUMMARY | ALL | SPECIALTIES | REDUCERS | FITTINGS | TYPE "<子型>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-specialties <PATH>`（真实中位规模 SPPID 图 CLI 独立提取 `9` 件非阀行内组件，退出码 `0`）。

### 55.2 真实双标准四图成对跨标签页管道特殊件与异径管件清册实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 非阀组件总数 | 管道特殊件 / 异径大小头 / 法兰管帽 | 已继承管径规格数 | 采购汇总行数 | `.csv` 清册与 `NEXT` 巡检 |
|---|---|---|---:|---|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`17`** | `12` / `5` / `0` | **`17`** | **`7`** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`32`** | `32` / `0` / `0` | **`32`** | **`5`** | **通过** |

### 55.3 固定门禁读数

| 门禁项 | 改前读数（§54.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,256` 条（`7,166` 过 / `89` 忽略 / `1` 既有 `.pen`） | **`7,258` 条**（**`7,167` 过** / **`90` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页管道特殊件与大小头清册对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `specialty.rs`、`valve_mto.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 56. L3-3 / L3-4 / L3-6 / L6-2（#167）：应用内 P&ID 工艺与公用工程管线一览表 Master Line List、跨多标签页 `From → To` 起止端追踪与巡检命令 `PIDLINELIST` 及 CLI `--export-lines` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `64bb06648`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{line_list,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue167/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_lines.txt`、`cli_export_lines.txt`、`real_out/real167_summary.json`、`fmt_arch_pytest.txt`、`rust_gates_status.json`） |

### 56.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_167_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidlinelist_traces_cross_tab_from_to_endpoints_counts_valves_flags_unterminated_and_steps_camera`（构造跨双标签页的机泵 `P-1671 -> BV16701 -> 互逆 OPC -> BV16702 -> 容器 V-1672` 保温管线 `100-PG-16701-CS150-IH`、界区外接蒸汽管线 `OPC:DWG-OSBL-901 -> V-1672` 与孤立悬空管线 `50-N2-16799-CS150`，验证 `From -> To` 动静设备优先级排序、在线阀门计数、`UNTERMINATED / LINE` 跨标签页高亮与 `PIDLINELIST NEXT ALLTABS` 聚焦巡检），运行按预期在 `lines.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`33 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/line_list.rs`（`analyze_pid_line_list`、`extract_lines_from_path`、`write_pid_line_list_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 模型，跨互逆 `PIDOPC` 自动聚合同名管线的全部连通管段，向两端自动追踪识别核心设备位号、支管母线（`HDR:*`）与外接界区连接符（`OPC:*`），按「动设备机泵 -> 外接界区 -> 静设备/母线」工程流向顺序排定 `FromEndpoint` 与 `ToEndpoint`，统计在线阀门与特殊件数量并归类 `both_terminated / single_ended / unterminated`，导出 `.json` 与带 UTF-8 BOM 的 `.csv` / `.tsv` 12 列管道命名表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDLINELIST [SUMMARY | ALL | UNTERMINATED | SERVICE "<介质>" | LINE "<线号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-lines <PATH>`（真实 SPPID 图 CLI 独立提取 `21` 条管线，退出码 `0`）。

### 56.2 真实双标准四图成对跨标签页管线一览表与 `From → To` 起止端追踪实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总管线数（跨图管线） | `both_terminated` 双端闭环 | `single_ended` 单端接续 | `unterminated` 悬空 | 在线阀门累计 | `.csv` 命名表与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`37`**（`0`） | **`37`** | `0` | `0` | **`211`** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`11`**（`7`） | **`11`** | `0` | `0` | **`99`** | **通过** |

### 56.3 固定门禁读数

| 门禁项 | 改前读数（§55.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,258` 条（`7,167` 过 / `90` 忽略 / `1` 既有 `.pen`） | **`7,260` 条**（**`7,168` 过** / **`91` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页管线命名表 `From-To` 对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `line_list.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 57. L6-1 / L6-2 / L6-3 / L3-6 / L4-6（#168）：升级一站式数字化交付总打包命令 `PIDPACKAGE v3` 及 CLI `--export-package` 八表三审 40 文件全套 EPC 移交与密码学门禁闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `af5aedf9d`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/{package,nozzle,line_list}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue168/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_package_v3.txt`、`cli_export_package_v3.txt`、`real_out/real168_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 57.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_168_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidpackage_v3_emits_all_eight_epc_schedules_and_verifies_26_file_sha256_manifest`（构造跨双标签页的机泵 `P-1681 -> BV16801 -> 互逆 OPC -> 异径大小头 100 x 80 -> 过滤器 Y-1681 -> 容器 V-1682` 及带 `PT/PC/CV` 仪表闭环与 `N-1/N-2` 显式管口的完整工艺单元，校验 `PIDPACKAGE` 输出 `schema_version = 3`、`00..07` 全套八大工程清册及 `26` 文件 SHA-256 密码学自检），运行按预期在 `schema_version == Some(3)` 断言处变红（旧版返回 `Some(2)`）。
- **转绿阶段**（`green_pidprops.txt`，`34 passed; 0 failed`）：
  1. 升级 `src/io/pid_convert/package.rs` 至 `schema_version = 3`：在原有 `01_master_bom`、`02_instrument_loops`、`03_valve_mto`、`04_utility_and_battery_limits` 与 `audits/` 三审基础上，集成 `#164`–`#167` 新增的四大专业引擎，同步产出 `schedules/00_drawing_index.csv/.json`、`05_line_list.csv/.json`、`06_equipment_nozzles.csv/.json` 与 `07_piping_specialties.csv/.json`（形成 **八套工程清册 16 文件 + 三项校审/安全底稿 4 文件 + 逐图双产物与矢量 PDF**），并在 `HandoverManifest` 新增 `drawing_index_issues`、`master_pipelines_count`、`unterminated_pipelines`、`equipment_nozzles_count` 与 `piping_specialties_count`；
  2. 同步补强 `src/io/pid_convert/nozzle.rs` 与 `src/io/pid_convert/line_list.rs` 对已升格 `PID_AUTHOR` 图纸的混合态提取精度：过滤 `Insert` 退化 `0×0` `_bbox` 并回退真实块包围盒与端口坐标，逐子段拆分多折线 `_segments`、剔除远距离默认兜底线号并补收未升格低置信度显式 `PIDNozzle` 图块与 `LwPolyline` 管段，使 `PIDPROMOTE + PIDREVIEW DEDUP` 前后的管线与管口提取规模严格一致；
  3. 同步升级 `src/app/commands/pidprops.rs`（`PIDPACKAGE`）与 `examples/pid_convert.rs`（`--export-package` / `--strict-gate`，真实 SPPID 图单图 CLI 产出 `23` 个文件、`schema_version = 3`、`handover_ready = true`）。

### 57.2 真实双标准四图成对跨标签页 `PIDPACKAGE v3` 40 文件全套 EPC 数字化移交包实测

| 交付维度 | 实测读数（`real168_summary.json`） |
|---|---|
| 源图 SHA-256 前缀（4 张：2 张 SPPID 生产图 + 2 张原生 AutoCAD 存量图） | ``2164f88bbb57`, `fc2c812dc182`, `a0f05f81a655`, `28ed389e23cb`` |
| 清单架构与准入门禁 | `schema_version = 3`，`handover_ready = true`，`strict_vendor_passed = true` |
| 双产物与版式图纸产出 | `sheets = 4`，`.pid = 4`，`PDF = 4`，互逆 `OPC = 8` 对 |
| 八大 EPC 工程清册汇总规模 | 综合清册 `249` 项 · 管线 `48` 条 · 设备管口 `136` 个 · 阀门 `158` 台 · 特殊件 `49` 件 · 回路 `49` 个 · 界区接口 `27` 个 · HAZOP 节点 `22` 个 |
| 全包受控文件与 SHA-256 总指纹 | **`40` 个文件**（总计 **`4,382,335` B**，零绝对路径泄漏，`manifest_sha256` 前缀 `4f85550f4769` 逐文件 100% 吻合） |

### 57.3 固定门禁读数

| 门禁项 | 改前读数（§56.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,260` 条（`7,168` 过 / `91` 忽略 / `1` 既有 `.pen`） | **`7,262` 条**（**`7,169` 过** / **`92` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图 40 文件全套 EPC 移交包对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `package.rs`、`nozzle.rs`、`line_list.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 58. L3-5 / L3-6 / L2-2 / L6-2（#169）：应用内 P&ID 核心静/动/换热设备数据一览表 Master Equipment Schedule、跨图重号校核与巡检命令 `PIDEQUIP` 及 CLI `--export-equipment` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `daf6dcbe8`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{equipment,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue169/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_equip.txt`、`cli_export_equipment.txt`、`real_out/real169_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 58.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_169_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidequip_builds_master_equipment_schedule_links_nozzles_lines_utilities_safeguards_flags_duplicates_and_untagged_and_steps_camera`（构造跨双标签页的机泵 `P-1691`、接有循环水 `80-CW-16902-CS150` 且跨图重复出现的换热器 `E-1692`、无位号成套设备、带显式管口与 `PT-1693` 联锁测点的缓冲罐 `V-1693` 及储罐 `TK-1694`，验证五大设备类别分拣、管口/管线/公用工程/安全保护自动聚合、`untagged / duplicate_across_sheets` 校核及 `PIDEQUIP NEXT ALLTABS` 跨标签页相机聚焦），运行按预期在 `equip.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`35 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/equipment.rs`（`analyze_pid_equipment_schedule`、`extract_equipment_from_path`、`write_pid_equipment_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 混合态图纸，按 `vessel_or_column`、`rotating_machinery`、`heat_transfer`、`storage_tank`、`package_or_misc` 五大 EPC 设备专业类别自动归类，联动 `nozzle`、`line_list`、`utility` 与 `hazop` 拓扑引擎自动聚合单台设备的接管口总数、关联管线列表、公用工程介质代号与安全联锁保护测点，核查 `ok / untagged / duplicate_across_sheets` 三态位号状态并导出 `.json` 与 13 列 UTF-8 BOM `.csv` / `.tsv` 标准设备一览表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDEQUIP [SUMMARY | ALL | VESSELS | ROTATING | EXCHANGERS | TANKS | UNTAGGED | DUPLICATES | TAG "<位号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-equipment <PATH>`（真实 SPPID 图单图 CLI 独立提取 `4` 台核心设备，退出码 `0`）。

### 58.2 真实双标准四图成对跨标签页设备一览表实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总设备数 | 塔/容器 | 机泵/动设备 | 换热设备 | 储罐/其他 | 缺位号 / 跨图重号 | 关联管口累计 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---:|---:|---|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`8`** | `2` | `4` | `2` | `0` | `0 / 0` | **`80`** | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`14`** | `14` | `0` | `0` | `0` | `0 / 0` | **`56`** | **通过** |

### 58.3 固定门禁读数

| 门禁项 | 改前读数（§57.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,262` 条（`7,169` 过 / `92` 忽略 / `1` 既有 `.pen`） | **`7,264` 条**（**`7,170` 过** / **`93` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页设备一览表对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `equipment.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 59. L3-2 / L3-3 / L3-6 / L6-2（#170）：应用内 P&ID 超压泄放保护装置清册（API 520/521 安全阀/爆破片/呼吸阀条件表）、泄放去向与铅封开 CSO/LO 合规校核及巡检命令 `PIDRELIEF` 与 CLI `--export-relief` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `083905fb6`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{relief,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue170/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_relief.txt`、`cli_export_relief.txt`、`real_out/real170_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 59.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_170_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidrelief_traces_protected_equipment_flare_and_atm_destinations_audits_cso_vs_unsealed_block_valves_and_steps_camera`（构造跨双标签页的：① 容器 `V-1701 -> 80-PG-17001 -> BV1701(CSO) -> PSV-1701 -> 100-FL-17002 -> 互逆 OPC 火炬总管` 合规泄放链；② 换热器 `E-1702 -> 50-PG-17003 -> BV1702(无铅封手阀!) -> PSV-1702 -> 80-ATM-17004` 未铅封截断阀违例链；③ 储罐 `TK-1703 -> PVSV-1703 -> TO ATM` 呼吸阀大气放空链；④ 孤立悬空爆破片 `PSE-1799`），运行按预期在 `relief.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`36 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/relief.rs`（`analyze_pid_relief_devices`、`extract_relief_from_path`、`write_pid_relief_file`）：同时支持未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 混合态图纸，细分 `safety_relief_valve`、`rupture_disc`、`breather_valve`、`emergency_blowdown` 四类超压泄放装置，沿串联泄放支管跨互逆 `PIDOPC` 双向追踪识别被保护设备、入口/出口管径与等级、最终泄放去向（`flare_header / atmosphere / closed_system / unknown`），并对串联截断手阀执行 `CSO / LO / 铅封开` 强制合规校核（标记 `compliant / unsealed_block_valve / unconnected_relief`），导出 `.json` 与 14 列 UTF-8 BOM `.csv` / `.tsv` 清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDRELIEF [SUMMARY | ALL | VIOLATIONS | FLARE | ATMOSPHERE | TAG "<位号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-relief <PATH>`（真实 SPPID 图单图 CLI 独立提取 `3` 台泄放装置，退出码 `0`）。

### 59.2 真实双标准生产图跨标签页超压泄放装置与 CSO 合规对账实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总泄放装置 | 安全阀 | 呼吸/爆破/泄放 | 火炬 / 大气 / 闭式去向 | `compliant` 合规 | 未铅封阀违例 / 悬空 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---|---:|---|---:|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`6`** | `6` | `0` | `0 / 0 / 6` | **`6`** | `0 / 0` | **通过** |
| `LG_PSV_SET` | 未升格原生 AutoCAD 存量图组 | `4f2200b7c055` + `a0f05f81a655` | **`10`** | `10` | `0` | `0 / 0 / 0` | **`10`** | `0 / 0` | **通过** |

### 59.3 固定门禁读数

| 门禁项 | 改前读数（§58.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,264` 条（`7,170` 过 / `93` 忽略 / `1` 既有 `.pen`） | **`7,266` 条**（**`7,171` 过** / **`94` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 双标准真实安全阀泄放与合规对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `relief.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 60. L6-1 / L6-2 / L6-3 / L3-6 / L4-6（#171）：升级一站式数字化移交总打包命令 `PIDPACKAGE v4` 及 CLI `--export-package` 十表三审 44 文件全套 EPC 交付与 `API 520` 安全红线门禁闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `53ad02bce`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/package.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue171/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_package_v4.txt`、`cli_export_package_v4.txt`、`real_out/real171_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 60.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_171_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidpackage_v4_emits_all_ten_epc_schedules_blocks_unsealed_psv_strict_gate_and_verifies_30_file_sha256`（先构造安全阀 `PSV-1711` 串联支路装有未标 `CSO` 的普通截断阀 `BV1711` 验证 `PIDPACKAGE ... STRICT` 一票否决阻断，再补标 `CSO` 验证 `schema_version = 4`、`00..09` 十套清册与 `30` 文件 SHA-256 自检），运行按预期在 `schema_version == Some(4)` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`37 passed; 0 failed`）：
  1. 升级 `src/io/pid_convert/package.rs` 至 `schema_version = 4`：在 `schedules/` 下新增产出 `08_equipment_schedule.csv/.json` 与 `09_relief_devices.csv/.json`，完整齐备 **`00..09` 十套 EPC 专业工程清册（20 文件）+ 三项校审/安全底稿（4 文件）+ 逐图双产物与矢量 PDF**；在 `HandoverManifest` 新增 `master_equipment_count`、`duplicate_equipment_tags`、`relief_devices_count` 与 `unsealed_relief_valve_violations`，并将 `unsealed_relief_valve_violations == 0` 正式纳入 `handover_ready` 与 `strict_gate` 强制移交准入红线；
  2. 同步升级 `src/app/commands/pidprops.rs`（`PIDPACKAGE`）与 `examples/pid_convert.rs`（`--export-package` / `--strict-gate`，真实 SPPID 图单图 CLI 产出 `27` 个文件、`schema_version = 4`、`handover_ready = true`）。

### 60.2 真实双标准四图成对跨标签页 `PIDPACKAGE v4` 44 文件十表三审 EPC 数字化移交包实测

| 交付维度 | 实测读数（`real171_summary.json`） |
|---|---|
| 源图 SHA-256 前缀（4 张：2 张 SPPID 生产图 + 2 张原生 AutoCAD 存量图） | ``2164f88bbb57`, `fc2c812dc182`, `a0f05f81a655`, `28ed389e23cb`` |
| 清单架构与安全准入门禁 | `schema_version = 4`，`handover_ready = true`，`strict_vendor_passed = true`，`unsealed_relief_valve_violations = 0` |
| 双产物与版式图纸产出 | `sheets = 4`，`.pid = 4`，`PDF = 4`，互逆 `OPC = 8` 对 |
| 十套 EPC 工程清册汇总规模 | 设备 `22` 台 · 综合清册 `249` 项 · 管线 `48` 条 · 设备管口 `136` 个 · 阀门 `158` 台 · 泄压装置 `6` 台 · 特殊件 `49` 件 · 回路 `49` 个 · 界区接口 `27` 个 · HAZOP 节点 `22` 个 |
| 全包受控文件与 SHA-256 总指纹 | **`44` 个文件**（总计 **`4,408,764` B**，零绝对路径泄漏，`manifest_sha256` 前缀 `ce3375b8507a` 逐文件 100% 吻合） |

### 60.3 固定门禁读数

| 门禁项 | 改前读数（§59.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,266` 条（`7,171` 过 / `94` 忽略 / `1` 既有 `.pen`） | **`7,268` 条**（**`7,172` 过** / **`95` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图 44 文件十表三审 EPC 移交包对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `package.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 61. L3-2 / L3-6 / L6-2（#172）：应用内 P&ID 安全仪表系统联锁因果矩阵（SIS / ESD Cause & Effect Matrix `IEC 61511`）提取、触发→逻辑→切断执行链完整性校核与巡检命令 `PIDCAUSE` 及 CLI `--export-cause-effect` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `f1dd519fb`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{cause_effect,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue172/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_cause.txt`、`cli_export_cause.txt`、`real_out/real172_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 61.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_172_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidcause_extracts_sis_esd_matrix_links_signal_wired_cross_loop_trips_flags_incomplete_and_steps_camera`（构造跨双标签页的：① 容器 `V-1721` 高压联锁变送器 `PZT-1721` 经信号线连至逻辑单元 `UZ-1720` 再连至机泵 `P-1721(TRIP_STOP)`，并跨标签页同回路联动紧急切断阀 `ESDV-1721(CLOSE_ISOLATE)` 与阀位回讯 `ZSC-1721`；② 缺失执行机构的孤立液位高高开关 `LSHH-1798`；③ 缺失触发信号源的孤立切断阀 `XV-1799`），运行按预期在 `cause_effect.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`38 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/cause_effect.rs`（`analyze_pid_cause_effect`、`extract_cause_effect_from_path`、`write_pid_cause_effect_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 混合态图纸，通过「跨图同回路号并查集 + 图面信号线拓扑并查集」自动聚拢触发源（`PSHH/PSHL/LSHH/PZT/ESD/HSC/HS`）、SIS 逻辑解算器（`SIS/UZ/PZ/LZ`）、紧急切断/泄放/停泵执行动作（`CLOSE_ISOLATE / OPEN_BLOWDOWN / TRIP_STOP`）与阀位回讯（`ZSC/ZSO/ZIO/ZIC`），自动判定 `complete_interlock / missing_actuator / orphan_actuator`，导出 `.json` 与 12 列 UTF-8 BOM `.csv` / `.tsv` 联锁因果表；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDCAUSE [SUMMARY | ALL | COMPLETE | INCOMPLETE | TAG "<位号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-cause-effect <PATH>`（真实 SPPID 图单图 CLI 独立提取 `2` 条安全联锁，退出码 `0`）。

### 61.2 真实双标准四图成对跨标签页安全联锁因果矩阵实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 安全联锁总数（跨图） | `complete_interlock` 闭环 | 缺执行机构 / 孤立切断阀 | 触发源数 / 执行机构数 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---:|---|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`4`**（`0`） | **`4`** | `0 / 0` | `8 / 4` | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`14`**（`0`） | **`14`** | `0 / 0` | `14 / 14` | **通过** |

### 61.3 固定门禁读数

| 门禁项 | 改前读数（§60.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,268` 条（`7,172` 过 / `95` 忽略 / `1` 既有 `.pen`） | **`7,270` 条**（**`7,173` 过** / **`96` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页安全联锁因果矩阵对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `cause_effect.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 62. L3-2 / L3-6 / L6-2（#173）：应用内 P&ID 自控仪表索引与 DCS/SIS 硬件 I/O 点数统计清册（SH/T 3005 / HG/T 20507）、20% 备用卡件裕量核算、取源连接校核及巡检命令 `PIDIO` 与 CLI `--export-io` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `013d01da8`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{io_list,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue173/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_io.txt`、`cli_export_io.txt`、`real_out/real173_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 62.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_173_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidio_classifies_dcs_sis_local_channels_avoids_ly_lv_double_count_computes_20pct_spare_flags_unconnected_and_steps_camera`（构造跨双标签页的：① 容器 `V-1731` DCS 液位调节回路 `LT-1731(AI) -> LICA-1731(SOFT) -> LY-1731(SOFT, 避免与 LV 重复计 AO) -> LV-1731(AO)`；② 就地压力表 `PG-1731(LOCAL_NONE)`；③ 悬空未接管变送器 `PT-1799(unconnected_field)`；④ SIS 安全联锁回路 `PSHH-1732 + HSC-1732 + ZSC-1732(3×DI) -> ESDV-1732(1×DO)`），运行按预期在 `io_list.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`39 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/io_list.rs`（`analyze_pid_io_list`、`extract_io_list_from_path`、`write_pid_io_list_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 混合态图纸，联动 `cause_effect` 安全联锁归属结果，逐台分类 `dcs / sis_esd / local` 控制系统与 `AI / AO / DI / DO / SOFT / LOCAL_NONE` 通道类型，自动剥离 `SOFT` 软点、`LOCAL_NONE` 就地表及同回路 `LY/PY/FY/TY` 重复计点，精确核算 `DCS` 与 `SIS` 净硬件点数及 `+20%` 向上取整备用裕量总容量，回溯工艺管段/设备/引压管安装连接并标记 `unconnected_field`，导出 `.json` 与 12 列 UTF-8 BOM `.csv` / `.tsv` 清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDIO [SUMMARY | ALL | DCS | SIS | LOCAL | UNCONNECTED | CHANNEL "<AI|AO|DI|DO>" | TAG "<位号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-io <PATH>`（真实 SPPID 图单图 CLI 独立提取 `47` 台仪表与程控执行元件，退出码 `0`）。

### 62.2 真实双标准四图成对跨标签页仪表索引与 DCS/SIS 机柜 I/O 核算实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总仪表/执行元件 | DCS 净硬点（`+20%` 裕量） | SIS 净硬点（`+20%` 裕量） | 就地直读表 / 软功能块 | 未接管现场仪表 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---:|---:|---|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`93`** | **`8`**（`10`） | **`31`**（`38`） | `30 / 24` | `0` | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`84`** | **`0`**（`0`） | **`56`**（`68`） | `0 / 28` | `0` | **通过** |

### 62.3 固定门禁读数

| 门禁项 | 改前读数（§61.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,270` 条（`7,173` 过 / `96` 忽略 / `1` 既有 `.pen`） | **`7,272` 条**（**`7,174` 过** / **`97` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页仪表索引与机柜 I/O 核算对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `io_list.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 63. L6-1 / L6-2 / L6-3 / L3-6 / L4-6（#174）：升级一站式数字化移交总打包命令 `PIDPACKAGE v5` 及 CLI `--export-package` 十一表四审 48 文件全套 EPC 交付与 `IEC 61511` 安全联锁残缺阻断门禁闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `0d2ac68a4`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 修改文件 | `src/io/pid_convert/package.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue174/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_package_v5.txt`、`cli_export_package_v5.txt`、`real_out/real174_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 63.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_174_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidpackage_v5_emits_eleven_schedules_and_four_audits_blocks_incomplete_sis_and_verifies_34_file_sha256`（先构造液位高高联锁开关 `LSHH-1742` 缺失紧急切断阀的场景验证 `PIDPACKAGE ... STRICT` 一票否决阻断，再补齐跨标签页 `ESDV-1742` 验证 `schema_version = 5`、`00..10` 十一套清册、四项校审安全底稿与 `34` 文件 SHA-256 自检），运行按预期在 `schema_version == Some(5)` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`40 passed; 0 failed`）：
  1. 升级 `src/io/pid_convert/package.rs` 至 `schema_version = 5`：在 `schedules/` 下新增产出 `10_instrument_io_schedule.csv/.json`，在 `audits/` 下新增产出 `06_sis_cause_effect_matrix.csv/.json`，完整齐备 **`00..10` 十一套 EPC 专业工程清册（22 文件）+ 四项校审/HAZOP/SIS 安全底稿（6 文件）+ 逐图双产物与矢量 PDF**；在 `HandoverManifest` 新增 `sis_interlocks_count`、`incomplete_sis_interlocks`、`dcs_total_hw_io`、`sis_total_hw_io` 与 `unconnected_field_instruments`，并将 `incomplete_sis_interlocks == 0` 正式并入 `handover_ready` 与 `strict_gate` 强制移交准入红线；
  2. 同步升级 `src/app/commands/pidprops.rs`（`PIDPACKAGE`）与 `examples/pid_convert.rs`（`--export-package` / `--strict-gate`，真实 SPPID 图单图 CLI 产出 `31` 个文件、`schema_version = 5`、`handover_ready = true`）。

### 63.2 真实双标准四图成对跨标签页 `PIDPACKAGE v5` 48 文件十一表四审 EPC 数字化移交包实测

| 交付维度 | 实测读数（`real174_summary.json`） |
|---|---|
| 源图 SHA-256 前缀（4 张：2 张 SPPID 生产图 + 2 张原生 AutoCAD 存量图） | ``2164f88bbb57`, `fc2c812dc182`, `a0f05f81a655`, `28ed389e23cb`` |
| 清单架构与双安全准入门禁 | `schema_version = 5`，`handover_ready = true`，`strict_vendor_passed = true`，`incomplete_sis_interlocks = 0` |
| 双产物与版式图纸产出 | `sheets = 4`，`.pid = 4`，`PDF = 4`，互逆 `OPC = 8` 对 |
| 十一表四审汇总规模 | 设备 `22` 台 · 管线 `48` 条 · 管口 `136` 个 · 阀门 `158` 台 · 泄压 `6` 台 · 安全联锁 `18` 条 · 净硬件 I/O `95` 点（DCS `8` + SIS `87`） · 特殊件 `49` 件 · 界区 `27` 个 · HAZOP `22` 节点 |
| 全包受控文件与 SHA-256 总指纹 | **`48` 个文件**（总计 **`4,528,922` B**，零绝对路径泄漏，`manifest_sha256` 前缀 `91b6cafceca5` 逐文件 100% 吻合） |

### 63.3 固定门禁读数

| 门禁项 | 改前读数（§62.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,272` 条（`7,174` 过 / `97` 忽略 / `1` 既有 `.pen`） | **`7,274` 条**（**`7,175` 过** / **`98` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图 48 文件十一表四审 EPC 移交包对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `package.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 64. L3-3 / L3-4 / L3-6 / L6-2（#175）：应用内 P&ID 改扩建碰头接点与装置界区交接清册（Tie-In Schedule `SH/T 3005 / PIP PIC001`）、双阀/盲板正隔离条件核查与巡检命令 `PIDTIEIN` 及 CLI `--export-tieins` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `f3f867945`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{tie_in,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue175/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_tiein.txt`、`cli_export_tieins.txt`、`real_out/real175_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 64.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_175_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidtiein_extracts_explicit_tp_and_battery_limit_tieins_grades_dbb_blind_single_and_hazard_isolation_and_steps_camera`（构造跨双标签页的：① 显式碰头点 `TP-1751` 串联切断阀 `BV1751` + 8字盲板 `SB-1751` 进入 `V-1751` 判定 `dbb_or_blind_ready`；② 外接管廊界区 `DWG-OSBL-901` 仅单道阀 `GV1752` 判定 `single_valve_shutdown_only`；③ 装置内互逆配对 `OPC` 自动剔除；④ 无阀无盲板直连换热器 `E-1752` 的 `TP-1759` 判定 `unisolated_direct_hazard`），运行按预期在 `tieins.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`41 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/tie_in.rs`（`analyze_pid_tie_ins`、`extract_tie_ins_from_path`、`write_pid_tie_in_file`）：统一兼容未升格 `.dxf`/`.dwg`/`.pid` 与已升格 `PID_AUTHOR` 混合态图纸，融合显式碰头标注（`explicit_callout`）与未在装置内配对的外接界区连接符（`battery_limit_opc`），向内串联回溯切断阀与 8字盲板/盲法兰并分级判定 `dbb_or_blind_ready / single_valve_shutdown_only / unisolated_direct_hazard`，导出 `.json` 与 13 列 UTF-8 BOM `.csv` / `.tsv` 标准碰头接点清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDTIEIN [SUMMARY | ALL | READY | SINGLE | HAZARDS | SERVICE "<介质>" | TAG "<接点号/线号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-tieins <PATH>`（真实 SPPID 图单图 CLI 独立提取 `14` 个界区/碰头接点，退出码 `0`）。

### 64.2 真实双标准四图成对跨标签页碰头接点与界区隔离分级实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总碰头/界区接点 | 显式标注 / 外接 OPC | 双阀或阀+盲板正隔离 | 单阀停车隔离 | 无阀直连高危 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---|---:|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | **`23`** | `0 / 23` | **`2`** | **`13`** | `8` | **通过** |
| `LG01 + LG02` | 未升格原生 AutoCAD 存量图对 | `a0f05f81a655` + `28ed389e23cb` | **`4`** | `0 / 4` | **`0`** | **`4`** | `0` | **通过** |

### 64.3 固定门禁读数

| 门禁项 | 改前读数（§63.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,274` 条（`7,175` 过 / `98` 忽略 / `1` 既有 `.pen`） | **`7,276` 条**（**`7,176` 过** / **`99` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页碰头接点隔离分级对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `tie_in.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 65. L3-3 / L3-6 / L6-2（#176）：应用内 P&ID 绝热与伴热管线分级统计清册（Insulation & Heat-Tracing Schedule `SH/T 3022 / GB/T 8175`）、保温/保冷/电伴热/防烫厚度拆解与材料汇总及巡检命令 `PIDINSUL` 与 CLI `--export-insulation` 闭环（2026-11-22）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-22` |
| 基线提交 | `d1df0e35c`（`main`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| 语料清单摘要 | `manifest_sha256 = 487b320319a9dfad20b1f9b70c8647ad2885ece4d2f8d3a217f71c88b9112038` |
| 新增 / 修改文件 | `src/io/pid_convert/{insulation,mod}.rs`、`src/app/commands/pidprops.rs`、`examples/pid_convert.rs` |
| 外部证据子项 | `2026-11-22-issue176/`（`red.txt`、`green_pidprops.txt`、`real_multi_tab_insul.txt`、`cli_export_insul.txt`、`real_out/real176_summary.json`、`fmt_newhunks.txt`、`rust_gates_status.json`） |

### 65.1 先红后绿与设计摘要

- **先红阶段**（`red.txt`，`RED_176_RC=101`）：在 `src/app/commands/pidprops.rs` 新增 `pidinsul_parses_hot_cold_eht_pp_thickness_rolls_up_mto_flags_missing_and_mismatched_insulation_and_steps_camera`（构造跨双标签页的：① 电伴热管线 `100-WO-17601-CS150-EH50` 含阀门保温盒 `BV1761`；② 保冷管线 `150-PG-17602-CS150-C40`；③ 漏标厚度保温管线 `80-LS-17603-CS300-IH`；④ 跨互逆 `OPC` 一端标 `-H40` 一端漏标的 `100-PG-17604-CS150`；⑤ 防烫管线 `50-HS-17605-CS300-PP25`；⑥ 无绝热循环水管线 `80-CW-17699-CS150`），运行按预期在 `insul.json` 断言处变红。
- **转绿阶段**（`green_pidprops.txt`，`42 passed; 0 failed`）：
  1. 新增 `src/io/pid_convert/insulation.rs`（`analyze_pid_insulation`、`parse_insulation_spec`、`extract_insulation_from_path`、`write_pid_insulation_file`）：按核心 4 段管线标识 `(管径, 介质, 序号, 等级)` 跨图归并同序号管路，自动拆解六大绝热/伴热类别（`hot_insulation / cold_insulation / electric_heat_tracing / steam_or_fluid_tracing / personnel_protection / acoustic_or_jacket`）与数值厚度（`thickness_mm`），生成带阀门保温盒统计的 MTO 分组汇总表，校核 `ok_with_thickness / missing_thickness / inconsistent_across_run`，导出 `.json` 与 13 列 UTF-8 BOM `.csv` / `.tsv` 清册；
  2. 在 `src/app/commands/pidprops.rs` 注册实现 `PIDINSUL [SUMMARY | ALL | TRACED | HOT | COLD | PERSONAL | ANOMALIES | CODE "<代号>" | NEXT] [ALLTABS] [EXPORT "<.json|.csv|.tsv>"]`，并在 `examples/pid_convert.rs` 新增 `--export-insulation <PATH>`（真实 SPPID 图单图 CLI 独立提取 `15` 条绝热/伴热管线，退出码 `0`）。

### 65.2 真实双标准四图成对跨标签页绝热与伴热清册实测

| 图纸组 | 样本形态 | 源图 SHA-256 前缀对 | 总扫描管线 | 绝热/伴热管线 | 电伴热 / 保温 / 保冷 | 阀门保温盒累计 | MTO 采购分组 | `.csv` 导出与 `NEXT` 巡检 |
|---|---|---|---:|---:|---|---:|---:|---|
| `SP01 + SP02` | 未升格 SPPID 拆分生产图对 | `2164f88bbb57` + `fc2c812dc182` | `37` | **`29`** | `2 / 25 / 2` | **`188`** | **`10`** | **通过** |
| `LG01 + LG02` | 常温消防冷却水存量图对 | `a0f05f81a655` + `28ed389e23cb` | `11` | **`0`**（零误报） | `0 / 0 / 0` | `0` | `0` | **通过** |

### 65.3 固定门禁读数

| 门禁项 | 改前读数（§64.3） | 改后实测 | 结论 |
|---|---|---|---|
| `cargo test --offline --locked --lib` | `7,276` 条（`7,176` 过 / `99` 忽略 / `1` 既有 `.pen`） | **`7,278` 条**（**`7,177` 过** / **`100` 忽略** / **`1` 同一既有 `.pen` 字重失败**） | `+2` 条 Rust 测试（`+1` 常规 + `+1` 四图跨标签页绝热与伴热清册对账），**0 新增失败** |
| `cargo clippy --offline --locked --lib` | `656` 条警告 | **`656` 条警告** | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | `1,051` 条警告 | **`1,051` 条警告** | **0 新增警告** |
| `scripts\fmt-newhunks.ps1` | — | `insulation.rs`、`mod.rs`、`pidprops.rs`、`examples/pid_convert.rs` 全部 **`new=0`** | **0 格式偏差** |
| `python scripts/arch_check.py report` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | `33 module pairs, 183 files`，`io` 四行 `3, 1, 1, 1` | **0 新增向上依赖** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | `202 passed` | **`202 passed`** | **全绿** |

---

## 66. 阶段一与协同主线全量对账收口：关联单 `#116 / #117`、协同总单 `#17` 闭环及深度质量审计四项回归修复（2026-11-24）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-11-24` |
| 关联归档提交 | `#116`（`32ac241dd` `.sym` 预览与只读标签页）、`#117`（`7a43bf4bf` + `pid-parse @ 7cb03e48a` 备份包码表缺口三计数）、`#17` 协同全线收官（`#18`–`#105` 含 Pencil 桌面验收 `30b88118d` / `a57d8acff`）、深度审计修复（`b5bc6a095`、`487fa9589`、`6aab9f474`） |
| `rustc -V` | `rustc 1.102.0-nightly (65ce8611f 2026-11-18)` |
| `pid-parse` 钉定提交 | `7cb03e48a564311d6b83cbde5bc1af9dc79e8e51` |
| 外部待办状态 | 仅余 **`RES-06`**（受控 SPPID 验收环境 `c1/d` 真机预检）与 **`RES-15`**（外部数字化交付平台通道与回执）；`#106` 保持 `OPEN` |

### 66.1 收口对账与四项隐性质量/构建回归修复摘要

1. **阶段一关联单全部闭环**：
   - `#116`（合并提交 `32ac241dd`）：完成备份面板 `.sym` 缩略图、只读标签页及参考数据检索合入 `main` 并关单；
   - `#117`（提交 `7a43bf4bf` + `pid-parse @ 7cb03e48a`）：完成备份包导出侧 `unmapped_leaf_levels`、`unmapped_specialty_codes`、`plant_added_instruments_skipped` 三项缺口计数恒定输出并关单；
   - `#17`（协同设计总单）：全部 88 个子单（`#18`–`#105`）及 `#24 / #43–#47` Pencil 桌面帧校验与导出对拍全部收官关单。
2. **深度质量审计四项回归修复（均以原子提交合入 `main`）**：
   - **集成测试对齐（`b5bc6a095`）**：更新 `tests/pid_import.rs` 两处随 `RD-13 / RD-14` 演进的旧断言（`(Left, Baseline)` 按 DXF 规格校验 `alignment_point.is_none()`；图框原点改对图纸真实 `igSmartFrame2d` / `FramePlacement` 原点），`pid_import` 恢复 `68 / 68` 全绿；
   - **`wasm32-unknown-unknown` 构建修复（`487fa9589`）**：为 `crates/ocs_collab/Cargo.toml` 补齐 `wasm32` 目标 `uuid = { version = "1", features = ["js"] }`（零改动 `Cargo.lock`），并补齐 `OpenCADStudio` 各 native-only 协同/备份/导出分支条件编译，`wasm32` 目标恢复零报错通过；
   - **测试档 Clippy 复原与架构解耦（`6aab9f474`）**：清除 `src/app/collab/` 与 `src/app/pid_shell/pid_shell_chrome.rs` 新增的 6 处测试档告警（`--lib --profile test` 降至 **`1,049`**，优于基线 `1,051`）；将 `ConflictListItem` 数据结构下沉至 `src/ui/window/pid_collab.rs` 并由 `src/app/collab/query.rs` 向下重导出，`arch_check.py` 向上依赖文件数回落至基线 **`183`**（`ui -> app: 39`，`io` 四行维持 `3, 1, 1, 1`）。

### 66.2 全量十项验证门禁实测读数（`6aab9f474`）

| 门禁项 | 实测读数 | 达标结论 |
|---|---|---|
| `cargo test --offline --locked -p ocs_collab -p ocs_collab_server -p ocs_save` | **`387 passed; 0 failed; 0 ignored`**（`ocs_collab` `113+2`、`ocs_collab_server` `212+22+1+1+2+1+1`、`ocs_save` `32`） | **通过** |
| `cargo test --offline --locked -j 2 --tests --no-fail-fast` | **`8,291 passed; 0 failed; 116 ignored`**（含 `--lib` `8,035 passed / 0 failed / 116 ignored`、`integration` `150`、`pid_import` `68`、`pid_legend` `31`、`dwg_acadsharp_samples` `3`、`pid_panel_localization` `2`、`bevy_composite_shader` `1`、`text_width_variants` `1`） | **0 失败全绿** |
| `cargo check --offline --locked --examples` | 退出码 `0` | **通过** |
| `cargo check --offline --locked -j 2 --workspace --all-targets` | 退出码 `0` | **通过** |
| `cargo check --offline --locked --target wasm32-unknown-unknown` | 退出码 `0` | **通过** |
| `cargo clippy --offline --locked --lib` | **`656` 条警告**（基线 `<= 656`） | **0 新增警告** |
| `cargo clippy --offline --locked --lib --profile test` | **`1,049` 条警告**（基线 `<= 1,051`） | **较基线 `-2`** |
| `python -m pytest scripts/pid-platform -q -p no:cacheprovider` | **`590 passed`** | **全绿** |
| `python -m pytest scripts/sppid -q -p no:cacheprovider` | **`202 passed`** | **全绿** |
| `python scripts/arch_check.py report` | **`33 module pairs, 183 files`**（`ui -> app: 39`，`io` 四行 `3, 1, 1, 1`） | **复原基线** |

---

## 67. 阶段一后续专项（本地分支 `fix/pid-export-geometry`）：`.pid` 图面保真导出与散线存量图识别深化阶段对账（2026-12-01）

| 项 | 值 |
|---|---|
| 测量日期 | `2026-12-01` |
| 导出线分支与最新提交 | `fix/pid-export-geometry @ e9aeffcad`（相对 `main @ 77875def0` 共 25 个提交，未推送，工作区干净） |
| 识别线克隆分支与最新提交 | `cursor/pid-legend-suqiao-385b @ 458da6684`（含第 16 步第 4 批未提交改动：6 个已改文件 `+313 / -17` 与 1 个新增文件 `outlines.rs`；2026-12-03 已提交为 `8fc4e76d0` 并拣入导出线 `9fe517c29`，见 §67.4） |
| 合并后量化基线标记 | `m16c`（前序合并前基线为 `step12g @ 919bbb2e2`、`step10c @ a3d61b28a`、`frame3 @ 0ac805d9d`；仓库外构建与证据目录） |
| 真机与外部平台状态 | **SPPID 真机打开（`c1`）/ 发布对账（`d`）及外部交付平台回执（`RES-15`）均仍未验证** |

### 67.1 已提交与已落盘项

1. **导出图面线第 1–12 步与合批提交（`fix/pid-export-geometry`，25 个本地提交）**：
   - 第 1–9 步与对象表登记（`008d1309b..bdaf7cc3d`）：完成图面量化核对、按原图摆放、符号内嵌图形写入、位号线号按原图位置方向对齐、未识别图形按普通线条文字带入、字高字体字宽保真及对象登记进图纸对象表。
   - 合并识别第 16 步第 1 批（`aee015eaf`）与新对象按簇表分段编号（`91798dbda`）。
   - 第 14、11 步（`3e83b71ef`、`0ac805d9d`）：用原图图框与标题栏替代模板图框，页面按原图图纸大小（含加长图幅）原样导出，未识别块引用内文字跟着带入。
   - 第 10 步（`69fdefba1`、`a3d61b28a`）：仅跳过顺着管线贴边走的那一截线条，保留搭在管线端点或符号底下的图形线条。
   - 第 12 步（`09becffab`、`919bbb2e2`）：`pid-write` 与 `pid-convert` 支持线宽与虚线覆盖样式，管线按原图实体分段对齐粗细与虚实（颜色暂保持全黑待拍板）。
   - 合入识别线第 16 步第 2、3 批与第 17 步第 1 批（`9ae409883`、`b1f224d1d`、`1c1d68951`、`e9aeffcad`），并在 `e9aeffcad` 上完成测试程序编译与四组双路径量化审计 `m16c`（`failed=0`）。
2. **识别线第 15–17 步（并行独立克隆工作树）**：
   - 第 15 步（未改代码）：完成符号库图形与原图对照清单（`46` 类元件 `11,942` 个实例：一致 `12` 类 `8,192` 个、大体一致 `13` 类 `2,474` 个、不一致 `21` 类 `1,276` 个）。
   - 第 16 步第 2、3 批与第 17 步第 1 批共 4 个提交（`f570e0f92`、`501deb852`、`5b1d1ba45`、`458da6684`）已合入导出线。
   - 第 16 步第 4 批（图幅连接符）已完成编码、编译与试跑（未跑测试、未提交、未写交接文件）。2026-12-03 补跑测试后提交，见 §67.4。

### 67.2 合并后量化实测读数（`m16c @ e9aeffcad`）

| 批次 | 导出路径 | 线宽一致（实测/采样） | 原图虚线保持（实测/采样） | 实线误画虚线 | XML 逐字节对账（vs `audit6`） | 标题栏格线误认管线（`runs_in_frame`） |
|---|---|---|---|---:|---|---|
| `legacy12`（12 张存量图） | `direct` | `98,569 / 98,570`（`100.00%`） | `6,933 / 6,933`（`100.00%`） | `0` | `24 / 24` 一致（`0` 差异） | `0 / 2,190` |
| `legacy12`（12 张存量图） | `promoted` | `98,550 / 98,569`（`99.98%`） | `6,933 / 6,933`（`100.00%`） | `0` | `24 / 24` 一致（`0` 差异） | `0 / 2,194` |
| `legacy25`（25 张存量图） | `direct` | `290,063 / 290,110`（`99.98%`） | `18,422 / 18,422`（`100.00%`） | `0` | `50 / 50` 一致（`0` 差异） | `0 / 3,650` |
| `legacy25`（25 张存量图） | `promoted` | `290,030 / 290,107`（`99.97%`） | `18,420 / 18,420`（`100.00%`） | `0` | `50 / 50` 一致（`0` 差异） | `0 / 3,816` |
| `orig92`（93 张散线原图） | `direct` | `2,067,253 / 2,067,512`（`99.99%`） | `176,103 / 176,153`（`99.97%`） | `0` | `186 / 186` 一致（`0` 差异） | `10 / 12,564`（合并前 `112`） |
| `orig92`（93 张散线原图） | `promoted` | `2,067,175 / 2,067,509`（`99.98%`） | `176,098 / 176,153`（`99.97%`） | `0` | `186 / 186` 一致（`0` 差异） | `17 / 13,240`（合并前 `176`） |
| `sppid90`（90 张有效图） | `direct` | `1,143,168 / 1,143,194`（`100.00%`） | `26,415 / 26,415`（`100.00%`） | `0` | `180 / 180` 一致（与 `step12g` 亦 `0` 差异） | `0 / 27,070` |
| `sppid90`（90 张有效图） | `promoted` | `1,143,102 / 1,143,194`（`99.99%`） | `26,415 / 26,415`（`100.00%`） | `0` | `180 / 180` 一致（与 `step12g` 亦 `0` 差异） | `0 / 25,097` |

- **语义识别与覆盖变化（`m16c` 等价 `audit6`）**：`orig92` 配对真值 `88` 张图导出符号 `8,860 / 14,961`（`59.2%`），位号找得到 `6,652 / 9,105`（`73.1%`），`PIDPipingConnector` `12,248`（真值 `7,830`）、`PIDPipingBranchPoint` `3,735`（真值 `4,612`）、`PIDPipeline` `1,704`（真值 `3,816`）；`sppid90` 符号 `14,270 / 14,566`（`98.0%`）保持不变；`legacy25` `2,593` 个符号；`legacy12` `1,397` 个符号。图面覆盖对比（`step12g -> m16c`）显示 `orig92 direct` 符号采样缺口从 `3,337` 降至 `1,151`（`700,720 / 701,871`），管线采样翻倍且 `0` 缺口（`115,960 -> 233,424`），`no_room` 全为 `0`。
- **识别线第 4 批未提交试跑参考数（尚未测试与提交）**：页间连接 `790 / 817`（前一批为 `156 / 817`），断前正排查漏认的 `32` 个实例。

### 67.3 门禁现状与未完成项清单

- **门禁现状**：前序基线 `step12g`（`919bbb2e2`）已通过相关单元测试 `261` 条、全量库测试 `8,114` 条（`0` 失败）、`9` 个真实图纸测试与 `rustfmt` 增量检查 `0` 差异；合并后当前最新提交 `e9aeffcad` 已完成编译和四组 `m16c` 量化审计，**尚未在 `e9aeffcad` 上补跑单元测试、全量库测试、9 个真实图纸测试与 `fmtcheck`**。
- **导出线未完成项**：
  1. 在 `e9aeffcad` 上补跑单元测试、全量库测试（需短临时路径）、9 个真实图纸测试与增量格式化检查，并补齐 `m16c` 对照读数与交接记录；
  2. 第 12 步颜色收尾（写入层 `LineLook.colour` 已支持，待用户从 4 选 1 方案拍板后在 `loose.rs` 接入）；
  3. 第 13 步填充实现（仅完成调研：`SOLID HATCH`、变宽多段线箭头与 `SOLID` 实体写成 `igBoundary2d 0x0013` + 填充覆盖样式，并在 `layout_audit` 增加填充覆盖读数）；
  4. 第 18 步收尾（补齐 `clippy`、`arch_check`、`pytest`、前后对比图、总汇报、真机确认清单以及待用户确认后的推送）。
- **识别线未完成项**：
  1. 对当前第 4 批（图幅连接符）未提交改动补跑 `cargo test --lib pid_legend` 与 `cargo test --test pid_legend`，决定是否继续排查剩余 32 个漏认或先提交；
  2. 补写第 16 步第 3 批与第 4 批交接文件，工作区干净后 rebase 到导出线最新提交 `e9aeffcad`；
  3. 第 16 步剩余类别（管口、设备、法兰、图块画的仪表/阀门对照、阀门执行机构成员句柄、调节阀旁小阀位号）；
  4. 第 17 步剩余项（信号线与管线分离、标注引线指管线的线号、设备外形线误认管线）。
- **待用户拍板事项（3 项）**：① 第 12 步线的颜色方案；② 第 15 步符号对照清单里的 3 项取舍（库内有更合适符号的 10 类是否替换、库内缺失的 12 类处理策略、4 类待定元件定性）；③ 何时推送分支及上 SPPID 真机验证。
- **既有外部阻塞项**：`RES-06`（SPPID 真机打开 `c1` 与发布对账 `d`，新增原图图框、分段编号、线覆盖样式、分段管线与后续填充的真机确认清单）与 `RES-15`（外部交付平台通道与回执）。

### 67.4 识别线第 16 步第 4 批提交与合入（2026-12-03）

- **提交**：识别线克隆 `8fc4e76d0`「箭头头的框认作图幅连接符，框里写的字作它的位号」（7 个文件 `+739 / -17`，含新增 `src/io/pid_legend/outlines.rs`），无冲突拣入导出线为 `9fe517c29`。剩余 `32` 个页间连接漏认未继续排查，留作后续批次。
- **测试**：识别线 `cargo test --test pid_legend` `40 passed`；`cargo test --lib pid_` `978 passed, 1 failed, 25 ignored`。导出线 `9fe517c29` 上 `--test pid_legend` `40 passed`、`--test pid_import` `68 passed`。
- **唯一失败项与本批无关**：`app::pid_shell::pid_backup_screen::pid_backup_screen_ui4_clear_cache_and_classic_panel_actions_respect_export_busy` 在 `pid_backup_screen.rs:391` 报 `no entry found for key`（界面绘制结果里找不到 `classic_panel` 按钮的位置）；在未含本批的导出线 `e9aeffcad` 上同样失败，属既有问题，待单独排查。
- **仍未补跑**：全量库测试、9 个真实图纸测试、`fmtcheck` 与第 4 批合入后的量化审计（§67.3 导出线未完成项 1 仍有效）；第 4 批交接文件未写。
- **推送**：经用户确认，只把 `fix/pid-export-geometry` 作为分支推到 `origin`，不合入 `main`；SPPID 真机验证仍待 `RES-06`。

## #210 · 单图转换送测预检（2026-12-18）

- Windows、Python 3.12.10、pytest 9.1.1，使用合成 PID 与 Data/Meta。基线为 `94dc34808`，交接源码取自 `ee2c7623d`。原 52 项身份测试在基线通过 1 项、失败 51 项。加入更新后的原有 7 项回归后，基线 7 过、52 败，应用交接改动后 59/59 通过。
- 模拟执行、缺 PID、发布缺 Meta、发布结果为假四例，修复前均错误放行。修复后退出码依次为 2、1、1、1，均不可送测。受控模拟正例退出 0，允许静态检查的无运行器分支退出 0 时仍不可送测。
- 另加 3 个实测会误放行的反例，覆盖 JSON 内重复模式、重复成功标志、输入 Meta 内文件名错配。修复前 3 败，修复后 3 过。隔离候选 `python -m pytest scripts/sppid` 共 258/258 通过，含 Windows PowerShell 的 dry-run 契约。全程没有向外部环境投递。首图独立验证归 #212–#215，不能用模拟回执签收工程图。

## #211 · 公开双格式核对与图幅修复（2026-12-18）

- 固定 94dc34808 的隔离源码并加入本单改动，未混入并行工作区改动。Windows 使用 nightly-2026-11-13、锁定的 pid-parse fdb16db6 和调试程序。生成器在 pid_legend 的 layer_table_ab 中显式运行，生成并重新载入 24 份公开合成图。重复使用已存在目录时被拒绝，原输入与产物清单复查完整。
- 修复前 12 对 XML 相同，4 对画面不同。framed 的直线数为 3/5，exploded 为 14/16。两个图层表设置都能复现。缺失文件头范围的单元用例预期为 420 × 297 毫米，实际为空。保留图框和有效文件头的优先级，仅在图框层两条可见纸边从原点完整覆盖同一标准图幅、组合唯一且图内内容符合时补用纸边。新测试覆盖错层、隐藏、尺寸不符和管线误判。
- 修复后两轮各 12 对，24 份 PID 的 188 条表示绑定及 48 份 Data/Meta XML 每轮核对通过。22 个反例每轮均拦截，另用独立线段错位反例核对图形差异。两种图层表的直线数分别恢复为 3/3 和 14/14。PyMuPDF 与 Poppler 在两轮均未发现双路画面差异。与修复前同输入的 XML 摘要和绑定数量保持不变。双路及跨轮的 PID 差异只定位到 JSite 目录时间字段。
- 最终验收使用隔离目录中的 matrix05、matrix06。结果摘要分别为 d9603c4c9767795f307eaf6eab674d87d9093689d903676af22f027dd85d7d3f、94e1a375c738e036e050ec4ede7e44c5e3a1a0afc7df953ff4e7d6751e4baafe。程序摘要前缀为 pid_convert 673bfefc1b34、pid193_probe 835e0774fd9f。曾因内存不足中断的编译与样例轮次未计入通过结果。
- 同版全库基线 8181 过、0 败、118 忽略。修复后降低编译并发重跑，8182 过、0 败、118 忽略。两组 Clippy 均退出 0，应用警告 679 和 1014，逐项对照零新增。三个 Rust 文件 fmt-newhunks 均 new=0。分层报告 33 对、183 个文件，增量为零，pid 模块仍未分层。最终 Python 全量 270/270 过。仅公开合成验证，工程首图另按 #212–#215 核验。

## #193 · 首图复核工具与待补资料（2026-12-18）

- #210 的逐图预检见 fe3e216f8。#211 的公开核对器与图幅修复见 07a7da609。运行步骤见 [双路复验说明](../../handoff/issue-193/paired-audit.md)。同一候选的 compare --repeat、verify-repeat 和工程核对表在本机离线验证，工程模式的合成保护用例不计作首图实测。
- 公开 piped 实跑两轮，清单复验退出 0。用该合成批次生成工程结论时退出 2，未产生核对表。12 项脚本回归覆盖摘要、来源隔离、输入与 UID 变化、重复计数、共同分母和待核项。最终隔离候选 Python 全量 270 过，含上述 12 项。
- #212 阻断。可见原生手绘候选与原厂导出 DXF，未核实指定收发球工段同版原始 DWG 与 DXF、手绘对照和目标位号之间的对应关系。阶段一通用模板的三个本机副本摘要相同，缺首图预先核准的独立摘要记录。原图、种子核准与匹配的原生符号、识别规则、字体及导出配置齐备后才可冻结。
- #213–#215 未完成实图验收。待以同一首图完成两轮五件成果回读和工艺裁决，按同一分母汇总正确、错识、漏识，另列额外识别和待核。当前无实图准确率和格式推荐，暂不扩图。受管项目和 SPF 接收仍需独立留证。

## #182 · 双图操作与保存反馈（2026-12-18）

- #216 在 `94dc34808` 先复现同句柄位号和图签跨图误写，两项失败。按图页 ID、代次和页面隔离输入后，新增 8 项常规回归全部通过。#217 对照交接六处改动，校验补丁并用默认 Forge 生成两图。旧实验的两份固定摘要 DWG 缺失，原 14 项未复跑。完整复跑样图生成脚本 1/1 通过。第二批样图有一轮未及时读到修改标记，保存前停止，增加观测和按原节奏两次复测均通过。
- #218、#219 在干净提交 `f640cf3ee` 的 Windows 实窗核对工作区、主题、鼠标和双向快捷键、筛选、视角、选择与空选。A 草稿切 B 回车后两图仍为 V-8101、V-8202。保存后新进程读回 A 1.8 MPa、B 1.6 MPa。占用时明确报错且文件未变，解除占用后实窗重试和冷重开通过。同名和手选 XML 均提示关联待核验，切图和关页后迟到的选择未影响 B。
- Forge 全库 8190 过、0 败、118 忽略，含七组界面 88 项。双 Clippy 退出 0，警告 678 / 1013，源码诊断无新增。12 个 Rust 文件格式新增为零。向上依赖 33 对、183 文件，增量为零，`pid` 仍未分层。37 个令牌同步，Python 860 过。版本、程序摘要、样本和边界见 [实窗验收报告与脱敏截图](../../evidence/2026-12-18-issue-182/README.md)。

## #196 · Windows 开发与测试环境（2026-12-18）

- 固定提交 `94dc34808` 的离线库测试 8,181 过、118 忽略。验收工作树 `4412038fb` 含本地修改，S03 测试原先直接覆写已锁图纸，在 Windows 报错 32。走应用受保护保存后，隔离组 5 项通过，全量 8,196 过、119 忽略、0 败。新增的真实 DXF 回放缺获准实物，未计作通过。
- 独立 Python 3.12.10 环境复测 862 项全部通过。两种 Clippy 退出 0，19 个 Rust 文件无新增格式偏差，分层增量为零。桌面版经唯一出口发布，核对程序内嵌提交号和主窗口正常退出。详见 [环境版本、复测条件与程序指纹](../../evidence/2026-12-18-issue-196/README.md)。

## #227 · 工程校审与清册放行（#200）

- 纯基线 `94dc34808` 仅加测试，合成 DWG A-200 主数据损坏、当前图停用 DR-009 时错误数为 0，漏掉 5 条主数据检查，另有 3 条范围不适用。单册仍写出 1 件，整包 15 件。其他两档直接中止，无法解释执行范围。
- 候选三档范围 × 三种主数据 × DR-009 启停共 18 组逐一核对 E04、E05、S4 和磁盘回读。损坏 6 组均阻断且零写入。未配置时开关启用阻断、停用带说明放行。正常组通过，当前图单列 3 条不适用。混合图损坏、修复重检和底栏一并覆盖。
- 定向 11 项通过，含未识别图、未打开 DWG 等长等时间戳换版和暂存失败。证据见 `issue227_` 测试及 #200 共版验收记录。

## #178 · 导出忙时的备份页操作（2026-12-18）

历史记录曾在定位经典面板按钮时失败。本轮在 `94dc34808` 原样复测，备份页及导出界面合计 16 项已绿，未改布局。候选在 1600×1000 亮暗两版按坐标核对四个操作按钮，清缓存受阻且有提示，经典面板仍可打开，16 项通过。无须用真实工程包验证此合成交互。

## #179 · 重新编译转换工具和真实图冒烟（2026-12-18）

原始对照的公开文件保护 20 项中 10 项失败。固定候选重建调试工具，标准路径 `target/debug/examples/pid_convert.exe` 与验收程序 SHA-256 一致，均为 `a881f69dac401c605e93abd2b3c3fd42fb820ae9636a92d8f690e6ade2c3370d`。两处各复跑 20 项均通过。QA01、QA02 显式启用种子和出图，逐图生成 Data、Meta、智能图纸、PDF、覆盖报告五件。A 级重读分别为 221/221、520/520，错绑 0，出图校验通过。额外复测标准路径的两组输出均与正式对账逐字节相同。

## #180 · 双主题与原生设计证据（2026-12-18）

规格术语检查原先 589 过、1 败，修正第 23 行为“页间连接符”，新增 2 条画板回归后 592 项通过。S03 水平网格曾有 22 处各超宽 20 像素。修正后 S01、S02、S03、S05、S05b、S06 双主题原生导出 12 张，1,922 次节点检查零裁切。37 个令牌同步，运行时验证 400 ms 延迟、出现与移出。见[原生 PNG 索引](../../pid-platform/design/side-by-side/phase1/native-export.txt)和[实现对照](../../pid-platform/design/side-by-side/differences.txt)。

## #181 · 核对、预检与五件原始字节（2026-12-18）

原始对照重复写 QA01，智能图纸的 12 条目录记录共 72 字节时间差，其他字节一致。补齐 CFB 未设置值并保留种子时间，未编辑核对沿用原图版本。QA02 首次回放发现多图元分支点误显图签，修复后原首项显示可编辑属性与只读依据，空选和无关多选回归通过。测试包含取消与重启、部分导出、输入换版保护、失败留屏、旧件保护和实际回执。

同图同配置、无人工编辑。每图 CLI 两轮、桌面 GUI 亮暗各一轮，原始的五件文件按六组两两比较，合计 60/60 完全相同，目录时间差 0、其他字节差 0。独立 StrictVendor 复核 16 份 XML，零违规。GUI 使用 iced 离屏控件与真实后台任务。原版试开与 SPF 发布未执行。

## #199 · 同版结项门禁（2026-12-18）

隔离基线 `e1bd781fd` 加 19 个 Rust 文件及配套设计、测试改动，源码指纹 `05ea59de38bd3c10a9601d6a5103bdd8dd58795c0cca95ec29a3bf359561dbf5`。锁定离线库测试 8,211 过、0 败、119 忽略，真实图忽略项另行跑 4 次通过。备份 16 项、七组界面 101 项、保护与回归 21 项单列，不叠加。两次 Clippy 退出 0，基线及候选源码主警告均为 708 / 1,107 条，新增 0。19 个 Rust 文件格式新增为零，向上依赖 33 对、183 个文件，增量 0，既有 pid 模块仍未分层。Python sppid 270 项与设计 592 项全过。见[验收报告](../../evidence/2026-12-18-issue-199/README.md)和[脱敏数据](../../evidence/2026-12-18-issue-199/acceptance.json)。

## #220 · 同名冲突（2026-12-18）

旧 CLI 对同主名输入报告 2 套，实际 1 套。8f3336747 在输入队列、批量识别及写出前拒绝跨目录、跨格式、大小写冲突。三类冲突输入摘要保持不变，不同名对照 2 套可读且 DocUID 独立。

## #221 · 每图完整交付与原位保存（2026-12-18）

旧版遇到 Meta 目录仍清除未保存标记，移交包会清空已有目录。2e66b1346 先暂存再交付，目录、只读、占用、发布中途冲突及后置校验失败均有回归。原位保存恢复原件和配套文件，重试成功。另存和移交包保留已有目标。

## #222 · 命令行文件保护（2026-12-18）

0735ba305 纳入公开保护脚本。原始对照 10/20，固定候选及 #179 程序各自 20/20，正控 6 项全部通过，脚本退出 0。好坏混批返回 1 并保留正常图，摘要与索引或 Data 同址时拒绝。详见[逐项结果](../../evidence/2026-12-18-issue-197/cli-guards.json)。

## #223 · 本轮回执和校验（2026-12-18）

旧版仅 XML 误算 5 件。d5b9cb8ea 依发布清单计数，单图和批次各 8 种组合通过，仅 XML 为 3 件，关闭 XML 不改写，未执行出图时不显示通过。QA01、QA02 各 5 件，A 级关联 221/221、520/520，零错绑，规范及出图检查通过，重复输出原件不变。

## #197 · 导出保护结项（2026-12-18）

固定 d5b9cb8ea 在 Windows 隔离复验。库测试 8,206 过、0 败、118 忽略，定向 21 项包含在全量内。D 盘长临时路径下两项失败，改用 E 盘短路径后原断言全量通过。双 Clippy 新增 0，11 个 Rust 文件格式新增 0，分层 33 对、183 文件无增量。SPPID 270 项、界面 590 项通过。证据见[验收记录](../../evidence/2026-12-18-issue-197/README.md)和[脱敏摘要](../../evidence/2026-12-18-issue-197/acceptance.json)。正式双入口对账由 #181 承接。

## #228 · 严重错误豁免裁定（#200）

- 新旧图严重错误一律整改。保留图内理由、确认人及时间用于审计。警告和提示仍可附理由豁免。命令和控制面拒绝严重错误时给出 WAIVER_ERROR_FORBIDDEN，HTTP 409。同步 MCP 示例和接口摘要。
- 纯基线 94dc34808 接受 DR-009 豁免，历史记录可使错误数变为零。候选合成图 LEGACY 从 E04、旧面板、命令及控制面均无法新增严重错误豁免。带历史记录的 DWG 存盘重开后保留 1 项错误，09 与 S4 标识未生效，单册和整包均未发布。双图同键只登记当前图的警告，撤销重做保留历史。
- 保存与发布均验证，补齐图例标准后可连续发布两个修订版。证据见 issue228_ 测试、pidcheck_waive_after_a_project_check_marks_this_drawing_only 及 #200 共版复验。

## #229 · 材料清单计量依据（#200）

- P-200 合成样本的线段长 1500，纯基线 94dc34808 按毫米折算为 1.50 m，但单册缺说明，整包摘要也没有计量依据。候选无单位按毫米假定，明确 mm、cm、m 的结果分别为 1.50、15.00、1500.00 m，只有无单位组显示假定。
- 逐项回读预览数据、单册及整包。图号、图面长度含义、漏计对象位置及原因一致，明确图面长度不能替代实际管长。正常对象不报漏计。标准材料及管道 CSV 与计算模块输出逐字节一致。单册有说明时 2 件，无说明或单独导出 00 时 1 件，整包 15 件。回执数量和字节数与磁盘一致。
- 说明写入失败、短写均不发布，原交付字节不变。缺位号用例单独验证汇总及写出器，正式导出仍受工程校审约束。证据见 issue229_measurement_notes_survive_single_and_package。

## #200 · 工程校审与清册交付共版验收

- 纯基线 94dc34808 仅加入回归探针，三个反例均失败。修复提交 f03437a1c（#227）、28f7396f8（#228）、e507807ec（#229）。隔离候选取 28f7396f8 加后两笔提交中的源代码及交付规范。逐文件复核内容指纹，测试程序 SHA-256 为 FF527D7DC14612ED4018BDABD4EA9996F5EBA9C1E1FC1CF72D82C92F49865445。
- Windows nightly 1.102.0，离线锁定 883 包，tiny-skia，64 MiB 栈。隔离验收中临时文件、构建、日志和报告使用 D 盘。跨盘拒绝测试按实际临时盘选另一盘作虚拟源，保持原有拒绝与无副作用断言。协同服务显式构建到测试预期的调试输出目录。E03 原有跨图保护保留，批量应用函数按增量检查整理格式。
- 全量库 8,216 过、0 败、119 默认忽略。另选 13 项复验全过，含 4 项默认忽略的性能测试，数量不相加。2,000 对象或结果的中位数为发布检查 69.04 ms、材料清单 73.01 ms、设计规则检查 132.88 ms、面板 1.15 ms。18 组放行矩阵全符，历史豁免不解除阻断，4 组单位回读通过。
- 双 Clippy 完成。按文件、检查项和诊断内容对比，既有栈帧估算的字节数变化单列，不计作新增诊断。开发配置 709→707，测试配置 1,108→1,106。22 个 Rust 文件增量格式均为 new=0。架构报告与基线均为 33 对、183 文件，无新增向上依赖。pid 尚未分层，另核对本次规则模块未引入界面依赖。
- SPPID 270 过，平台 592 过，37 个令牌及双主题同步。Chrome 调试端口未就绪，浏览器用例改由 Edge Chromium 跑通。仅验公开合成图、真实 DWG 文件读写和本地交付，未作客户图、人工签发、独立实窗或外部接收验收。未推送。
- 证据索引为 red.out 与 red.log、accepted.out、accepted-replay.out 与日志、accepted-sha.txt、两组 Clippy JSONL、fmt-accepted、accepted-arch-diff、accepted-sppid 和 accepted-pid-platform。

## #198 · 批量转换一致性（2026-12-18）

Windows 本地分支 `codex/issue-198` 从 `94dc34808` 开始。验收代码 `2037eb548`。详见[脱敏验收索引](../../evidence/2026-12-18-issue-198/acceptance.json)，含测试名称、两轮文件摘要及日志指纹。以下各项在同一候选上验收，定向与界面复测均在全量测试覆盖范围内。

### #224 · 取消和重启

- 基线回放 A 启动、取消、B 启动、A 返回，得到 A 的结果、B 的历史，且运行标记被清除。回归断言失败。
- `556013288` 绑定任务和队列，取消与发布互斥。两种结束顺序及读取、暂存、发布前、发布后四个时点通过。旧任务不能覆盖新任务，已发布文件保留，取消和未执行项逐图列出。验证了同目录重启和原有文件内容。

### #225 · 全量和部分导出

- 基线一好一坏时允许全量并禁止部分，全坏时可启动且一直运行。`0d62e7873` 统一预检、实际选择和回执。全好两图共 6 件；混合错误明确列出排除项；零输入和全坏均不写盘。中途失败保留已完成图纸，并说明失败与未执行项。
- 使用合成阀门图、合成种子和损坏图，亮暗两种主题仅允许部分导出。实测合格图的 Data、Meta、Coverage、PID、PDF 共 5 件，文件名、数量、逐件摘要及历史一致。校验包含 XML 规范、重读和出图，不含原厂应用试开。
- 公开 `page-setups-metric.dxf` 与 `page-setups-metric.dwg` 使用不同主名的隔离副本。两图各 3 件，6 件摘要与回执全部一致，两个源文件摘要未变。

### #226 · 核对内容与输入版本

- 基线单图使用当前文档，批次按路径重读。`2037eb548` 对已编辑图纸冻结核对快照并保留未保存提示。合成图位号编辑后，单图与批量的 Data 均含新位号；未保存时原件字节未变，保存、关闭、重开后仍保留。全部驳回后重开未恢复被驳回对象。
- 验证仅自动升格、人工采纳、预检后再编辑、关闭标签、同长度替换及暂存后源文件换版。失效输入不发布。无预检直接写出遇到未保存修改会提示先保存并重新识别。
- 两轮各自的文件与回执逐件相符。两轮合成 PID 的原始摘要不同，其余文件相同。本次不裁定 #181 跨入口逐字节一致性，不包含客户图、Windows 实窗或原厂环境验收。

### 门禁和复验条件

- `cargo test --offline --locked --lib` 共 8,315 项，8,197 通过、0 失败、118 忽略、0 过滤。定向 19 项连续两轮通过，界面子集 99 项通过。使用 64 MiB 栈、tiny-skia、2 个测试线程，关闭增量编译及 dev/test 优化。
- 同工具链两次 Clippy 均通过。基线按项目默认优化，候选关闭优化。普通与测试配置的定位诊断分别为 729 和 1,129，按文件、规则和对应函数核对新增 0。已有栈警告的估算字节变化单列于索引。11 个 Rust 文件格式增量为 0。分层检查两版均为 33 对、183 文件，新增 0；`pid` 尚未分层。
- `scripts/sppid` 202 项、`scripts/pid-platform` 590 项全部通过，37 个设计令牌一致。基线术语失败按 #217 已有更正单独带入 `cdad59b22`。
- 首轮协作服务缺失、临时盘符与环境变量导致的 15 项失败均重跑通过。协作测试服务使用同版调试构建，清除未配置的种子和原厂运行器变量，使用非系统盘短临时路径后，备份界面及全量回归通过。最终测试的临时文件、构建、缓存及日志均在 D 或 E 盘。

## #193 · 单图双格式基准与工程核对（2026-12-18）

本轮验收范围按 12 月 17 日单图交接说明。原件、对照图、位号、专有资源、逐项表与清单留在授权本机。只公开聚合读数。普通直出与新建收球筒审定分开计量。

- **输入冻结（#212）**　同版原始 DWG 和二进制 DXF 分目录同主名，8 个输入与参照文件前后摘要一致。原图语义核对一致。两个独立项目备份内的 728 个符号、手绘文件和阶段一默认空白模板相互一致。模板还与既存独立摘要及三份模板副本相符，未发现另行签字的项目核准文件。冻结程序、探针、规则、字体、映射和选项。手绘只作事后对照，公开种子限合成样例。
- **先红后绿**　旧候选普通直出 77 条绑定，存在相邻总管错号、重复端口、仪表自环和收球筒漏识。新候选恢复直管归号，去除重复笔画、坡度箭头、联锁框和带成组斜划的控制线误建管段，排除两处法兰间短接误识阀。审定入口显式指定单图收球筒，核对设备表、双位号、十条轮廓和原生新建变体。首轮发现四处短接越过缩放后的筒壁、管线表示编号顺移。修正后四处复测误差均小于 0.00001 mm，普通版全部 402 条 Data 记录逐 UID 保留，审定版只增四条。13 个错误输入均拒绝。
- **生成和回读（#213）**　同一程序两模式各两轮，两种格式各生成 PID、Data、Meta、PDF 和 Coverage，共 40 个文件按回执复核，16 份 XML 独立检查零违规。普通直出每路 65/65，审定每路 66/66 条图形、模型及表示绑定通过。审定版 44 个符号、22 条管段、38 条端点关系。两种格式及跨轮五件成果均逐字节一致，同尺度渲染差 0 像素。绑定数只衡量生成物一致性。
- **工程核对（#214）**　12 个阀的名称、类型和口径均能对应，1 个双端、5 个单端、6 个零端。未把名称当独立 ItemTag。9 个管号、8 个页间连接符，其中 7 个能追溯本图管号。10 个重点管段 6 个符合、4 个挂接不完整。清管三通、四个可辨管嘴和压力表根部阀仍漏识。入口管嘴、入口管号、仪表分类、联锁文字和 7 项信号待核，未猜补设备归属或逻辑端口。手绘 147 条表示仅 127 条可直接核对模型标识，其中 55 条还核到直接图元。其余 20 条归属和连接图形仍需专门核对。
- **结论（#215）**　同一份 89 项原图清单，78 项共同裁决。两路各 57 项符合、9 项错识或不完整、12 项漏识、0 项额外识别、11 项待核。复核工具退出 3。首图基准与差异表已交付，两种格式持平，保留两种原件。先解决端点、管嘴和信号等问题并按本清单复验，再决定扩图。未签发工程交付，受管项目见 #183，SPF 见 #184、#192。
- **自动化**　离线锁定库测试 8235 通过、0 失败、119 忽略。首次协作测试未定位服务，改在隔离构建目录提供同版调试服务。复跑发现空的原厂运行器环境变量被当作已配置，在测试进程移除变量后定向与全量均通过。普通和测试配置 Clippy 对同版未改基线逐条核对均无新增诊断，5 个 Rust 文件无新增格式差异。分层 33 对、183 文件无新增，pid 尚未分层。Python 274 通过。公开 12 对连续两轮，每轮 48 份 XML、188 条绑定、22 个反例，均通过。两轮结果清单一致。

本机证据索引为普通批次 project06、审定批次 reviewed06、独立复核 qc06b、逐项表与一页结论 accept-06b。审定双轮封存摘要前 12 位为 b47a69cd5990。详见 [复跑说明](../../handoff/issue-193/paired-audit.md)。

## #106 / #240 · 首图复核与端点统计（2026-12-18，本地候选）

- **依据**　[首图结项范围](https://github.com/happyrust/pid-cad/issues/193#issuecomment-7837924894)更新了前一节的扩测安排。按已独立验收的功能、格式及版本接续 [#240](https://github.com/happyrust/pid-cad/issues/240)，未过项仅暂停自身和直接依赖。#214、#215 记录的工艺缺陷继续跟踪。
- **先红后绿**　以 `5b3e20081` 为改前对照。批量摘要遇互指同分时随输入次序改配，重复图号也可误配。改为只保留两端各有唯一最佳候选且目标图纸唯一的互指关系。编辑后导出原按管段数乘二统计已接端点，现与直出共用已生成关系分类。最小数据结构下提取源码函数验证，配对 5 项、端点统计 3 项通过。端点几何接近设备外壳不算已接。
- **独立复核**　首图判定保留双方共同分母，新增单路统计、未归项提示和端点分类交叉检查。反例包含一侧待核遮住另一侧错识、审阅表缺项及总数相等但分类错误。原始 SPPID 脚本 274 项通过，增补后 280 项通过。平台脚本 592 项通过，设计令牌 37 个同步。
- **真实留存产物**　重验既有普通、审定两模式各两轮，两种格式共 8 组封存记录。每组 22 条管段共 44 端，38 条 XML 端点关系，审定版另有 5 个自由端、1 个靠壳端。原表仍为 89 项中共同裁决 78 项，逐路 57 符合、9 错识或不完整、12 漏识、11 待核。另 12 条管段 UID 可在端点明细中查回，未列入重点对象裁决，不据此判为多识。没有用本候选重新生成工程图。
- **门禁**　`cargo check --offline --locked --lib --tests` 通过。Clippy 开发配置通过，测试配置因空间不足未完成，本轮未做同版告警逐条基线对比。两个 Rust 文件新增格式偏差 0，架构对比维持 33 对、183 文件，`src/pid` 尚未分层。非系统盘余量不足，完整 Rust 库测试未执行。补丁待同版回归，未做正式工程签发、受管项目或 SPF 验收。

## #106 / #240 · 管路归属、阀门端点与升格重导（2026-12-18，本地候选）

- **范围**　基于 `73af4a275` 且含本地修改。已命名的管线、管路分别使用独立的不可见记录，管件按管段和连接点双向引用确定所在线路。没有唯一线号、同距竞争、重复占用或普通阀两侧线号冲突时不借用首条管路。沿直管移动双端阀门时只调整可核实的相邻两端。重编号同步更新引用，检索和元件复核排除内部记录。
- **先红后绿**　早期候选在同距双阀上产生两个错误连接点，重开后的覆盖报告缺少页间连接符。复现后改为按已存双向关系与端序重导。合成回归覆盖反向画管、重复升格、双格式保存重开、单边引用、删除、移动、检索、重编号和散线端面反例。首次全库运行另有 12 项因协同程序位置不符而失败，改用本轮同版调试服务后复核。
- **首图独立复跑**　只用与 #193 冻结摘要一致的 DWG、DXF 副本。初次两路重复升格及保存重开一致，但管件绑定为零。对类型已识别的散线阀门增加相对端面、轴向和唯一宿主核对后，两路均有 9 条管线、9 条管路、31 条管段记录、18 个管件记录、8 个页间连接符。5 个阀门共 6 个连接端（1 个双端、4 个单端），XML 重导保留 6 个管件连接点，全部管段共 47 条端点关系、15 个自由端。另用 ezdxf 独立读回上述 5 个阀门（3 个球阀、2 个截止阀）的管路和管线归属，原件摘要不变。
- **验收边界**　此处为升格、保存、重开和 Data XML 关系核验。原始直出按合并后的管段计数，不能用 47 与 #193 的 38 直接计算提升。散线几何恢复是候选关系，仍需工艺人员逐项核定。其余无证端点、设备管口、仪表信号及原版 SPPID / SPF 验收仍待核。本轮未签发、切库或推送。
- **回归**　最终候选全库 8249 通过、0 失败、121 忽略。另跑 14 项定向和首图双格式测试，端点分类及数量一致。双 Clippy 命令通过，保留已有警告，未重建同版逐条基线。SPPID 脚本 280 项、平台 592 项通过，37 项设计令牌同步。Rust 增量格式偏差 0。架构检查未新增向上依赖，src/pid 尚未分层。

## #241–#248 · 连接、分支与大图失败保护（2026-12-19）

本地 `fix/pid-export-geometry`，基于 `73af4a275` 加未提交改动。18 个源码、校验脚本及规则文件的清单摘要前 12 位为 `a0a4fcc775f1`，调试转换器为 `b1c9c567fad9`。复用并行工作的信号复核和容量检查，未合入整套分幅、图签解析或桌面界面改动。详见[整改计划](09-phase1-connection-and-sheet-recovery.md)。

### #241–#245 首图

- **先红后绿**　错挂远处设备、同距阀门错接、重复线段生成三通、仅靠文件名配对四组反例先失败。随后复现无图签文件与受控图号重名会挤掉有效候选。过度限制对端导航时，4 项跳转、规格和追踪回归失败。现保留唯一互指的查看入口，另计受控图号且同管号的唯一候选。方向未核实不计入已核连通。纠正空运行器配置的误报。最终定向 27 通过、3 忽略，首图双格式升格另跑 1 项通过。
- **普通与显式审定**　使用 #193 同摘要的原图副本、6 个字体、空白模板、符号及映射。每模式 DWG、DXF 各两轮，共 40 件。模式内五件逐字节一致，渲染差 0 像素。普通逐路 65/65、审定 66/66 图形、模型与表示绑定。各 22 条管段，17 条双端、4 条单端、1 条零端，共 38 条端点关系。8 个页间符号中 7 个有管号。普通和审定重复运行清单摘要前 12 位分别为 `5dd7f22a9afa`、`ef8b2662b38b`。
- **原图清单**　校验原审阅批次封存摘要及原裁决归属后，与本轮审定输出逐路比对。406 条记录及管段、管件、设备行相同。原 89 项中 69 项有 UID 且记录相同，20 项无原 UID，另有 12 条管段未列入原重点对象裁决。历史 57 符合、9 错识或不完整、12 漏识、11 待核，未将旧裁决移签为本次验收。12 个阀门仍有 1 个双端、5 个单端、6 个零端，另 1 个双端管件分列。4 处管嘴及入口疑点、清管三通和根部阀未解决。两路均未生成独立管口或正式信号，7 项信号仍需自控人员逐项核实端口、方向和回路。
- **升格重导**　重复升格、保存重开、双向引用和 Data XML 核对通过。两路均为 9 条管线、9 条管路、31 条管段、18 个管件、8 个页间符号。原重导将 4.5 mm 范围内的 35 个端点并成分支，加上 12 个明确引用共 47 条。只收三条不同方向的分支后曾降到 18 条。独立解析保存后的 DXF，发现三处约 2.63 mm 短支管的远端也被并入同一交点。回到直出的 1.8 mm 容差后恢复 3 处分支的 9 条关系，最终 27 条（6 个管件端、6 个页间端、5 个网络分支点的 15 个端），另 35 个自由端。该样本中 4 个非三路端和 9 个重复方向端被排除，另 7 个端已不在扩大的邻域内。网络分支不作为清管三通实物依据，仍须工艺核定。

### #240、#246–#248 全图集

- **图例与邻图**　用 #240 留存的原始、分幅 DWG 和派生 DXF、同摘要种子、项目符号及仓库字体。异常图例的 9 字序列在原始和分幅 DWG 各唯一命中，派生文本与两路出图错误一致。缺 4 字，其中 3 个为私用区码位。两路失败均无残件，各与相邻工艺图混跑后仅该图例失败，邻图五件逐字节等于单跑。保留原文，待设计方核准文字或字体映射。复核工具见 [trace_legend_plot.py](../../../scripts/sppid/trace_legend_plot.py)。
- **编号容量**　差一个编号时旧入口曾在失败前改写种子。现按图形段与属性段、段首、已用编号、首选编号、符号文档和新增站点预检。失败保持种子字节，复用站点后恰好够用，重试并回读索引通过。整图首次 500 秒超时。最终调试版耗时 791.48 秒后明确拒绝，图形需要 10,520，属性需要 10,107，当前图形段从 516 起可用 7,676。输出目录 0 件。另在已有五件文件的目录复测，入口拒绝覆盖，五件摘要未变。该读数只适用于本次种子，整图未成功导出，仍需前移多图幅识别。
- **改名对照**　从 93 幅工艺候选中排除两组重号的 4 幅。其余 89 幅按样本代号和清单图号分别跑批，输入逐幅校验摘要。每批 89 幅成功、445 件、178 份 XML 严格检查零违规、21,216 条绑定通过。10 幅无页间符号的报告省略了该字段，核对工具按空列表处理后逐幅比较一致。821 个页间端中 676 个有去向，145 个缺去向。程序只识得 1 幅本图图号，两个批次均无配对。另以图框清单作离线对照，两批各 194 个互指端，2 对同管号唯一候选均缺完整的双方版次证据，未核流向。该对照不可当作程序自动识别结果。后续与 #250 核对受控图号来源。

### 同版自动化

- 两次离线锁定库测试各 8,260 通过、0 失败、121 忽略。早期运行因 Cargo 目录层级找不到协同服务，改在测试程序查找的非系统盘目录提供同版调试服务，14 项协同回归通过。开发、测试配置 Clippy 退出均为 0，分别 707 和 1,107 条警告，未重建同版未改基线，未认定零新增告警。
- 11 个 Rust 文件增量格式偏差 0。分层报告 33 对、183 文件，`pid` 仍未分层。SPPID 脚本 291 通过。公开 12 对、48 份 XML、188 条绑定、22 个反例通过。未做工程签发、受管项目重开、SPF 接收或桌面发布。

## #250、#248、#247 · 分幅与图签接入（2026-12-19）

基于本地 `73af4a275` 及未提交改动。复用 #250 的 `6f22426fa` 和并行工作树的队列、回放及导出校验，保留当前分支的导航与受控配对分离。转换器摘要前 12 位为 `278c5a7725ad`。桌面端采用无窗口 iced 控件回放，未做 Windows 实窗、原版 SPPID 或 SPF 验收。回放修订期间工作区另有收球筒相关并行修改，CLI 与后续测试程序分开记录，未据此认定为同一发布版本。

- **图号与版次**　原候选在两批 89 幅里各识得 1 幅图号。先查文档已登记图号，传统 CAD 再核对图框标题区内的复合图号，分开提取版次。原生标签继续按归属核定。两批各正确 89/89，37 幅有版次，其余保留空值。每批 445 件、178 份 XML 零违规、21,216 条绑定通过。相同输入按代号和图号命名时，逐幅图号、版次、去向、管号和候选对相同。821 个页间端中 194 个双向引用，2 对同管号唯一候选。方向和双方版次未核，已核连通 0。
- **整图拦截**　F04 未分幅直出时，先识得 61 个图框，约 1.70 秒后提示分幅，目录无残件。已有五件文件的目录仍拒绝覆盖。上次 791.48 秒是运行到容量校验后的读数，两个耗时对应不同的拒绝位置。普通、显式审定首图两路各跑两轮，记录和管段关系保持一致，渲染差 0 像素。
- **分幅范围**　4 个输入共 104 幅，CLI 和桌面清单逐幅核对原坐标、实体、跨界、共用及图签字段。筛选工艺图后 93 幅，排除 11 幅。93 个分幅输入逐文件摘要一致。CLI 使用项目符号资源导出 465 件，186 份 XML 严格检查通过，21,986 条绑定回读一致，93 幅图号正确，41 幅有版次。该项是转换测试，未通过桌面位号预检的图幅不列入交付。
- **桌面预检与对账**　原回放把部分导出误按 93 幅全量断言。预检实际拦截了 34 幅位号重号图，余下 59 幅导出 295 件。现按可导出数与排除数对账，并逐幅核对每件文件是否应当存在。初次 CLI 指定项目符号资源，桌面沿用默认配置，只有 XML 相同。保持两端默认资源且限定同一批 59 幅后，295 件逐字节一致，两端各 118 份 XML 严格校验零违规。34 幅需逐项核实，未放开重号限制。
- **门禁**　D 盘复跑锁定离线库测试 8,274 通过、122 忽略，定向 23 通过、2 忽略，真实分幅回放另跑 1 项通过。两种 Clippy 均退出 0，分别 707 和 1,107 条告警，未逐条重建未改基准。增量格式无新增差异。分层 33 对、183 文件。SPPID 脚本 291 通过，设计令牌 37 项同步。平台脚本 584 通过、8 项浏览器启动失败。未关单或推送。

复跑时使用独立的非系统盘新目录，先设置临时路径、工作目录、输出目录和资源。以 `pid_convert <原图目录> --split-sheets --process-only --sheet-workspace <新目录> --out <输出目录> --seed-pid <种子> --sym-dir <项目符号目录> --class-map assets/pid-class-map.json --verify-plot --summary-json <回执>` 复核项目符号批次。桌面回放使用 `s01_replay_frame_batch --ignored --nocapture`，配置 `OCS_FRAME_SOURCE`、`OCS_REPLAY_SEED` 和 `OCS_REPLAY_DIR`。按实际通过名单另跑默认配置 CLI 进行字节对账。

## #241–#245 · 首图逐端核对与设备管口几何证据（2026-12-19）

- **受检版本**　`73af4a275` 加本地未提交改动。受检代码、测试、配置与映射等 1,585 个文件清单摘要前 12 位 `18d9628f3cd3`，转换器 `a116789880ff`，核对工具 `b7d77e753426`。构建前后及两种模式复核时受检清单一致。并行分幅代码按此快照计入。未推送或发布。
- **复现与回归**　信号分接漏计、非法宿主及合法第二端误报先有 8 项失败。阀门清单、三路分支、口径和端口与管段单位混用分别再现 2、1、17 和 1 项失败。补齐图形、端序、管线及公称口径核对，缺单位或未列规格保留待核。信号分接不充当起止端，零输出仍不通过工程验收。
- **首图**　原图、模板、字体、符号、映射及只读参照与前轮摘要一致。普通及显式审定分别跑 DWG、DXF 两轮，重复清单摘要前 12 位 `24c92ea88ac4`、`887af3db8838`。共 40 件，各模式内五件逐字节一致，同尺度像素差 0。普通 402 条记录和 65/65 绑定，审定 406 条和 66/66 绑定。与前轮同模式比较，PID、Data、Meta、PDF 逐字节一致。Coverage 两模式均新增本图号，审定另有管口候选。单图图号不能代替 #248 图集配对复验。
- **#242**　12 只球阀和截止阀共 7 个记录端，另有 17 端没有关系记录。6 端公称口径相符。唯一双端球阀的管段分别归属两条管线，两端口与各自管段均相符，但 4 英寸阀门仅与 DN100 侧相符，DN150 侧待核。未以该结果改写阀门归属。升格、重复升格、保存、冷开及重导的两路各为 9 条管线、9 条管路、31 条管段、6 个已接管件端、5 个三路分支点、27 条端点关系、35 个自由端。
- **原图定位**　用原始 DXF 独立回查并对照两模式、两格式、两轮 PID 的符号插入点和管段端序。上侧短管在主管中部相交，记录 DN150。下侧管段与第一处双法兰候选同点，记录 DN100。两段的原图长度与 PID 回读相差均小于 0.02 mm。上下指图面位置，未推断流向。下一步由工艺复核主管与支管的管号分界、变径位置和下侧法兰的设备归属。
- **#243**　显式审定的水平筒体上壁 3 处、下壁 1 处。每处均有外向短接、两条居中等宽法兰和唯一外接线。独立 DXF 解析按两路各两轮原图句柄回查 16 个不同图元，外接线为 3 条直线和 1 条轻量多段线。入口另核。正式独立管口仍为 0。未以候选推断宿主或生成模型关系。
- **#244、#245**　直出每路 22 条管段、38 条端点关系，6 个由不同管段组成的三路网络候选，实物三通与根部阀待核。手绘参照 7 条信号各有两端，其中两条分别有 4 和 2 个分接。方向字段全部为空。平台正式信号为 0，未借用参照填写方向或回路。
- **同版检查**　Rust 全库 8,274 通过，0 失败，122 忽略。定向 22 通过、1 忽略，真实升格另跑 1 项通过。开发及测试配置 Clippy 退出 0，707 和 1,107 条警告。已消除本次新文件测试循环告警，未以异版基线签署零新增。4 个本轮 Rust 文件新增格式偏差 0。架构报告 33 对、183 文件，`pid` 尚未分层。SPPID 脚本 324 通过。公开 12 对、48 份 XML、188 条绑定和 22 个反例通过。原版受管项目重开和 SPF 接收未测，首图工程验收仍开放。

## #106、#230、#257、#258 · 长期验收首轮（2026-12-19）

[长期计划](10-phase1-acceptance.md)已回填 [#106](https://github.com/happyrust/pid-cad/issues/106#issuecomment-7862776635)。基于本地 `73af4a275` 及未提交改动，受检 6 个相关文件清单摘要前 12 位 `daf4b0304d2b`。该摘要只覆盖本轮取证和浏览器相关文件。测试程序摘要前 12 位 `a04d7c7fcbea`。本轮未重建统一桌面发布包。

- **[#258 浏览器回归](https://github.com/happyrust/pid-cad/issues/258#issuecomment-7862945606)已关闭**　系统浏览器未能建立调试端点。通过进程级 `CHROME_PATH` 指向本机现有 Chrome Headless Shell，程序摘要前 12 位 `28016df6864d`。独立两轮各 10 个浏览器用例和 592 个平台用例通过，另一次完整平台复验 592 通过，JUnit 无跳过、失败或错误。37 个设计令牌同步。产品 Windows 实窗仍归 #253。
- **[#257 位号重号](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7862944503)仍开放**　按原分幅清单与桌面预检逐幅对照，93 幅中 34 幅有冲突，145 组共 306 个命中，超出首个对象共 161 次。112 组对象及标注来源分开，26 组共用标注，7 组未记录标注句柄。独立核对已校验摘要的派生 DXF，145 组有记录的句柄均能定位。共用标注的 26 组均对应两个不同圆图元，26 组同心，26 组等半径，26 组同图层。同心、同图层或共用文字均不能单独决定对象身份。保持原有拦截，先复核这 26 组及 7 组缺证，再核其他对象。
- **自动化**　库测试 8,274 通过、0 失败、123 忽略，含新增的真实图集专用测试，已显式另跑。开发和测试配置 Clippy 均退出 0，分别 707、1,107 条告警。两个本轮 Rust 文件新增格式差异 0，分层报告 33 对、183 文件，未签署全仓同版零增量。SPPID 脚本 341 通过。原始失败、坏证据拒绝、源文件变化、计数失配和旧输出保护分别记录。
- **复跑**　使用 PowerShell 7，在已核验的非系统盘隔离进程中执行 `pwsh -NoProfile -File scripts/verify-phase1-tags.ps1 -TestExe <库测试程序绝对路径> -Manifest <分幅清单> -Recognized <桌面识别清单> -OutputRoot <全新目录>`。两轮实测摘要相同，输出退出码 3 表示需复核，2 表示证据无效或执行失败，0 仅表示未发现重号。复用既有输出目录返回 2，原成果保留。
- **分工**　图集管路冲突由 #264 支撑 #251，10 幅跨格式差异由 #265 支撑 #252，信号逐项取证由 #266 支撑 #245。各方仅合入有同版证据的判定，不代签工程结果。

## 2026-12-19　首图独立 PID 与回读复验（#241、#254、#255、#256）

本轮在 ad1848b14 合入分幅、跨页候选和容量预检。96b2acaa3 补入原厂关系核查脚本与合成反例。两者生产 Rust 源码一致。首图基准 #193 保持关闭。首图工程签收、全图集和外部接收分别由 #241、#240 与 #183、#184、#192 跟踪。

### 复现与改动

- 独立打开旧文件时原生位号和标签关联均为零。补齐图形身份和标签依赖后，第一版暴露图纸记录索引遗漏。修正表内父子归属后再通过严格索引检查。错放其他图的同名 XML 时发生同号图元错绑，现按图纸、表示与对象标识检查，冲突回到图内记录。专门覆盖错模型、重复行和截断流。
- 切断阀分行标注曾额外生成整段长位号。现只采纳唯一可见的本地文字对。按圆圈范围排版，保留设备表。普通、审定、两种升格编辑重导分别核对 DWG 与 DXF，八个视区逐像素一致。手绘图仍有布局、颜色、线宽和填充差异。
- 编辑一只阀门曾改写其他标注。修正后仅变更目标文字一处。通过重复升格、保存 CAD、冷启动后读回并重导检查。普通路径保持设备未审定，审定路径重新核实筒壁和法兰。法兰单独检查唯一外管，允许直线和非闭合直双顶点多段线。入口仍待工艺确认。
- RX590 GME 默认选择经探测可用的 Vulkan，显式选择仍生效。默认及显式 Vulkan 实窗可见，强制 DX12 对照仍为空白。共九组实窗，含单图、双图、切换、缩放、选中、错版与重开。未据此推广至其他显卡。

### 两种输入各两轮

| 流程 | 图形、模型及表示匹配 | 管线 | 管段 | 管口归属 | 端点关系 | 12 阀有记录侧数 |
|---|---:|---:|---:|---:|---:|---:|
| 普通直出 | 75/75 | 9 | 30 | 0 | 51 | 16/24 |
| 显式审定直出 | 80/80 | 9 | 30 | 4 | 55 | 16/24 |
| 普通升格编辑 | 80/80 | 9 | 35 | 0 | 28 | 7/24 |
| 审定升格编辑 | 85/85 | 9 | 35 | 4 | 32 | 7/24 |

每种流程两格式的 PID、Data XML、Meta XML、Coverage、出图 PDF 字节一致。审定版独立文件有 50 个符号，32 个有位号，40 个有标签关联。8 个无位号跨页对象的类别仍需配套 XML。手绘参考显示 60 个符号。原图 89 项逐项复核为 63 符合、11 冲突或不完整、2 漏识、13 待核。每路另列 20 个未归项候选。#242、#264 跟踪阀端、反画及管号口径冲突，#243、#244 跟踪入口、支路与材料归属，#245、#266 跟踪 7 条控制信号。

### 原厂资料与可复现性

本机 PIDREF-01 按 P1 核实手绘样本，S1 项目符号 728 份相同。读取 T1、T2、R1、R2、R3、S2、U1、U3，D2 仅作显示参考。以 04.02 组件定义，按 Realizes、Implies 和关系端序检查手绘版及八份输出，现存关系的接口、引用及上限检查通过。定义 04.02.10.02，图纸 04.02.17.01。手绘有 56 条工艺分接、7 条信号及 6 个信号分接，当前输出三项均为零。逻辑端口、流向和回路缺独立证据，禁止借手绘答案填入。参考资料与详细结果只留本机。复核方法见 docs/handoff/issue-193/paired-audit.md。控制台示例 pid_author_replay 使用独立输出目录与显式输入位号。

### 同版门禁与回退

- 离线锁定 Rust 库测试 8,284 通过，123 忽略。另单独启用真实 DWG、DXF 归属复验 1 项通过。定向 354 通过，12 忽略。并发构建曾耗尽内存，改为单测试线程后全量通过。
- Clippy 开发与测试配置均退出 0。项目警告各 707 与 1,107，数量与基线相同。按位置和类别复核，原有三处协作测试的栈空间估计字节发生变化。格式检查相对 73af4a275 无新增块。架构检查 33 对、183 文件，未新增逆向依赖，原有未分层 pid 保留。
- SPPID 脚本 351 通过。平台脚本使用独立 Headless Chromium，592 通过。37 个令牌校验通过。公开合成样例两轮各 12 对与 22 个负向检查通过。
- 回退保留合并前的集成提交与原桌面归档。仅撤回本轮受影响提交，保留并行提交。桌面回退仍使用 scripts/build-autopid.ps1 与唯一发布目录。通过项交 #240 按项扩测，不改变集成分支以外的基线。

## 2026-12-19 · [#265 跨格式差异复现](https://github.com/happyrust/pid-cad/issues/265) · 会话 B

- [逐幅首差与重放说明](../../evidence/2026-12-19-issue-265/README.md)和[脱敏结果](../../evidence/2026-12-19-issue-265/results.json)。从 #249 的 104 幅清单选出十幅差异、一幅相同对照、三幅跳过和一幅出图失败。历史程序及原始四轮目录未恢复，以独立冻结的普通模式程序、模板、字体、符号和映射复现。默认和项目配置各跑 DWG、同源派生 DXF 两轮。
- matrix04 共 120 次，8 次为单幅缺字的预期失败，零残件。112 次生成 560 件，其中十幅及对照 440 件，另 120 件诊断输出有跳过。224 份 XML 严格校验通过。四批独立目录的对应文件相同，两次独立核验的明细和脱敏结果各自逐字节一致。核验均返回 1，保留原始差异、跳过和失败。
- 每种配置按一轮统计。十幅 PID 仅根 Sheet6 不同，34 条记录、51 个双精度字段，52 字节全部定位。单侧 2,456 条绑定一致，变化记录均无 XML 表示绑定。两幅 PDF 的文字矩阵不同，同尺度像素差 0。Coverage 各一幅仅 PDF 长度字段有差，配置改变时落在不同样本。三幅各跳过 5 项，缺字图例跟 #246。已[交 #252 复现和生产复验](https://github.com/happyrust/pid-cad/issues/252#issuecomment-7864336160)，图集、实窗及外部接收另验。
- 先封存原图证据再核对 PIDREF-01。D1 种子和 S1 的 728 个符号与原生资料一致，D2 样式、配置和手册只作对照，P1 的 6 份跨来源异版单列。未用对照件反填或改写输出。
- 缺专项模块时测试收集失败。最终专项 24 项通过，包含在 scripts/sppid 320 项通过中。10 个真实副本反例均被拦截。初次 Rust 库测试 8,231 通过、17 失败、120 忽略。为隔离工作树提供同版调试服务后，协作 12 项通过。原基线 4ef2ce38f 单跑 5 个跨页断言仍失败，快进至图集工作线已有的 #248 修复 75f82393a。构建曾耗尽内存，单任务重试后离线库测试 8,248 通过、0 失败、120 忽略。两组 Clippy 均通过，主库 707 / 1,107 条警告，与原基线对照无新增。增量格式无新增，Python 格式及静态检查通过。分层报告和 diff 均为 33 对、183 个文件，pid 尚未分层。
- 验收命令为 `cargo test --offline --locked --lib -j 1`、`cargo clippy --offline --locked --lib` 及同命令加 `--profile test`、`scripts/fmt-newhunks.ps1`、`python scripts/arch_check.py report` 与 `diff`、`python -B -m pytest -q scripts/sppid -ra`。#265 仅增加独立核对工具、测试与证据，未改生产源码。

## #184 · 2026-12-19 · SPF 历史发布对账与业主候选

基于平台 4f8ade8ef 的历史基准，配套依赖本地提交 124dbb141525c8d80370389c68cd592e84aa3144。候选名 spf-owner-v1，默认关闭。正式远程依赖保持原锁定值。复跑条件、受控发布日志与授权限制见[双仓操作说明](../../handoff/issue-184/owner-candidate.md)。

- 先红后绿。缺少候选写出及双文件核对时新增用例失败。仅复制 XML、自报受控的运行器一度通过预检，现因缺独立证据返回未验证。错 Map、错组件、错厂、错配置名、重复映射共七个负例均未产生输出，六张单图与整包对应的两份 XML 原始字节一致。
- 原目录 94 对中 R024 的 Data 无法解析。93 对可比，91 对 PID 哈希在备份中匹配。按唯一管线名对齐仅作诊断，差异 2168 → 1115，诊断零差异图 15 → 51。原件保持不变。
- 同批完整 Data 替补 R024 后 94 对可比、92 对 PID 匹配。另两份仅供诊断。严格 UID 下 Data 差异 20393 → 20138，按名诊断 2169 → 1115，零差异图 15 → 52。分类数一致 73 → 88。逐图诊断 66 张改善、28 张不变。Data 严格格式 94/94，Meta 每张仍有两个无效 UID，双文件字节及内容全等均为 0/94。没有启用差异豁免。
- 仅业主候选。停止输出 3 条无效注释关联、102 条无操作流体代码的管线和 142 条相应挂接，保留 390 条注释关联及 5395 条有效管线挂接。799 处工程扩展按历史行为省略流体属性，原值留在本地覆盖报告，1 组混合来源仍待确认。纠正 8 处整数 MPa。验证了 188 份文件的 BOM、CRLF 及末尾换行。
- #190 安装版静态证据。58/58 分级链、77 条不同父子边、114/114 个实图枚举 UID 和 58 个全局关系端点组合可核验。单一组件缺一项端点，保留全局 Schema 及实图正例。112 个映射目标未解析。21 个仅有仪表分类的条目不补造下级类型。现场生效配置尚未确认。
- 双仓本地命令实跑。94 张写出、0 失败。平台命令和 CLI、平台两次独立运行、默认路径和修复前基准，各 188/188 份 XML 原始字节一致。12 张存量 DXF 各跑两版，24/24 XML 原始字节相同，严格格式零违规。未运行桌面原版 SPPID、未连接现场或送测。
- 门禁。Python scripts/sppid 325 过。依赖库、CLI 及五个发布集成测试目标合计 1742 过。平台常规与双仓候选分别 8239 过、0 败、120 忽略，受控本地平台命令实图用例另 1 过。双 Clippy 退出 0，仍报告 707 / 1107 警告，未发现本次修改的入口文件诊断。增量格式三个文件均 new=0。架构上行依赖保持 33 对、183 文件，既有 pid 未分层。首轮协作测试因调试服务查找路径失败，补同版程序后复测；并行运行遇栈及内存异常，降低并发后复跑通过。
- 剩余 42 张按名诊断有差异，包括 374 处缺名、信号端口、设备接口和图形表示。保留 R080 的三处流体值冲突及 R085 设备关系问题。#188、#189–192 仍需同版受管项目、业主原版真实发布和外部回执。当前结果不授予送测或关单权限。

## #233 · 图例映射功能验收（2026-12-19）

- **#234 来源**　保留图块、散圆、组合图元与未命中项。双格式各 49 个来源，1 个忽略。同组 12 处拆分为 11 + 1，跨图同句柄隔离。
- **#235 候选**　真实图 4 个变送器初次误荐指示器，修正后两格式均 4/4。可判定用途的 12 处中 8 个球阀缺件，独立组绑定率 4/12。非忽略来源本轮绑定 4/48，不能据此推算全图精度。
- **#236 页面**　亮暗控件、预览与草稿回放通过。Windows 发布版分别打开合成图和原始双格式，核对界面往返与正常退出。实窗鼠标消息未触发预览，按钮另用 iced 事件验证。
- **#237 应用**　核对快照、撤销、例外保护、只读、过期输入和预检阻断通过。真实双路均从单图和批次模型回查 4 处绑定，冲突未清时预检阻断。
- **#238 保存**　重开后直接导出丢失忽略项的用例先失败，补齐预检恢复后通过。损坏映射、并行写入、空库、3 处缺件补齐、项目隔离通过。
- **#239 综合**　发布提交 `d66741a40`，测试提交 `430911348`。Rust 库 8,254 通过、0 失败、122 忽略，两项私有测试各跑两轮通过。界面 117 通过、3 忽略。Clippy 两配置退出 0，警告 707 / 1,107。15 文件无新增格式差异，分层 33 对 / 183 文件无增量，pid 尚未单列分层。Python 868 通过，37 令牌同步。两种格式各两轮独立诊断五件一致，正常预检仍阻断工程交付。详见[图例映射验收报告](../../evidence/2026-12-19-issue-233/README.md)。

### #233 集成回归

合入最新分幅、对象归属与发布依赖后，原图与对应 DXF 各得到 51 个来源，其中 6 个待确认、5 个冲突、39 个待补库、1 个已忽略。4 个独立核对的变送器候选均正确。两次诊断输出按格式、轮次交叉比对，五份文件逐一相同。原生目录仅用于核对元件身份，未用于生成候选或判断工程连通。未解决的冲突仍阻断工程交付。

本轮以 `a3cb627bb` 为集成基线。离线锁定库测试 8,301 通过、125 忽略，界面子集 118 通过、4 忽略。双格式专用测试 2 项各复跑两轮通过。两种 Clippy 配置均成功，15 个 Rust 文件无新增格式块，架构上行依赖保持 33 对、183 文件。使用锁定的配套依赖，Python 1,040 通过，37 个令牌一致。

## #257 · 借用仪表气泡位号的来源复验（2026-12-19）

- **范围**　[9d5511421](https://github.com/happyrust/pid-cad/commit/9d5511421c1918f06f380084c921b9eb09cb4eaa) 是本轮推送的集成基线。以下为其后本地改动的复验，测试程序摘要前 12 位为 7ab8b6e07c67。详见 [#257 回执](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7864199427)。
- **来源**　旧清单有 7 组在线仪表缺少直接文字句柄。现在在实际配对时另记被借用的气泡和文字，不把这些图元转交给借用对象。93 幅连续两轮清单摘要一致。核对 4 幅派生 DXF 后，14 个对象均能追溯。6 组的两个气泡各有独立标注，1 组的两个同心圆共用 4 个文字图元，仍需核实重描及归属。
- **保护**　去除新增的借用来源字段后原清单逐项一致，编辑归属和 34 幅阻断名单不变。145 组、306 个命中、161 次超额。核查器退出 3，未自动合并或放行。26 组共用标注的圆和其余独立来源仍待逐项核实。
- **回归**　新增 7 项反例先失败，修复后专项 24 项及 SPPID 348 项通过。库测试 8,274 通过、123 忽略，真实清单另跑两轮。双 Clippy 退出 0，保留 707 和 1,107 条警告。5 个 Rust 文件新增格式差异 0，架构 33 对、183 文件。本次未复验 Windows 实窗或外部接收。

## #257 · 同位仪表圆与共用文字复验（2026-12-19）

- **范围**　沿用本机 4 份输入和 104 幅清单，比较 93 幅工艺图。基于此前 9d5511421 加本地改动生成的调试候选，之后并行提交 2a411ce51 仅改任务说明。下列读数只覆盖该候选。[GitHub 跟踪](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7868095868)。
- **反例与修复**　内置规则下，一对物理文字与两个完全重合的普通圆曾被识别为两个仪表。仅在圆的逻辑记录除句柄外一致、同宿主同层、共用唯一两行文字且无分组或独立属性时视为重描。两个圆和两条标注句柄均保留。独立文字、三圆、分组、扩展属性、不同高度或不同绘图属性均保留冲突。5 项专项通过。
- **实图**　两轮清单一致，4 幅消除 19 组误重复，组数从 145 降到 126，命中从 306 降到 268，超额从 161 降到 142。未新增冲突，余下 126 组逐项未变。派生 DXF 交叉核验显示，余下 7 组共标中 6 组文字重描、1 组标注跨层。另有 6 组借用独立标注、1 组共用气泡文字。112 组对象及标签来源分开，含 49 组仪表、32 组控制功能及 31 组管件，唯一性范围待核。
- **交付保护**　默认资源下，桌面无窗口控件回放由 59 幅通过变为 60 幅，33 幅被拦截且零残件。CLI 在同样的 60 幅上导出 300 件，逐件与桌面字节相同，原 295 件无变化。两端各 120 份 XML 严格校验零违规。CLI 回读 11,110 条绑定，新增图幅 91 条。指定项目资源、实窗和外部接收不沿用该结论。
- **门禁**　补跑上次中断的同一库测试程序，8,279 通过、123 忽略。两种 Clippy 通过，分别 707 和 1,107 条警告。SPPID 348 通过、平台 592 通过。架构 33 对、183 文件，令牌 37 项同步。测试后仅调整模块声明顺序，3 个本次 Rust 文件新增格式差异 0。
- **取证与后续**　原图判断固定后只读核对 PIDREF-01 的 T1、T2、U1。仪表生成用 MeasuredVariableCode，校验用 InstrumentType，均含 TagSequenceNo，生效范围须核现场设置。未以字段或同名推断身份。下一步与 #264 的未改号样本对照，拆分自动同步与主动改号对非目标文字的影响，继续 #250 的同候选指定资源复验。#257 保持开放。

## #257 · 未改号与单项改号的图面保护（2026-12-19）

- 基于 2a411ce51 加本地修改构建，测试程序摘要前 12 位为 66abe1b52ef7。先复现 3 项失败，限制同步范围并核对全部对象对文字的归属后，定向 23 项通过，2 项默认忽略。
- 用 `OCS_TAG_SYNC_CASES` 指向受控输入清单，执行 `cargo test --offline --locked --lib real_tag_sync_controls -- --ignored --nocapture --test-threads=1`。两幅分幅 DWG 及其派生 DXF 各两轮。检查升格前后的完整 TEXT 与 MTEXT、申请修改的对象及目标文字句柄、输入前后摘要、错误码与保存目录。
- 旧回执未改号变动 26 或 8 处，单改号 27 或 9 处。本次未改号 0，单改号仅目标 1，其他 0，重复同步 0。原重号继续拒绝写盘，零残件。此项不签署管路重导、工程身份或交付。[#257 回执](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7868808675) · [#264 对照](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7868810015)

## #257 · 同一候选的图面文字、重复升格和双入口复验（2026-12-19）

[本轮回执](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7869951785) · [两图控制](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7868810015) · [验收计划](10-phase1-acceptance.md)

- **版本**　2a411ce51 加本地修改，源码与资源清单摘要前 16 位 4506f888a059d2d7，测试程序 7926e9c6e1d3、转换器 711eaae6f319。冻结 2,595 个源码及检查输入，另核对 4 份原图、93 幅分图、1 份种子、728 份符号、10 份字体目录文件、分幅及控制清单、浏览器。构建前后和复测结束时清单一致。此版与 #250 独立分支 59 幅的结果分列。
- **反例**　原来的整图同步会改动未编辑标注，另复现共享文字改号后允许保存、双行同时被重写及 MTEXT 下划线丢失。现在以实际改号对象为范围，检查全图文字归属和原值，成对核对后再写。保留未改行及支持的格式，既有重号优先阻断。无法安全更新时报告 `TAG_TEXT_UNRESOLVED`。直接重导只在隔离快照内尝试可核实的改号，仍有冲突即拒绝。
- **重复升格**　旧测试程序 efcd77356da3 两种格式各有 4 幅在第二次升格时多出 19 个对象，1 幅误从通过转为阻断。首次升格写入的作者记录影响了同位圆比较。仅在原归属包含完全相同的两圆及两行文字、去除对应作者记录后图元仍一致时沿用。分组、独立身份、不同图层及多套文字保持分开。
- **原图检查**　两幅重点图双格式各两轮，未改号 0、仅目标 1、非目标 0、再同步 0。保留重号拒绝，落盘 0 件。93 幅 DWG 及其派生 DXF 各两轮，每路 32,413 处文字保持原文，重复升格新增对象 0，逐幅冲突一致。各 89 幅另验证单行改号仅影响目标，余 4 幅无适用单行目标，仅计入保留原文与重复升格检查。
- **运行方法**　用非系统盘的 `OCS_TAG_INPUTS`、`OCS_TAG_AUDIT` 指定冻结图集及新回执，单独执行 `real_tag_sync_inventory`。用 `OCS_TAG_SYNC_CASES` 执行 `real_tag_sync_controls`。两项使用 `cargo test --offline --locked --lib <用例名> -- --ignored --nocapture --test-threads=1`。另跑 `phase_one_tag_inventory` 及 `s01_replay_frame_batch`，每次更换 `OCS_TAG_OUTPUT` 与 `OCS_REPLAY_DIR`。指定 `OCS_FRAME_SOURCE`、`OCS_REPLAY_SEED`、`PID_PLOT_FONTS`。默认环境清空 `OCS_PID_SYM_DIR`，项目环境设置该目录并在 CLI 加 `--sym-dir`。两轮使用亮暗主题。
- **双入口**　按 `scripts/sppid/phase1_tag_inventory.py` 逐幅核对清单、摘要及重号，退出 3 表示待裁决。仅将通过项逐件核对来源后传给 `pid_convert <目录> --out <新目录> --plant P01 --seed-pid <种子> --verify-plot --summary-json <回执>`。在两端分别用 `scripts/sppid/xml_spec_check.py --plant P01 <输出目录>` 严格核验。对比发布回执、实际目录、每件原始字节及每幅图模绑定。不同资源之间的差异分开记录。

| 资源与轮次 | 分幅 / 工艺 | 通过 / 阻断 | 同配置双入口字节相同 | 拦截残件 | 每端 XML / 违规 | CLI 回读绑定 |
|---|---|---|---|---|---|---|
| 默认，亮暗各一轮 | 104 / 93 | 60 / 33 | 每轮 300 / 300 | 0 | 120 / 0 | 11,110 |
| 指定项目，亮暗各一轮 | 104 / 93 | 60 / 33 | 每轮 300 / 300 | 0 | 120 / 0 | 11,110 |

- 每种配置轮间 300 件均一致，默认与上一轮默认 300 件一致。切换资源后各 60 件 PID、PDF 和 Coverage 变化，120 件 XML 一致。控制台仅转换冻结通过名单，拦截由桌面无窗口控件预检和导出目录核验。未代签 Windows 实窗或外部接收。
- **质量检查**　64 项定向通过，含重号保护、撤销、换版、保存重开、取消重启。Rust 库两轮各 8,290 通过、125 忽略，两轮忽略名单一致，实图专项另跑。Clippy 开发及测试配置退出 0，保留 707 / 1,107 条警告，对照前版按文件及去除大小变化的消息核验无新增。17 个 Rust 文件新增格式偏差 0。架构报告和前版一致，33 对、183 文件。SPPID 348、平台 592 均无跳过，含 10 个浏览器场景，令牌 37 同步。
- **裁决**　126 组、268 个命中、142 次超额均逐组核对分幅 DWG 和派生 DXF。独立位置与来源 112 组，6 组借用独立气泡，1 组借用气泡共用文字，6 组多条重描标注，1 组跨层。T1、T2、U1 说明位号生成和校验采用不同字段，不能由此认定唯一性范围或实际身份。33 幅维持拦截。项目工艺及仪控须核准同一实体、误归属或真重号及改号依据，再按完整 93 幅复验。原件、位号、句柄及逐条判据只留授权本机。

## #257 · 散线阀门类型和实际批量改号双轮复核（2026-12-20）

[本轮线上回执](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7871583310) · [前版对照](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7869951785)

- **基线**　2a411ce51 加工作区改动，冻结清单 ff3b00c3ef740d2f，调试测试程序 3d2cc9ec79c4、CLI 9464a418d581。编译因内存不足中断后串行重试，保留原失败日志。复核源码、程序、模板、字体、符号与原图摘要。
- **阀门**　旧版升格只用来源描述作类别提示，60 幅通过图的派生 DXF 均未筛到带位号阀门。现核对图例类别、管件类别、变体和符号路径，保留普通管件和在线仪表。54 幅完成改阀、新增、重导两轮，每轮 11,614 条绑定，逐图回执一致。另 6 幅未找到适用的带位号阀门，直出记录也缺相应模型代码，未计通过。首图中等置信度审阅从原来混比 19 个图元与 3 个工程对象，改成分别核对两个集合。属性改号两轮各回读 120 条绑定，改号并新增阀门两轮各 121 条。
- **实际操作**　用例 `real_tag_batch_undo_controls` 沿用 `OCS_TAG_SYNC_CASES`。两幅图双格式双轮，预演 0、限定选区 1、非目标 0，逐项核对撤销、重做和再撤销的文字与作者记录。原重号继续拒绝保存且零残件。另跑 `s05_replay_real_dxf` 两轮复核同名覆盖保护。
- **差异**　核对工具新增 `--baseline <前版逐组报告>`，限定相同输入摘要，输出逐组前后记录、受影响图纸及处置。4 幅消除 19 组，126 组未变，无新增。待核和消失待复核分别标记，退出 3。两种格式各 93 幅连续两轮清单及文字保护检查与前版一致。T1、T2、U1 只用于比对规则，真重号和实体身份仍待工艺、仪控签核。
- **双入口**　默认与指定项目资源各两轮，4 份原图分 104 幅，93 幅工艺图中 60 幅通过、33 幅阻断且零残件。同配置桌面无窗口控件与 CLI 每轮 300 件逐件一致，轮间无差异。每端 120 份 XML 严格核验零违规。不同版本的 59 幅 Windows 实窗记录不移签。
- **门禁**　定向 65 项通过。Rust 库两轮各 8,291 通过、126 忽略，忽略清单一致，实图用例另跑。双 Clippy 成功，17 个 Rust 文件无新增格式差异，架构对 2a411ce51、94dc34808 均无新增，33 对、183 文件。SPPID 351、平台 592 含 10 个浏览器场景通过，令牌 37 同步。未推送、发布或外送。

## #257 · 工程复核表与 #264 优先受阻项（2026-12-20）

[#257 进度](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7872536809) · [#264 独立生产复验](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7871651548)

- 核对上轮 2,595 个输入和已冻结工程资源。转换器 9464a418d581 与测试程序 3d2cc9ec79c4 的回执沿用原版。新增工具仅做只读复核，不改变识别或生产保存逻辑。#264 分支另有 6 条短管自环归零的证据，不将其计入本候选。
- 按两份分幅 DWG 的实读摘要匹配 #264 的两张受阻图。四条重导受其中 9 组影响，分布为 7 组和 2 组，共 18 个对象。6 组仪表、2 组控制功能、1 组管件均为独立来源。T1、T2、U1 的字段与作用域说明不足以决定项目实际身份。仪控核准回路与唯一性，工艺核准管件、宿主与改号依据。
- 在非系统盘执行 `python scripts/sppid/phase1_tag_review.py --ledger <逐组报告> --priority-dwg <首份分图> --priority-dwg <另一份分图> --out <新表.csv>`。保留原表，另存副本填写。校验时使用同样的报告和分图，增加 `--review <回填副本.csv>`，将 `--out` 指向新 JSON。仅在授权本机保管原表及副本。
- 五个填写字段为 `decision`、`scope`、`evidence_ref`、`reviewer`、`proposed_action`。分别填结论、编号范围、核准依据编号、复核人和建议处置。结论可选 `same_object`、`misassigned`、`true_duplicate`、`insufficient`。整行可以暂不填。退出 2 表示输入无效，3 表示仍有拦截，任何填写结果都不会自动放行。实际处置后须从原图走预检和双入口复验。
- 初版未拦截整体范围缩减和矛盾记录，两项失败后加入整批摘要、计数类型和状态校验。专项 48 项、SPPID 两轮各 372 项通过。四套真实回执生成的核对表逐字节一致。实图漏行、重复、来源串换、修改位号、换版、错误放行和缩小范围均被拒绝。仍是 33 幅、126 组、268 个命中、142 次超额，未填入工程结论。

## #230 · 候选来源和忽略清单复核（2026-12-20）

- 对照 [#196](https://github.com/happyrust/pid-cad/issues/196) 和 [#257](https://github.com/happyrust/pid-cad/issues/257#issuecomment-7871583310)，按第一父链记录 94dc34808 到 2a411ce51 的 34 个提交及当前工作区差异。测试程序 3d2cc9ec79c4、转换器 9464a418d581，3 份程序摘要匹配。原版 2,595 个输入和后续 2 个复核工具文件分别核对，4 份回执的通过名单、排除名单、发布摘要和目录一致。未重新执行未变的整套转换。
- 解析两轮 Rust 原始日志，按名称逐一核对 8,291 通过和 126 忽略，计入 3 个预期 panic 测试。8 个默认忽略用例有 22 份单独执行记录，余 118 个不计通过。缺项、重复、过滤、零通过、缺结果行、失败 6 项对照均被拒绝。双 Clippy 保留 707 / 1,107 条告警，17 个 Rust 文件新增格式差异 0。架构对两个基线增量为 0，另查未分层 pid 的两处修改无新增顶层引用。SPPID 原 351 项测试名均保留，复核工具版两轮各 372 项，平台 592 项含 10 个浏览器场景，令牌 37 同步。
- D1 的 12 份 PID 模板中种子唯一匹配，S1 的 728 份符号含 725 种内容，逐件重数相符。M1 项目工具映射只读核对，与实际转换使用的映射分列。未据此代签原厂或接收。
- **待补**　iced 和 cryoglyph 提交号一致，当前分别有 12、3 个已跟踪改动，另有 1 个未跟踪输入。已对当前路径依赖及可选 Bevy 记录内容摘要，3 处同提交内容不符的对照均拒绝。旧冻结清单没有完整的依赖内容摘要，本次观察不能补签历史构建。下次组合候选须在构建前后核对依赖内容、提交和有效配置，再做 #231 同版复验。
- 默认使用的两个 Git 路径依赖已分别记录受跟踪及未忽略文件，复读一致。模拟同提交内容变化均被拒绝。可选 Bevy 的完整目录核验遇到联接而停止，本版未启用该功能，未计入通过。

[本轮回执](https://github.com/happyrust/pid-cad/issues/230#issuecomment-7874321338)

## #230 · 默认路径依赖构建前后核对工具（2026-12-20）

[工具及复验记录](https://github.com/happyrust/pid-cad/issues/230#issuecomment-7875937014) · [前版候选](https://github.com/happyrust/pid-cad/issues/230#issuecomment-7874321338)

- 上轮因磁盘空间不足暂存的两个台账增量已核对来源并写回。保留了其他会话已经写入的内容。当前新增 [依赖核对脚本](../../../scripts/sppid/phase1_path_inputs.py)和[回归测试](../../../scripts/sppid/test_phase1_path_inputs.py)。
- 在项目根目录按仓库要求先核验非系统盘的临时目录及输出路径。构建前执行 `python -B scripts/sppid/phase1_path_inputs.py --dep ../iced --dep ../cryoglyph --record <新的私有清单.json>`，成功后再构建。构建后在同一目录用 `--check <同一清单.json>` 替换记录参数，逐件核对依赖及版本。每个实际启用的额外路径依赖增加一个 `--dep`。输入、基准和原始回执留在本机。
- 退出 0 表示记录或核对成功，1 表示内容或提交变化，2 表示输入无效或无法完整检查。变化时保留已有输出和两次记录，先查明差异再另取新候选。脚本保护旧清单并拒绝向依赖目录写入。当前核验不补签历史构建。
- 初版对缺少清单文件项、非法摘要、额外字段、错误版本类型和上级路径 5 项均判错。修复后 11 项专项通过，SPPID 两轮各 383 项，原有 372 项全部保留，零跳过。默认依赖 584 和 26 项与前次清单逐字节一致，两个提交号不变但清单内容变化的反例均准确定位。可选 Bevy 含联接，单独检查拒绝且未生成快照，未启用或计入默认结果。
- 复核了 #257 上次冻结的源码、工程资源及四份回执，未发现变化。工程表仍有 126 组待核，含 #264 置顶的 9 组。未重复执行 Rust 构建、转换及实窗测试。待共同候选齐备后按新入口复验。

## #106 · 合并后位号同步与双入口复验（2026-12-20）

[方案和脱敏截图](../../evidence/2026-12-20-phase1-106/README.md) · [合并版本 d5bc1ecde](https://github.com/happyrust/pid-cad/commit/d5bc1ecdee4239714653d11c173c9c58b22ae892)

- 合并远端 c13783b99 及本地位号、依赖核验改动。保留远端来源位号、审定映射和工程关系逻辑，按本次编辑对象核对图面更新。两侧读数按原版本保留。测试程序 c80fa835df1f，转换器 3f74cc72e7c5。默认路径依赖构建前后 610 项一致。
- 两轮各 93 幅分幅 DWG 的冲突清单与前版逐组相同，复升格新增对象 0。两幅受阻图的 DWG 与派生 DXF 各两轮，未改号 0、单改号仅目标 1，其他文字 0。限定选区重编号的撤销、重做、再撤销通过。单图属性编辑和新增阀门的两轮回读分别为 122、123 条绑定。
- 默认及项目资源各两轮，93 幅工艺图中 60 幅通过，33 幅拦截且零残件。同配置每轮桌面无窗口回放与 CLI 各 300 件逐件一致，轮间一致，每端各 120 份 XML 零违规，CLI 各回读 11,317 条绑定。126 组仍待核准，未签署同版实窗或工程交付。
- 定向 71 项通过、4 项默认忽略，库两轮各 8,318 项通过、128 项默认忽略。协同服务按工作区包 ocs_collab_server 构建。初跑 SPPID 有一项未选配套源码，设置 OCS_SPF_TEST_PID_PARSE 指向锁定版本 124dbb141 后，两轮各 488 项通过。平台两轮各 594 项含 10 个浏览器场景，均无跳过。双 Clippy 保留 707 / 1,107 条警告，与前版比较无新增。17 个 Rust 文件无新增格式偏差，分层 33 对、183 文件，两个基线增量均为 0。37 个令牌同步。

## #231 · 合并后回执与跨流程保护核对（2026-12-20）

[专项跟踪](https://github.com/happyrust/pid-cad/issues/231#issuecomment-7880783887) · [总单回填](https://github.com/happyrust/pid-cad/issues/106#issuecomment-7880789511) · [合并及截图](https://github.com/happyrust/pid-cad/issues/106#issuecomment-7880668615)

- d5bc1ecde 与 cad7c2fd2 的代码、测试和资源一致。沿用测试程序 c80fa835df1f 与转换器 3f74cc72e7c5 的两轮日志，核对 610 个路径依赖输入及 S1、D1、T1 对应的工程输入和判据。没有重复执行耗时图集转换。
- 14 个场景在两轮日志中逐项通过，包括换版、切图、取消和重启、迟到结果、中途失败、保留既有文件、保存重开与写盘失败后重试。默认、项目两种资源各两轮均重新读取两端每件产物和发布回执。每组 60 幅、300 件，33 幅拦截零残件，CLI 绑定 11,317 条。
- 在回执内存副本上注入 12 项错误并验证拒绝。包含两端同时替换单个 PID 和对应摘要的混用资源、旧批次、重复条目、漏件、排除项残留、缺失绑定及关联不一致。该检查依赖独立冻结的同配置清单，仅作验收证据，不改变产品逻辑。
- 四份合并后清单均逐组匹配原复核表。126 组仍未填入工程结论，#264 相关的 9 组优先。首图实窗与批次无窗口回放分别记，原生首件、同版实窗冷开、原厂 c1、SPF 发布及目标接收没有新增证据。

## #264 · 工艺管路独立取证（2026-12-19）

- 会话 A 使用独立工作树，生产基线 `8c2fbc52d`，来源和分幅工具 `4ef2ce38f`。只改核对工具、测试及说明。调试转换器 `88a579afe8c6`、平台探针 `71dc73daa2d9`、重导 `e4b3f36641d4`、备份探针 `f412bfafd8d9`、未编辑对照 `f9e73f4edbe2`。原图、模板、728 个符号、6 个字体及映射均按留存摘要复核。独立复验入口和逐项结论见 [#264 报告](../../handoff/issue-264/network-audit.md)。
- 先红后绿。专项模块未实现时测试收集失败。初次并行构建因内存不足退出，降低并行度，对 ifccad 单独设开发优化等级 0。同版调试服务的路径不在协同测试查找位置，首次全库 8,259 通过、12 失败、121 忽略。将同版服务放在独立工作树默认调试目录后，定向 1 项及完整库复跑 8271 通过、0 失败、121 忽略。开发及测试档 Clippy 均退出 0，开发档 707 条，测试档 1107 条。两例专项 Clippy 通过。增量格式两文件 0 新增。架构 33 对、183 文件，diff 无新增，pid 未分层。SPPID 脚本 374 通过。实物副本上的缺件、篡改、多件、错版、错对象、缺轮、换管号共 7 项反例均检出。
- 475 项来源与两份备份复核通过。104 对分幅，93 幅工艺候选，DWG 和同源派生 DXF 各 465 件、186 份 XML 零违规、22,360 条绑定。全新目录重跑与首次按格式分别 465/465 逐字节一致。跨格式 10 个 PID、2 个 PDF 字节差异另交 #252。4 幅共 6 条管段两端指同一分支点，双格式复现，交 #251。
- 图签和原图文字交叉筛查，542 个直接绑定、372 个可比口径，5 个阀型和 3 个口径差异，双格式同一组。历史 548 / 384 的逐项筛选、原序号和完整版本依据仍缺。C24 是优先候选，水平 3 英寸和支路 1 英寸争议保留。直出唯一记录端缺管号，编辑重导后变为 0 端。首图 A00 单列，普通及审定上端从 DN150 转为 DN100，下端保持 DN100。两个流程的唯一编辑未改变该阀位号。
- 两轮按物理图幅去重，32 套直出、24 套重导，共 280 件。候选按对象展开共 40 条直出、24 条重导，16 条受阻。两幅涉及 4 项，未编辑对照各有 26 / 8 处同步变化，加单个位号后触发重号保护，未保存且无重导产物。分支、管口、重号和文件问题已分别交 #242、#243、#244、#251、#257、#252。完整取证包索引 `3ebdbb06a854`，结果 `fc4b75e64a7c`，原图复核 `7d6058e14b4b`。非系统盘保留逐轮回执和原始图元。关键项缺工艺确认及受阻重导，#264 保持开放。不推送、不发布。

## #264 · 工艺管路独立跨版复核（2026-12-19）

- 会话 A 新建独立工作树，以 `ad1848b14` 的生产代码构建，沿用 `d52504a55` 的工具及已封存样本。调试转换器 `7289e32849d0`、编辑重导 `98bd4eaf2a3a`。本轮只提交核对工具、测试和脱敏报告。分工和物理侧别详见 [复查记录](../../handoff/issue-264/network-recheck.md)。
- 11 幅重点图包括 4 幅同端点异常、6 幅图集争议、首图 1 幅。普通及首图显式审定各按两格式两轮追踪。在新的全图集运行中再次按对象核对 40 条直出、24 条重导、16 条受阻，重点图与全量复验的同路线输出摘要和逐侧结果一致。独立复核 8 对方向试验，原件保持只读。首轮因空间和内存波动中断，另选非系统盘新目录完成复跑。
- 全量每路 93 幅、465 件、186 份 XML、22,360 条绑定。对上轮同格式逐件检查，93 份 Coverage 变化均在图签，84 份仅图号，9 份图号及版次。两个格式之间 10 个 PID、2 个 PDF 原始字节有差异。直接绑定 542 项、口径可比 372 项，5 项阀型及 3 项口径差异仍为同一组。历史 548 / 384 的映射和旧编号仍待核。
- 先红后绿。缺比较入口时测试收集失败，后续同侧重复、无效轴、输入集变换和端口号缺失反例 4 项失败，修正后 18 项通过。SPPID 脚本 418 通过。Rust 全库 8,284 通过、0 失败、123 忽略。双 Clippy 退出 0，开发与测试档保留 707 / 1,107 条告警。两项调试探针增量格式 0 新增。架构 33 对、183 文件，diff 无新增，pid 模块未分层。
- 工程比较返回 1，报告和回执已单独验真。6 条同端点短管在反画后仍复现。A00 上侧管号及两侧阀口编号变化，C24 失去唯一记录端，C28 远端分段后缺共同关系，C03 / C04 / C05 / C22 受重号保护。R1、S2、U3 及关联原生对照只作核查依据。生产修复及工艺核准仍待原工作线完成，#264 持续开放。

## #264 · 工艺管路生产修复与双轮复验（2026-12-20）

- 独立生产分支以 7f3f593bd 为基线。dc8f0c096 修复短管双端吸附同一分支，86bc91d75 集成 #257 的文字同步、叠圆与重号保护，c4d7baa3e 固定阀面次序、无号管物理连接、同源直段及支路归号。详见 [逐项核对和复跑条件](../../handoff/issue-264/network-production.md)。
- 先红后绿。短管原先产生 2 条同分支关系，预期 1 条。单接正侧阀口曾写 1，预期 2。无号管双端曾为 0，预期 2。旧接口直接改签曾触发文字未同步，现仅在导出副本同步可安全更新的文字并重新检查。使用上版回执时曾误报资源变化，修正后保留原始九个样本。替换原件、版次、清单和输出均有反例。
- 11 幅重点图双格式双轮共 48 次直出。9 个对象、10 条流程共 40 条对象直出记录，24 条冷开重导，16 条受既有重号拦截。同图共享产物按对象分别核对。普通及审定的 A00 上端 2、下端 1 均 DN100，审定下侧仍接管口。C24 右端保留至调节阀，C28 右端保留至管件。可重导路线未见端口号、物理侧别、管径、管号或对端类别漂移。6 条短管自环清零，8 组反向对照通过。
- 全量 93 幅 × 两格式 × 两轮，共 372 次。每轮每格式 465 件、186 份 XML，22,341 条图模绑定。同格式两轮文件一致。跨格式仍有 10 份 PID 和 2 份 PDF 字节差异。相对上版，4 幅共减少 19 个完全重叠的仪表重复对象，图模绑定从 22,360 减至 22,341。两种格式分别有 161 处对端标识变化，复核名称、类别、坐标和朝向一致。另有一处原先吸到阀侧的短线不再产生管口关系，待工艺核定。没有新增筛查差异。
- 位号清单两格式逐图一致，33 幅有 126 组重号。两次升格 93 幅均无新增对象或冲突漂移，89 幅有唯一可编辑文字并实测改签。两幅受阻图的 9 组为不同来源。双轮真实控制每次未编辑 0、仅改目标 1、非目标 0、重复同步 0，均拒绝保存且无残件。桌面控件无窗口回放从 4 份原图分幅，60 幅通过预检，300 件与同资源 CLI 逐字节一致。
- Rust 库 8,308 通过，0 失败，125 默认忽略。位号实图控制、原图清单、重复升格和桌面批处理已另行运行。双 Clippy 退出 0，707 和 1,107 条警告。22 个变更 Rust 文件新增格式块 0。架构报告及对照均为 33 对、183 个文件，pid 仍未分层。SPPID 脚本 447 项、平台脚本 592 项通过，37 个设计令牌检查通过。
- 工程比较和逐侧审定均返回 1。四条流程因重号受阻，另六条待工艺核实。历史八项的次序已追溯，部分图幅版本、宿主和变径仍缺依据。保留 #264 开放，未推送。原生资料依据与复验责任见交接记录。

## 2026-12-18 · [#240 原始 DWG 全图集验证](https://github.com/happyrust/pid-cad/issues/240) · 按首图通过项扩测

- 计划基线 main@077c14d62，独立分支 codex/phase1-full-set-validation。[专项计划](08-phase1-full-set-validation.md) 归入 #106，在 #195 独立追踪，按 #193 实图已通过项逐项扩测，#215 汇总首图结论。
- 只读枚举与 SHA-256 清单共 475 项。原始 DWG 4 份，原始 PDF 1 份共 3 页。手绘 PID 94 份，配齐 94 对 Data / Meta XML。对照 DXF、PDF 各 94 份，与 PID 同名 84 组，另 10 组待核。4 个同名 DXF 为空。90 个非空对照 DXF 不能充当原图分母。
- 只读比对同级两份 SPPID 备份，逐包剔除 12 个模板 PID。两包各 94 个工程 PID 按路径与 SHA-256 一致，其中 92 个与手绘目录字节一致，其余 2 个待核。此处只验证对照资料，不代表平台导出通过。
- 首图普通模式候选 09a1a36388e4（冻结记录为 8b3686936 含本地改动），项目字体目录与首图记录的摘要不同。首图 DWG 五件复现。F01、F02、F03 两轮成功成果均逐字节一致，F04 三次超时后在约 820 秒时明确报单图 OID 耗尽，10637 之前无可用号，未生成成果。复核 4,657 个绑定，生成 XML 独立校验零违规。手绘参考 Data 一份含空字节。平台 XML、手绘 XML 与备份 PID 共筛出 253 条名称候选，仅供定位。逐幅工程核对、共版六项门禁与外部接收未验。私有清单保留在授权环境。

### #240 · 分幅复验与备份对照（2026-12-18）

- 独立工作树基线 e5fb3b2a8。普通模式程序 09a1a36388e4，模板与符号沿用首图。工作树字体目录摘要与早期首图记录不同。原始文件保持只读。细节见[专项分幅记录](08-phase1-full-set-validation.md)。
- 4 个原始 DWG 提取 104 个候选图幅，DWG 和派生 DXF 各两轮共 416 次。103 幅生成五件，按一轮核 23,416 条图形绑定。90 幅文件匹配、10 幅跨格式差异、3 幅跳过 15 项、1 幅图例出图失败。原始 F04 整文件 OID 耗尽仍保留。备份与手绘辅助核出 5 个类型和 3 个口径冲突候选，工艺与跨图关系仍待复核。
- 新增证据检查先红后绿。缺检查器时测试收集失败，加入脚本后 20 项通过，整套 scripts/sppid 222 项通过。真实清单复查退出 1，保留 14 幅非全通过结果。arch_check.py report 33 对、183 文件，pid 未分层。Rust 库测试、两组 Clippy、增量格式及外部验收本轮未跑，未送测。

### #240 · CLI 目录批量及跨页命名复测

- 以 c9834930f 的四轮证据为对照，程序指纹 09a1a36388e4。93 幅工艺及自控候选整批退出 0，465 件与单图一致。104 幅混合批次退出 1，103 幅 515 件与单图一致。图例失败未留半套文件，物料平衡表跳过项仍保留。
- 从 93 幅中单列 4 幅重号，89 幅做两种命名对照。每批成功 89 幅，445 个成果文件，178 个 XML 独立检查通过，回读 21,216 个绑定。输入摘要、去向和管号相同。测试代号产生 0 对，图签号去版次产生 94 对，只有 2 对两端管号相同，39 对不同、53 对至少一边缺号。不能将候选配对计为工程通过。
- 8 个阀门差异候选均有本机局部证据，收紧范围后仍有 4 个类型、2 个口径差异。未改识别或编号策略。GUI、原版及外部验收不在这次命令行读数内。

### #240 · 2026-12-19 第二轮独立图集复核

以首图集成基线 73af4a275 和已推送的历史验证 a5c1ba385 建立独立分支。以下是重新读取原件的调试读数，历史临时目录缺失。原图和对照保持只读，未使用对照答案生成图纸。[执行顺序](08-phase1-full-set-validation.md#240-第二轮复核顺序)。

| 范围 | 本轮结果 | 仍待复核 |
|---|---|---|
| #249 | 冻结并复核 5 份原始资料和 470 份手绘及导出对照。94 份工程 PID 中 92 份有同字节备份 | 2 份未匹配、1 份 Data 无法解析、4 份空 DXF。PIDREF-01 的三方版本口径另列 |
| #250 | 4 份 DWG 依次分出 1、31、11、61 幅，93 幅工艺、4 幅图例、3 幅平衡、3 幅原理、1 幅流程。实窗调试版 b0f3f12def7f 导入后，93 份工艺副本与 #257 逐份等字节 | 实窗其余步骤和正式发布程序另计 |
| #250 / #257 | 默认资源的桌面结果与项目资源 CLI 初次只对上 118/295。接入指定符号库后，59 幅通过名单的无窗口桌面和 CLI 各 295 件，逐项原始字节一致，各 118 份 XML 零违规。核对副本双主题各 465 件与项目配置 CLI 一致 | 34 幅的 145 组、306 个对象、161 处超额位号仍保持拦截。核对副本禁止交付 |
| #248 | 89 幅各跑两种命名，88 幅位置改变，图号、37 幅版次、去向和管号逐幅一致。每轮 445 件、178 份 XML 零违规、21,216 条绑定。821 个页间端中 194 个互指端，2 对唯一同管号候选 | 缺双方方向和版次，已核连通 0。不能从跳转反推连通 |
| #252 | 直接分幅 DWG、同源派生 DXF 各两轮。每轮成功 103 幅、515 件、206 份严格 XML 零违规，23,416 条绑定。同格式复跑稳定。跨格式 90 幅五件一致无跳过，10 幅有差异，3 幅跳过，1 幅缺字失败且无残件 | 工艺图 83/93 一致。10 PID、2 PDF、1 Coverage 的差异有重叠。3 幅平衡图共跳过 15 项，异常图例见 #246 |
| 首图 | 普通模式两种输入各 65 条绑定，五件等字节 | 工程端点等 #241 的范围另核 |

转换器 c13c6111a351，种子 c0ea94b45cc6，项目符号 e6880a1dd722，字体 e89eaa9b4f3b。字体与历史首图的 0af88774 版本不同。旧分支的 20 项核验、222 项脚本留在原版。独立实现中间版库测试 8,249 通过、121 忽略，SPPID 与设计检查共 888 通过。两种 Clippy 命令成功，有既存警告，新增一处可用问号的提示已修复。新增名单核验 15 项通过，覆盖输入替换、部分成果、误用核对副本、错名单和旧回执。此处不作最终发布门禁。#251 工艺冲突、#252 字节差异、#253 同版实窗及原厂试开、重发布分开验收。

### #240 / #250 / #252 / #253 · 独立候选 4072f0e1a

- 分幅取消、源文件换版和版次串用先红，8 项通过、3 项失败。修复后加上晚取消保留旁路文件的反例，共 12 项通过。只回收本轮副本，重试不覆盖已有工作区。显式图号不继承另一图签的版次。移除图纸后队列显示当前选择数。
- 质量门禁。单独设置非系统盘临时根目录及构建目录。运行 `cargo test --offline --locked --lib -- --test-threads=2`，8,254 项通过，121 项忽略。`cargo clippy --offline --locked --lib` 与 `--tests` 完成，库与库测试分别保留 707、1,107 条警告。相对 73af4a275 的 12 个 Rust 文件经 `scripts/fmt-newhunks.ps1` 检查，新增格式差异 0。`python scripts/arch_check.py report` 保留 33 组上行依赖、183 个文件及未分层 pid 模块。`python -m pytest -q scripts/sppid scripts/pid-platform` 共 903 项通过。
- 独立工作树通过 `scripts/build-autopid.ps1 -Offline` 更新该树的标准发布出口，版本记录为干净提交。配套命令行初次构建内存不足，改用 `cargo build --offline --locked --release --jobs 1 --example pid_convert --example pid193_probe` 成功。未覆盖其他工作树的桌面程序。
- 14 个发布版 CLI 批次均已逐件重算。首图普通 DWG 与 DXF 各 65 条绑定，五件一致。默认和项目符号各跑工艺通过名单两轮，均为 59 幅、295 件、118 份严格 XML、11,019 条绑定。同一配置重复一致。未以不同符号配置互为验收基准。
- 两套符号配置分别执行分幅 DWG 和派生 DXF 各两轮。每轮 103 幅成功、515 件、206 份严格 XML 零违规、23,416 条绑定，失败 1 幅且无残件。各配置内同格式两轮字节一致，跨格式各为 90 幅五件一致无跳过、10 幅字节不同、3 幅共 15 项跳过、1 幅缺字失败。10 个 PID、2 个 PDF 及 1 个 Coverage 的差异有重叠。#252 仍开放。
- 无窗口亮暗回放各从 4 份副本获取 93 幅队列，按 #257 保留 34 幅拦截，分别核对 295 件与 CLI 相同，118 份 XML 零违规。Windows 调试程序实窗混合 3 幅，2 幅通过、1 幅拦截，10 件一致。正式实窗批次以下方补录为准。
- 依据 PIDREF-01 的 D1、S1 实测种子有同字节模板，728 份符号的 725 种内容均可匹配。检查 T1、D2、M1 的格式和资源来源，P1 核版得三方同内容 88 份，其中 87 份有可读 XML。R1 只作来源核对。原生资料未参与识别生成，未替代工艺归属裁决。#251 调试基线四轮读取 11,698 条工艺管段，7,908 条有两端关系、2,990 条单端、800 条无端，4 幅 6 条指向同一页间分支符号。管口及合成三通另列，不能将关系存在当作连通证明。
- #246 原字与字体、#248 流向及版次、#251 工程端点、#252 原始字节、#257 位号裁决和原厂 SPPID 试开及重发布仍待验。未签发、未推送实施分支。

### #253 · 双资源 Windows 实窗原图回放

4072f0e1a 发布程序，两次独立 Windows 进程从 4 份原图副本进入智能转换，各得到 93 幅工艺候选、排除 11 幅。对照 #257 逐份校验原始摘要，预检 59 幅通过，34 幅重号保持阻断。选择同时输出 PDF 和发布前回读。默认资源与指定项目符号分别验证，每套落盘 295 件，拦截项零残件，118 份 XML 严格校验零违规。逐文件与对应资源的 CLI 两轮输出字节一致。两种资源之间只相同 118 件。工程身份、编辑冷开及取消重启单列。

#253 追加故障场景，发布版 4072f0e1a。Windows 实窗混合一份完整副本和一份损坏文件，保留完整图五件，与同版 CLI 相同，损坏图没有残件。另用 CLI 检查目标占用及缺种子，均无新增成果，原有文件未变。编辑后冷开与工程裁决单列。

## #266 · 自控取证及待核交接（2026-12-20）

**本轮交付**　[核对工具与复跑说明](../../handoff/issue-266/README.md)及[逐项记录](../../handoff/issue-266/readings.md)。两轮原图先封存，再依据 PIDREF-01 的 R2、R1、R3、U1 和 P1 复核图层、规则、模板、手册及手绘身份。UTF-16LE 自定义属性读取修正后，手绘文档标识与 Data 一致。两种备份为同一批图纸，现场截图转录的 17 项读数一致。证据原件、核对表和文件摘要留在授权本机。

**复现与回归**　先复现身份误报、宽线误收、分接与端点混用、错版和伪造输入。集成候选专项 141 项、配对 SPPID 全套 629 项通过。库测试 8,318 通过、0 失败、128 忽略。开发配置 Clippy 首次未完成，串行复跑成功。开发和测试配置分别保留 707 和 1,107 条库告警。两探针增量格式差异均为 0。架构检查为 33 对、183 文件，无新增逆向依赖，pid 模块仍未分层。

**同版实测**　四种未导入信号裁决的流程分别执行 DWG 与 DXF 各两轮，16 次共 80 件，跨格式与跨轮逐件一致。普通直出、设备审定直出、普通编辑重导、设备审定编辑重导的图模绑定分别为 75、80、80、85。现存关系接口检查通过，原厂定义与图纸同系列不同修订。两轮裁决表一致，桌面和窄屏均已复核。15 个输入反例、13 个裁决反例均被拦截。

**结项边界**　参照 7 条信号、14 个起止端及 6 个分接已复核。7 项独立裁决仍待核，正式信号输出为 0。由自控人员补同版回路、I/O、端子接线与联锁因果依据后交 #245 复验。尚未执行核准组的 16 次真实转换，未代签正式写出、原厂试开或接收。前轮临时双行标注诊断另列，不替代原单标签回放工具的修复。

### F3-1220-R1 · 自控接续复验（2026-12-21）

- 基线 `1ea58e991`。[本轮完整读数](../../handoff/issue-266/readings.md)记录逐项依据、回退及未验范围。发现 8 条只有顶点宽度的开放多段线可能误入候选及裁决。新增回归先 4 失败、1 通过，修正专项工具后全绿。原图双格式与独立读取两轮各 726 项，剔除带宽线后局部重叠由 16 组更正为 8 组，7 条候选路径未使用这些线。
- 两轮均复核 7 项、14 个起止端、6 个分接、16 个宿主和 10 个连接段。原图先封存，手绘和两种同源备份只作对照。每轮 23 个输入、32 个裁决、2 个零交接反例均拦截。8 份清单与 8 次离线页面检查通过。现场原始回执和同版专业签核未取得，7 项待核、0 确认、0 排除，未生成生产核准输入，#245 核准组尚未执行。
- 六项门禁均退出 0。库 8,361 通过、0 失败、135 默认忽略，明细另存。双 Clippy 库告警 707 和 1,107 条，两个探针无对应诊断。新增格式偏差 0，架构 33 对、183 文件。专项 146 项、配对 SPPID 769 项通过，均未跳过。#266 保持开放，待自控和联锁设计方按项补证。

## #268 · 完整元件库 L01 独立核对

- 按 PIDREF-01 的 S1、P1、M1 比较原生文件与两份备份。按路径和原件内容逐项匹配，保留前导空格和目录差异。原图识别不读取参照件。
- 728 个来源有 578 个匹配索引、150 个仅见于原件，另有 3 条索引孤项。94 张图纸有 52,289 条符号引用，涉及 296 个精确匹配来源。913 条未关联图纸的记录单列。2 个缺失路径的 19 次引用保持待核。
- 三套各 94 张对照图中，备份与原生包同内容 90 张，与手绘对照集同内容 92 张，三方相同 88 张。版本不同的图不得互相替代。431 份补样逐项核关联和文件完整性，1 项空占位排除。
- 先验重名、移除前导空格、来源摘要或类型变动、虚假索引和库存混入等拒绝条件。合成检查 16 项通过。独立核对器复验两轮生成的目录、分库清单、规则、资源和统计结果一致。工程用途与发布另验，未开放权限。

## #267 · 元件库首批双线验证

- L01–L03 以 S1、P1、M1、S2、D2 复核原件、目录与视图。读取对象簇后，连接点由 2,028 补至 2,032 个。保留 5 项原点缺证和 1 项声明不一致。431 项补样通过文件回读，工程审定另外记录。
- 先复现项目目录误用压力表候选，再按原图位号用途及类变体复核三个压力变送器与一个温度变送器，连同八个球阀，两格式各 12 处通过。五件为诊断输出。原生控件选择五组规格，分别完成保存及 Windows 新进程复验。
- 协同测试服务路径修正后，库测试 8,293 通过、128 忽略、0 失败。双 Clippy 成功，新增格式差异 0。架构报告 33 对、183 个文件。阶段一与平台 935 通过，元件专项 160 通过。[分项证据与待验范围](../../evidence/2026-12-19-issue-267/README.md)。

## #267 · 集成线复验与交付（2026-12-20）

- 保留集成线的位号、手工映射端面处理和自控核验工具。按 S1、S2、D2、P1、M1 核对资料、版本和用途，实图识别未用参照件回填。#273 补充已验原件唯一性、图形、视图、类型、状态和点位变动的拒绝测试。
- #278 当前同源 DWG、DXF 各识别 51 处来源，沿用原有 12 处独立裁决。8 个球阀、3 个压力变送器、1 个温度变送器逐项通过，诊断五件跨格式逐字节一致。单图与批次预检继续拒绝未解决的冲突。来源数变化与旧版分开记账。
- #275 既有两型五组经控件事件保存、五次独立 Windows 冷开验证。#279 复核 728 项来源和 431 份补样，双轮生成与交付目录一致。Rust 库 8,321 通过、131 默认忽略、0 失败。另验元件库 21 项、历史映射 2 项、控件 1 项。双 Clippy 成功，告警 707 / 1,107。新增格式和分层差异均为零，37 个令牌一致。合并 #266 的工具与测试后，使用锁定的配对依赖复验，Python 1,401 项通过。该次合并未变更生产源码。
- 本次为首批代码交付。保留 6 个非空缺证条目、历史缺件和 #208 早期身份问题。规则、术语、全图集、辅助资源、跨图以及原厂试开和接收继续独立验收。内置库和唯一发布出口未切换。

### #240 / #250 / #253 · 图集分幅接收和集成复核

- 旧候选 4072f0e1a 的实窗取消后队列恢复，但磁盘仍留 93 份未接收副本。现在使用后台分幅线程，并保留文件回收保护直到界面接收。取消、迟到、任务丢弃和重复投递均有回归，保留旁路文件。首次重编内存不足，随后修复了回收路径的所有权错误，串行重编通过。
- 44cfe5d31 的 Windows 实窗第一次定时投递仍看到副本。按实际窗口缩放核实控件后，在第 3 份写出时点击取消，工作区残件 0。重新分幅 93 份与冻结清单逐一等字节，原件未变。单独用合成容器把设计压力从 1.6 MPa 改为 1.8 MPa，保存后独立解析及另一进程实窗冷开读数一致。
- 44cfe5d31 的项目资源桌面控件回放和 CLI 对照，4 份输入分成 104 幅，选择 93 幅，60 幅通过预检、33 幅拦截。126 组位号冲突保留，268 个对象、142 处超额。各 300 件逐文件等字节，拦截项无残件，120 份 XML 严格检查零违规，11,317 条绑定。历史 59 幅的双资源实窗仍归原版本。
- 此后合入集成线至 2863fecd7。c5403104b 全库 8326 项通过、131 项忽略。双 Clippy 完成且有警告，6 个 Rust 文件新增格式差异 0。架构报告 Upward dependencies: 33 module pairs, 183 files。SPPID 及平台脚本 1239 项通过、1 项因未指定配对工作区跳过。先前实窗数据按所属版本保留。
- D1、S1、T1、P1 用于模板、符号、位号规则与版本核对。依赖检查器遇到链接路径，另以已解析的本地依赖内容快照复核。工程身份、端点、原始字节差异、真实工程编辑回读、原厂试开和接收仍按各自任务核定。

## #184 第二轮业主 XML 导出与双仓验收（2026-12-20）

- 平台集成 pid-parse b89a1ee862a4607422168d1a860b5a79b64d5147。仅在显式指定第二轮业主配置时使用新增规则。旧配置及默认路径各 188 份 XML 与各自基线逐字节一致。
- 按对象恢复 374 处缺名，核对 62 处工程字段。119 台设备调整 468 个空接口。新增 22 条机械设备从属关系，恢复 23 个模型对象、24 个图形表示、43 个端口。用唯一启用的码表上级约束核对 3 处流体系统。安装定义可核实 58 条分级链和 114 个实图枚举值，112 个映射目标未解析。M1 复核工具映射，M2 和 M3 仅作版本反例，U3 用于关系方向与分组语义。
- 原目录 93 对可比，1 对损坏保留隔离，91 对 PID 匹配。用同批完整副本组成扩展集 94 对，92 对 PID 匹配，另外 2 对仅用于诊断。按唯一管线名核对，扩展集 Data 差异从 2169 经 1115 降到 0。正式平台命令与独立 CLI 共 188 份 XML 逐字节相同，14 张单图与整包一致，8 组错误配置被拒绝。
- 严格保留身份时，扩展集 Data 仍有 19026 项差异。两侧各有 4118 个不同标识的管线对象和 5395 条对应关系。匹配备份的 92 对仍有 18180 项严格差异。Data 内容相同 2/94，Meta 内容相同 0/94，双文件字节相同 0/94。文件和文件关联使用合成标识，无豁免。未执行现场独立发布、重发、升版或外部接收，#184、#189–#192 保持开放。
- 依赖库及发布测试 1752 项通过。平台合并候选全库 8321 项通过，131 项忽略，真实备份命令另 1 项通过。Python 648 项通过，双 Clippy 退出 0，既有警告保留。本单在平台侧无 Rust 源码变动，依赖格式检查通过。架构上行依赖保持 33 对、183 文件。早期并发构建遇内存分配失败，合并版本以低并发复测。

## #264 · 阶段一集成线合并复验（2026-12-20）

- 3a3271c93 合入管路修复与核验工具，151b0bdf7 接回早期取证历史，bdc3d81db 同步自控信号和元件库工作。保留 #257 已合入的位号归属校验与两侧测试。手工图例映射使用已保存的类别和口径复建接点。未改统一吸附容差。
- 68a2578ae 同步 #184 的依赖锁定后复跑。11 幅重点图双格式双轮，40 条对象直出记录、24 条改签重导、16 条重号受阻，9 个对象逐侧结果与独立修复版一致。8 组反画通过，短管自环 0。93 幅 DWG 和派生 DXF 每轮每格式各 465 件、22,341 条图模绑定，同格式两轮复跑一致。不同格式保留 10 份 PID 和 2 份 PDF 字节差异。通过预检的 60 幅桌面控件回放与 CLI 共 300 件逐字节一致。33 幅重号拦截，未计为交付。
- 初次集成遇到内存不足、临时空间不足和重复任务占用，采用串行重试并核对输出。68a2578ae 的库测试 8,329 通过、0 失败、131 默认忽略，实图改签控制、升格、位号清单及桌面控件另行运行。双 Clippy 退出 0，警告 707 和 1,107 条。相对集成线 7 个变更 Rust 文件无新增格式差异。架构检查保持 33 对、183 文件，pid 未分层。锁定配套来源后 SPPID 747 项、平台 594 项通过，设计令牌同步，路径依赖前后 610 项一致。
- 代码合并与工程审批分列。[原图逐项结论与复验步骤](../../handoff/issue-264/network-production.md)保留。四条重导受两图九组重号拦截，另六条待工艺确认。按 R1、S2、U3 复核关系及端序。未补写原图缺少的管号和变径，未关闭 #264 或关联单。

## #264 · 推送前共同版本复验（2026-12-20）

- 共同版本 a0b36e783 已包含并行的图集分幅、位号保护、元件库、E01 编辑与 SPF 依赖变更。保留 E01 的拓扑重建，再执行端口绑定和同源直段重连。原始工艺资料仍在受控环境。
- Rust 库 8361 项通过、0 失败、135 项默认忽略。Clippy 两个配置均完成，警告分别为 707 和 1107 条。SPPID 脚本 764 项、界面脚本 594 项通过。格式、架构和设计令牌通过，路径依赖重新核对一致。
- 本版重跑 93 幅双格式两轮，372 次转换。每轮每格式 465 件和 22,341 条图模绑定，同格式复跑一致。8 组反画及 11 幅重点图通过重复性核验。桌面控件回放与 CLI 按 60 幅名单核对，300 件逐字节一致。33 幅重号拦截。9 个对象的逐侧记录与修复版一致。
- 重号受阻的四条流程和待工艺确认的六条流程均保留。[逐项记录及复验条件](../../handoff/issue-264/network-production.md)继续适用。未将技术检查作为工程签核。

<a id="b1-189-20261220"></a>

## #189 · B1 离线 SPF 版本清点（2026-12-20）

- **候选与范围**　[领取会话](https://github.com/happyrust/pid-cad/issues/189#issuecomment-7891355784) `B1-189-20261220173629Z`，`codex/export-b1-189` 基线 `1ea58e991`。按 #195 使用 PIDREF-01 的 SQ4 和 SQ5，核对 #184 的锁定表。未重查 SQ3、占用虚拟机或连接现场。[脱敏版本清单和逐项复跑条件](../../handoff/issue-189/README.md)
- **清单守恒**　正式两轮各核对 SQ5 来源目录 1,938 和 7,394 条，选取 157 和 448 条。四个范围外符号文件存在文件名空格差异，逐个核得内容相同。SQ4 取 2 份说明、2 个外包、10 个外包成员、7 个安装或补丁包及其 2,236 个成员中的 541 个相关项，共 562 条。合计 1,167 条，去重 795 份。仅列目或排除的项目有独立记录，未作为通过项。
- **正向复核**　每轮 613 份输入前后核对，Python 与 PowerShell 独立复算摘要。7-Zip 与 Windows Installer 只读接口、SetupAPI 独立核验 548 个包及成员。PE 头与 PEReader 复查 432 个文件，原生 224、托管 208。37 个采集 PE 的清单显示版与文件一致，14 个显示版与固定版有差异，3 个资源 DLL 没有固定版。lxml 与 XmlReader 复核 391 个 XML 类文件。76 份 PDF 共 42 种内容，两种解析器的封面版号标记集合全部一致，其中 2 种仅提取顺序有别。
- **结论与反例**　SQ4 两个客户端各自的 3 份 `04.02.17.01` 定义配 SQ5 工程 Map 均命中 4/4。SQ5 同名主映射 8 份 4 种，命中 3 份，SQ4 补丁内另有 1 份异版。工具采集版 `7.1.0.353`、HF32 `7.1.0.456`、客户端产品版 `10.00.31.0023`、工程 Map 表头 `10.00.36.0023` 分列。拒绝旧版、异源同名、升级指令、缺组件及同版错组件。每轮正向 27/27、反例 18/18，失败 0、忽略 0。22 份报告与 1,366 份副本及中间文件两轮逐字节一致。没有据此认定现场生效。
- **复跑**　获准本机 B1 独立证据目录使用 Python 3.13.17、lxml 6.2.1、7-Zip 24.08、PowerShell 7.7.0 及文档运行时 Python 3.12.14。分别执行 `pwsh -NoProfile -File Run.ps1 -Round pass1`、`pwsh -NoProfile -File Run.ps1 -Round pass2` 和 `python -B compare.py pass1 pass2`，均退出 0。两轮的 scan、Review、IndependentCab、pages、audit 各退出 0。新一轮必须换目录。试跑曾发现附属 ZIP 目录兼容问题，正式两轮以 7-Zip 复核 7 个附属包均通过。原始路径、摘要、文件副本、复核脚本和命令日志仅留本机。
- **未验与回退**　现场 E1–E4 为 0/4 已核，#183、#185 和甲方管理员补工程资源路径、实际定义、加载模块及站点设置，#184 独立复核。#189 保持 OPEN。仓库仅改文档，库测试、双 Clippy、新增格式、架构、SPPID pytest 六项代码门禁不适用，未运行且不计通过。若证据失效则撤回本轮结论，保留旧记录并用新输入另起双轮，无现场配置需要回退。

<a id="b1-189-20261221"></a>

## #189 · 工厂注册与文件发布条件复验（2026-12-21）

- **判定**　延续[原会话领取](https://github.com/happyrust/pid-cad/issues/189#issuecomment-7891355784)，基线 `d730900b8`，回合 `B1-189-20261221121203Z`。[实测、判据和现场交接](../../handoff/issue-189/file-mode.md)。离线复核通过，原厂文件发布 0/2，E1–E4 仍为 0/4，保持 OPEN。
- **来源**　只读核对 SQ3 内配置和映射、SQ4 安装介质与步骤及 SQ5 帮助、采集件，沿用 #281 双包清单和 #184 锁定值。每包 82 条符合四表行数和主键约束。站点和签名五项在 XML 为空串，EXP 为 NULL。仅比较缺值时归一，工厂设置仍有 SPFMapFile 和 LastBackup 两处差异。仅 EXP 见工程管理映射位置。两包的 P&ID 主映射均命中离线锁定值。没有访问配置所指共享。
- **试跑与修正**　既有 EXP 读取器拒绝 VALUE 字符集，保留原限制。仓库外复核按类型分别读取，再以表字段顺序和原始字节独立核验。验收判据曾漏拒带尾部空格的重复日志号，补正并重新复验。PowerShell 5.1 子进程缺 Get-FileHash 时改用 .NET 流摘要接口。目录冲突后改为仅接受刚冻结的目录，失败试跑不计入正式分母。
- **双轮**　Python 3.12.14、lxml、python-docx、7-Zip、Windows Installer 只读接口及 PowerShell 5.1 和 7.7。分别运行 `pwsh -NoProfile -NonInteractive -File take.ps1 -Name check01` 和 `-Name check02`，均退出 0。每轮冻结、配置、独立检查、反例、XML 配对、工具测试及回读分别退出 0。现场检查 `freeze.py site` 均退出 2，条件不足。`python -B compare.py check01 check02` 退出 0。
- **计数**　每轮固定 43 项输入和检查程序，独立复核 39/39，判据反例 77/77、XML 和回执反例 21/21，另有合成正例 2 项，仅验证检查逻辑。两个 PowerShell 版本分别核对 6 份配置并拒绝 6 个异常输入。离线失败 0、忽略 0。两轮 18 个文件含 10 份报告逐字节一致。
- **阻塞与回退**　[#185 只读交接](https://github.com/happyrust/pid-cad/issues/185#issuecomment-7908936663)有列图和联通记录，双轮冻结时的现场表有 16 个待核字段。[A 线随后交接的只读实测](https://github.com/happyrust/pid-cad/issues/185#issuecomment-7912562896)已由两种方法复核，确认 Drawing Manager 为 2014 R1 HF14（7.1.0.353）。该项单列，不回填旧表，独立编辑器和发布插件版本仍未验。由 A 线、管理员和 DBA 核实隔离和同批恢复，再验证来宾注册、有效组件和本地文件发布。仓库仅改文档，库测试、双 Clippy、Rust 增量格式、架构及 SPPID 全套 pytest 未跑、不计通过。换版后保留原始材料另起双轮。本轮未操作虚拟机、安装、注册或调用发布，无现场配置需要恢复。

## #190 · 同版 Schema 和工程 Map 离线复算

- B-184 基线 `1ea58e991`，pid-parse `b89a1ee86`。按 [#189 交接](https://github.com/happyrust/pid-cad/issues/189#issuecomment-7891835003) 核对 SQ4 目标三件和 SQ3 两份工程 Map，4/4 命中。SQ5 的工程候选同内容，旧定义与同名工作站映射排除。现场启用情况 0/4，待 A 线及甲方核准。
- 先红后绿。首轮 3 败 1 过，旧逻辑接受多父链、循环与空链。补入无效类型、重复映射、错误版本、必需接口、单位和完整文件流程。真实复跑曾发现变量名复用导致全局定义访问失败，已修正，完整文件回归通过。
- 两轮 `owner_schema_check.py` 各返回 1，10 份报告全部逐字节一致。94 对样本中 114 个枚举值可核实，58 条链、87 个不同节点、77 条相邻边、58 组全局关系端点，单组件缺 1 组。21 类、15 种关系、237 个变体、284 组接口、131 个必需接口及 184 组字段已复核。
- 1,921 条正向枚举及单位边对应 1,499 个不同目标。1,809 条边通过两份定义的类型检查。112 个目标两侧均缺，其中 50 个可追至正向属性路径，62 个无此路径。未在历史发布值中直接观察到它们，保持阻断。另列 218 条未直接命中全局接口的属性路径，待核处理条件。
- 两轮 `owner_map_review.py` 各返回 0，16 份报告全部逐字节一致。92 对 PID 字节匹配，另 2 对诊断。8,203 组工艺点与挂接、9,534 次类型观察无异常。独立方法核对 107,313 次发布枚举取值、6,891 次特殊件属性及两项各 94 次的图纸常量。
- 复跑、输入约束与未验项见[离线操作说明](../../handoff/issue-190/offline-audit.md)。本次只修改核对器和合成测试。回退可单独撤销本提交，保留私有输入及报告，导出器与依赖锁定不变。父单 #184 统一记录候选质量门禁。#190 仍 OPEN。

## #191 · 发布身份与关系逐图复算

- 在 #190 本地提交 `43aac1cea` 上接续，沿用依赖 `b89a1ee86`。合成反例先红后绿，覆盖共享身份下同名歧义、端点变化掩盖关系标识、生成角色错配、空值及敏感字段。新增逐项账本、匹配子集、候选身份来源和 Meta 字段汇总，不改写出逻辑。
- SQ2 当前完整 94 对，SQ3 两份备份匹配 92 对。历史原目录 93 对可比，原始损坏件未获得，本轮未重签。两轮 `owner_reconcile.py` 退出 1。独立遍历原始关系及端点复核，94 对严格 19,026 项，92 对 18,180 项，另两对 846 项。5,395 条按名定位的对应挂接身份全部变化，成员与附加属性差异均为 0。未抵扣、未增加豁免。
- 两轮 4,118 个候选管线身份和 564 个 Meta 身份角色可复算，历史标识均未命中。94 份 Meta 各 12 个字段差异，含日期和路径。Data 内容 2/94 相同，Meta 与双文件字节均 0/94 相同。独立复核方法、报告字段与现场条件见[发布身份复核](../../handoff/issue-191/README.md)。
- 保留 #189 的现场缺项与 #190 的映射未知项。未获同图重发、升版和原厂实际执行证据，#191 OPEN。撤销本提交可恢复原诊断输出，已冻结的本机报告保留。组合门禁与候选回执见 #184。

## #184 · B 线自主发布双轮复核与交接

- [会话登记](https://github.com/happyrust/pid-cad/issues/184#issuecomment-7892350726)。B-184 起点 `1ea58e991`，#190 `43aac1cea`、#191 `e4cb7f062`，锁定正式依赖 `b89a1ee86`。工作树与依赖的生产代码、资源和锁文件没有变化。仅修改核对器、合成测试及文档，未合并、推送、发布或对外投递。
- 输入按 PIDREF-01 的 SQ1、SQ2、SQ3、SQ4、SQ5 复核。两份备份图集和工程 Map 一致，配置按 [#189](https://github.com/happyrust/pid-cad/issues/189#issuecomment-7891835003) 复核。381 份锁定输入复查无变化。路径依赖先识别联接，记录真实目标并在构建后同时核对联接与内容，iced 584 件、cryoglyph 26 件均一致。
- 两轮 CLI 与平台 `PIDBACKUPEXPORT` 真实命令各 94 张，显式 v2 每轮 188 份 XML 逐字节相同。默认、v1、v2 各自轮间 188/188 一致。每轮 14 张单图与整包 28/28 相同，8 组错误配置与 6 组错版定义均拒绝，出口无有效残件。损坏备份单跑通过。两轮增量校验各退出 0，原始历史身份严格核对各退出 1。现场与离线分开记账。
- 94 对扩展口径保留 19,026 个严格事件，92 对匹配子集 18,180 个。每图 Meta 12 项差异。按名诊断为 0，未豁免。当前 R024 可读，历史原始 93 对可比的完整证据链缺失。另选 SQ2 的 12 张非空 DXF 补验，双轮各 24 份 XML 格式通过且逐件一致，不能替代原始 L01–L12。旧配置格式偏差、21 项叶级、2,372 次厂区自增仪表类型跳过及 799 次扩展值省略单列。详见[交接与复跑](../../handoff/issue-184/integration-handoff.md)。
- `cargo test --offline --locked --lib` 双轮均为 8,361 通过、0 失败、135 默认忽略，两轮忽略名单相同。135 项逐项分类留在本机，发布相关 7 项另跑，含两项备份测试、实图名称与直径、单图回读、全集格式、类变体及发布性能。其中后五项均以独立测试程序复验两轮通过。名称审计记录仪表 5,157/5,184，设备 344/347，管线标准写法 3,243/4,118，公称直径 19,671/19,671。测试通过不代表名称已全部复原。
- `cargo clippy --offline --locked --lib` 及追加 `--profile test` 均退出 0，平台保留 707 / 1,107 条警告。诊断按同工具链日志留档。相对起点无 Rust 文件变化，`scripts/fmt-newhunks.ps1` 无适用文件。两轮 `python scripts/arch_check.py report` 退出 0，33 对上行依赖、183 文件，与基线相同。补齐本地 PyMuPDF、Pillow 后 `python -B -m pytest scripts/sppid` 最终两轮各 798 过，0 失败、0 跳过，退出 0。B 线定向 101 过，5 个 Python 文件 Ruff 检查通过。
- 配套 CLI 从同一提交的源码副本离线构建。依赖公共缓存曾缺失，按锁文件预取后离线复验。LFS 示例对象缺件，验证副本保留原指针，未改变产品代码。库、CLI 和发布相关集成用例合计 1,814 过，0 失败，2 个默认忽略的 A01 MDF 手工探针单列，缺独立夹具不得计为实测通过。
- 阻塞与复跑条件见 [#190 记录](https://github.com/happyrust/pid-cad/issues/190#issuecomment-7892923714)、[#191 记录](https://github.com/happyrust/pid-cad/issues/191#issuecomment-7894176337)。#189 现场配置、#190 未解析目标、#191 原厂实际发布、#188 受管试开与 #192 外部接收均在原单。待同版原厂证据齐备，再由 G 线及协调线交叉验收。回退先撤交接文档，再逆序撤销本地两次核对器提交，私有证据保留。#184 OPEN。

## #184 · 原图正向交付与位号专项复验

- [目标](https://github.com/happyrust/pid-cad/issues/184#issuecomment-7911736434)及[阶段进度](https://github.com/happyrust/pid-cad/issues/184#issuecomment-7914749959)。沿用工作树 B-184，上一提交 `b58e0e47b`，配套 pid-parse `b89a1ee86`。本次只改正向发布压力、离线核验器、合成测试与说明。详见[验收条件及复跑](../../handoff/issue-184/forward-acceptance.md)。历史认可与本次自主文件接收分别记账。#184 OPEN。
- 按 PIDREF-01 使用 SQ1 首图、SQ2 原图及对照件、SQ3 隔离备份、SQ4 已核配置线索及 SQ5 原生资料的既有对账结论。参考件只供生成后的独立核查。SQ4 未作为生成输入，SQ5 不作自动配对答案。沿用 #282 的封存分幅与 `fc64a358e` 配对，另读 `3b6354697`。89 幅登记号一致、3 幅连字符差异、1 幅冲突。88 幅有独立候选、4 幅共享，签发版次仍待核。无用户位号表、外部属性或历史模型回填。
- 先红后绿。旧版漏写 56 处 SP 线索，排除复合文本 1 处，封存 55 个明确预期，首图另 1 个。首次 Rust 定向 2 败、2 过，修复后通过。首图副本叠加可见多行文字仍误取压力，增加排歧后 5 项定向均通过。Python 初始缺核验器，继而复现失败回执、非有限数、跳过清单为空值或空对象等问题。增加严格判断后定向 43 过。每轮 10 种改标及 3 种多行文字变体、两组各 13 个坏件或回执反例全部按预期处理。没有把同项目变体计作新项目盲测。
- 同版从 4 份 DWG 重拆 104 幅，加独立首图。受限进程仅 XML 及加空白模板双写 PID 两种模式各 105 组、各两轮，共 420 路。初次第 4 批结束探查一件返回文件不存在，未按拒绝访问验收，旧总控退出 1。另行固定参考目录与文件内容再连跑完整四批，每批开始及结束均有 485 或 484 项禁止读取，读入成功 0，访问探查、清单和内容复核通过，临时配置已清理。四批均生成 105 组并回读。每轮全体 23,923 条绑定。工艺 93 幅每轮 42,460 个业务对象、35,714 条业务关系、22,341 条图模绑定。两路线业务签名一致。表示标识随空白模板而变，仅写 XML 与双写的 93 份 Data 字节不同，Meta 一致。
- 另用通用资源跑首图和 93 幅工艺的 DWG 及派生 DXF 各两轮，376 路退出 0，每轮 940 份五件产物独立回读，同格式轮间相同。两格式 Data、Meta、覆盖报告一致，10 份 PID 与其中 2 份 PDF 字节差异转 #252。相对修复前同格式，43 幅工艺 Data 增加 55 处明确压力，首图另增 1 处。移除新增值后逐项核对 Data，其他内容一致，PID 和 Meta 原字节未变。原厂历史压力可比 32 项均数值与单位相同，含 4 项版本或图号写法需核。另 20 项空值、2 项无同名、1 项无配对。未据旧件补值。
- 每轮按 9 个业务类非空名称统计 9,517 次，阀门及管件 2,991、在线仪表及控制阀 647、仪表 2,326、控制功能 1,684、管线 1,869。设备 23 个均无名。全量两轮退出 1。41 幅待核，33 幅 126 组同类同号涉及 268 个对象，12 幅 23 个无名设备，4 幅 5 条无管段管线，6 幅 7 处压力或类别缺证，图幅可重叠。另 52 幅版次空、1,728 项无直接口径。初次打包提前读取第二轮反例而中止。调整复验顺序后，先确认两轮反例一致，再分别从两轮的同格式结果复制全量和子集逐件复验。52 幅专项子集两轮退出 0，4,438 条位号、10,580 条绑定、23 项已取压力，30 幅缺版次、790 项无直接口径。只按 DWG 同轮打包 156 件，已核对包内清单和逐件摘要，仅供内部复核。
- 追溯分幅模型空间 32,412 条 TEXT 或 MTEXT。导出回查 9,035 条有单个候选位置，482 条有多个，含共享候选和方向异常共 576 条待核。原图反查 10,037 处文字样式，其中 9,066 处同图同名或管号单位归一后匹配，60 处仅去除分隔符后匹配，911 处未见同名。另有 17 幅 40 条邻近设备名称的位号线索，与无号宿主图幅不重叠。上述两类共 951 处与 94 套历史候选事后比对，602 处在未触发配对或版本提示的候选上单一命中，优先复核，不能直接推为漏识或导入。52 幅子集仍有 138 条归属及 499 处反查线索。各项计数不可相加为错误数。
- 两轮另从 DWG 导出四类自动清单。每轮 186 份 XML 与隔离的仅 XML 路线逐件一致。清单 1,868 个管号均在 Data，Data 多出的 1 个为无管段。1,864 条已挂接管线的口径与等级与管号吻合。81 处管号样式未见同图同名，66 处在历史候选有同名管线，清单也未命中。1,184 条无直接口径的对象在自动阀门清单有管段口径线索，不能推作元件口径。优先交 #240、#242、#251 核识别、归属和管段，#257 核重号，#249 核图号版次，#282 复验范围与留出样本。#283 及协调线同版复验正式预检和两入口。
- 最终同版 `cargo test --offline --locked --lib` 各 8,366 过、0 败、135 默认忽略，8,501 项状态完全一致。忽略项另存本地清单，相关 7 项各两轮通过，包括真实备份正常和损坏图、名称口径、严格回读、全集格式、性能和类变体，其余 128 项未计通过。两轮 `cargo clippy --offline --locked --lib` 及追加 `--profile test` 退出 0，707 / 1,107 条既有警告，按消息和文件无新增。两个 Rust 文件 `scripts/fmt-newhunks.ps1` 新增偏差 0。两轮 `python scripts/arch_check.py report` 均为 33 对、183 文件，退出 0。两轮 `python -B -m pytest scripts/sppid` 各 841 过，0 失败、0 跳过。两个新脚本 Ruff 及格式检查通过。平台首轮因缺 Beautiful Soup 跳过一组，独立目录补足后 594 过，令牌 37 项同步。构建前后 iced 584 件及 cryoglyph 26 件未变。
- #189 现场生效配置、#190 目标解析、#191 原厂身份与升版、#188 受管试开和 #192 授权发布及接收仍待验。旧的严格身份差异没有豁免。换版后从冻结输入和双向应交清单重跑，全部适用项有据处理并获得独立回执方可签发。未合并、推送、送测或修改正式应用。回退只撤本次 #184 原子提交，保留私有证据及其余工作树。

## #184 · 94 幅工艺范围与实际发布值核查

[本轮登记](https://github.com/happyrust/pid-cad/issues/184#issuecomment-7922808534) · [#282 范围确认](https://github.com/happyrust/pid-cad/issues/282#issuecomment-7922931577) · [上一轮记录](https://github.com/happyrust/pid-cad/issues/184#issuecomment-7918584442)

- 生产候选 `f4de73888`、pid-parse `b89a1ee86` 不变。按 D282-07 `04287b18b` 的 process-scope.csv 逐幅取纳入项，保留全部 104 幅和原 93 幅读数。纳入原 93 幅及新增工艺流程图共 94 幅。另 4 幅图例、3 幅平衡表、3 幅工艺原理流程图无需智能化，不计通过。首图单列。历史 94 套材料与当前源图范围分开，不能按数量一一配对。
- 复用同一版本原 93 幅封存文件。新增图先固定原图文字、句柄及定位，再从原图和派生 DXF 各生成两轮五件。两格式各两轮 376 组均逐件回读，每格式每轮 470 件、42,470 个业务对象、35,720 条业务关系、22,348 条绑定、跳过 0。Data、Meta 与受限双写结果一致。跨格式 10 份 PID、2 份 PDF 保留字节差异。用 `forward_publish_review.py` 对新清单两轮 DWG 复验均退出 1，报告逐字节相同。每轮 5 组缺图、重名、空清单、删除新增图或首图替换的反例均退出 2，无有效报告。
- 全量 52 幅通过本地专项、42 幅待核。原 41 幅有 126 组同类同号、23 个无名设备、5 条无管段管线和 7 处压力或类别待核。新增图 7 条图模绑定、0 个带位号业务对象，按现有规则拦截。冻结正向结果后，按对应历史候选逐字回查，4 个机械设备和 3 个容器的名称共对应原图 13 处文字。另一管道元件的名称仅为一位数字，同图出现一次，不足以确认独立位号，另列弱线索。保留句柄，版本及真实归属由识别和独立复核专项核实。未据历史件补建对象。旧 52 幅内审包 156 件与当前名单及文件逐一核实，仍有 309 处优先线索。全批仍有 10 幅缺标题、52 幅缺版次、1,728 条无直接口径。
- #190 复核使用 SQ3 两份备份中相同的工程 Map 和 SQ4 锁定定义。112 个缺失目标中，62 个无直接正向属性路径，50 个可追溯至 30 组不同的发布类、属性及接口组合。本批 Data 和 Meta 未见这些目标的直接值，相关字段也未查到非空写入，保留缺项。实际 Data 有 35 个不同的枚举值，77,708 次取值，50 种类、接口、字段、值组合。8 个未直接命中枚举映射边的值可在类变体表和历史相同字段找到。按字段作用域分别从列表根向下和从值向上复核全局及组件定义。初查把层级关系方向用反，已按 #190 的基表指向层级更正，并用已有单路径判断交叉核对。两种方向及两套定义均能覆盖全部取值。这里只验证值在字段允许范围内，不推定现场处理器、类别选择或签发版次正确。
- 资料来源按 PIDREF-01 复核。SQ1 首图已去掉重复制件，SQ2 为源图及后验对照，SQ3、SQ4 仅用于发布规则复算，SQ5 沿用 #282 的原生版本核对，均未回填识别。私有原文、位置、原始文件和摘要留本机。仅增补文档，未改生产程序或测试，未重跑六项代码门禁，同源码前次记录单独保留。未推送或送测。
- #240、#242、#251 核对象与管段，#257 核重号，#249 核身份和图签。#188、#189 受管试开与生效配置、#190 未解目标、#191 独立发布身份差异、#192 授权接收与重发升版均保留。新候选按 94 幅清单双轮复验，正式名单和两入口由 #283、#230、#231 同版核实。回退只撤本次文档增补。#184 OPEN。

## 2026-12-21 · [#282 专项 D 配对样本及独立核验](https://github.com/happyrust/pid-cad/issues/282)

执行基线 `1ea58e991`，工作树 `codex/export-d-282`，会话 D282-01。[本轮复跑与证据说明](../../evidence/2026-12-21-issue-282/README.md)附[逐幅结果](../../evidence/2026-12-21-issue-282/sheets.csv)及[独立参考清单](../../evidence/2026-12-21-issue-282/references.csv)。仅改独立核验脚本、测试和脱敏资料。

- 开工先冻结 SQ1、SQ2、SQ3 共 485 项并与共享清单逐件核对。首图 PID 两份同字节，SQ1 的两份 DXF 分为原始候选和单独的原厂导出。SQ5 原生件按文档身份单列。SQ4 的生效发布配置不在 D 线裁决范围。备份两包均为 94 个工程 PID、12 个模板、728 个符号。工程 PID 两包匹配 92/94，三方同字节 88/94。6 份异版和历史 R024 各自隔离。4 份空对照 DXF 另计。
- 先红后绿。专项首次缺少核验模块，pytest 退出 2。跨轮错配、属性编号变化、错误属性区、编号 PSMcluster、删除关系、临时路径及数量字段覆盖均有失败记录，随后定向验证通过。原厂旧探针无法取出文档属性的失败留存。按用户属性字典独立读取后，94 份 PID 各自找到唯一原生身份。两轮 46,402 条表示，40,513 条严格匹配，5,400 条指向有直接关系的另一对象，431 条指向文档外对象，58 条图形未核。只有严格匹配项计入确认。
- 两次独立枚举、分幅、编号重排复核和工艺筛选一致，4 份 DWG、104 幅、93 幅工艺候选、94 套原厂参考分别守恒。69 幅各有单独候选，4 幅共用两套，20 幅未配定。11 幅非工艺范围待批。开发仅用合成数据，整组保留原图和变体。历史接触范围无法证明，不计正式盲测。
- 双轮均执行 210 路，208 路各 5 件共 1,040 件。首图 DWG、DXF 各 75 条绑定。每轮 47,692 条绑定，70,802 条文字。两轮同格式逐件一致，跨格式 10 幅 PID、其中 2 幅 PDF 有字节差异，Data、Meta、Coverage 一致。两轮分别有 3 幅平衡表每路跳过 5 项，F04-S001 两路缺字失败且无残件。初次回读失败消息有两条跨轮差异，定位到随机暂存目录，保留原始摘要后业务结果跨轮无差异。生成和回读均退出 1，配对、参考和原厂绑定退出 1。两次各用隔离副本做 14 个反例，全部拒绝，退出 0。
- 门禁及复核。最初给通用库测试传入了仅供实图测试使用的模板包环境变量，`cargo test --offline --locked --lib` 退出 101，8,360 过、1 败、135 忽略。相同程序对照试验中，仅模板包和模板加符号两种环境均复现 `bind_roundtrip_library_revision_and_source_guard` 的预检失败，不传模板包的两种环境通过。标准环境用同一测试程序全量重跑和 Cargo 原命令重跑均为 8,361 过、0 败、135 默认忽略，退出 0。两个等待辅助程序超时后已在真实库程序就绪时重新执行。忽略项全名单留本机，其中 9 项分 10 次补跑全部通过，核对 188 份原厂 XML 零违规。另 126 项属其他界面、工程写入和独立模块，不作为本单已验。
- `cargo clippy --offline --locked --lib` 及加 `--profile test` 均退出 0，主包 707 / 1,107 条警告，与同线记录一致。未更改 Rust 文件，`scripts/fmt-newhunks.ps1` 适用文件 0。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，前后报告逐字相同。`python -m pytest scripts/sppid` 选择锁定的配对工作区，844 过、0 败、0 跳过，专项单跑 80 过，均退出 0。原件与原生 PID、候选、输出清单、依赖及反例均已回读。
- 本单保持 OPEN。#249 对接版本和图幅裁决，#281 复核原厂对象，#184 核对发布依据，#246 与 #252 跟踪缺字和跨格式差异，#283 复核模板环境预检反例。尚无有效历史盲测隔离证明。需以同版获准材料重放，人工疑点不得自动放行。回退仅撤销本单独立提交，私有证据留存。未推送、未发布、未对外投递。

## 2026-12-21 · [#282 专项 D 第二轮独立核验](https://github.com/happyrust/pid-cad/issues/282)

D282-02 在 `codex/export-d-282` 从 `9f209dfcb` 继续。[结论、判据及复跑步骤](../../evidence/2026-12-21-issue-282/followup.md)附[图幅](../../evidence/2026-12-21-issue-282/round2-sheets.csv)及[原厂参考](../../evidence/2026-12-21-issue-282/round2-references.csv)两表。首轮交接与正式报告保留。仅涉及独立工具、合成测试和脱敏记录。

- 先红后绿。首次收集因缺模块退出 2。关系方向 4 项、角色 2 项、反向遗漏与跨页登记 4 项、收件筛查 8 项、版次及收件入口 2 项、清单完整性与修订标记等 10 项分别先失败。最后一组有 1 项合成测试引用作用域外函数，首次全套 901 过、1 败，已修正测试数据。修复后 `python -m pytest -q scripts/sppid/test_reconcile282.py` 58 过，连同首轮专项共 138 过，退出 0。真实样本隔离副本每轮 18 组反例，两轮全部拒绝或标记，控制脚本退出 0。
- SQ1 至 SQ3 共 485 件，SQ5 核对 94 份原生 PID。未在 D 线执行 SQ4 发布。首图两份 PID 同字节，来源和签发版待证。4 份原图 104 幅，93 幅工艺中 89 幅图号相同、3 幅仅差连字符、1 幅冲突。88 幅有单独候选，4 幅共享两套，反向 90 套有候选、4 套没有。11 幅待核范围，零项自动批准。94 份登记版本、修订均空，历史 59,620 行未给出修订号。
- 两轮 `python -B scripts/sppid/reconcile282.py` 分别退出 1，报告逐字节一致。46,402 条正向中直接 40,513、支点 5,400、跨页对端 431、缺活图形 58。10,444 条反向和 58 条缺失逐件逐号与 E 线相符，另列 2 条区域分界。两轮原生索引各 92 份该项通过，R026、R036 各 1 处悬空。六套异版、历史 R024、四份空 DXF 分列隔离。
- 对原两轮生成成果完整执行 `pair282.py verify` 两次，每次 420 路，退出 1。新报告与首轮正式报告一致，同格式跨轮不稳定项 0。每个生成轮次 208 路成功、1,040 件、47,692 条绑定。缺字 1 幅两路失败、3 幅两路有跳过，跨格式 10 幅 PID 及其中 2 幅 PDF 字节不同。未用程序复验通过替代上述实图结果。
- 复用首轮工具链与锁定的解析器，三个路径依赖 3,578 件无漂移。`cargo test --offline --locked --lib` 8,361 过、0 败、135 默认忽略，相关 9 项分 10 次单跑通过，188 份 XML 零违规，余 126 项范围沿用首轮，均未计为通过。标准库测试未注入模板变量，首轮环境反例留 #283。`cargo clippy --offline --locked --lib` 及加 `--profile test` 均退出 0，主包警告 707 和 1,107，较基线未新增。Rust 文件变更 0，`scripts/fmt-newhunks.ps1` 无适用文件。后续仅改 Python 及资料。
- `python scripts/arch_check.py report` 退出 0，33 对、183 文件，前后逐字相同。`python -m pytest scripts/sppid` 中间 877 过、892 过，最终 902 过、0 败、0 跳过，退出 0。两份新增脚本 Ruff 检查通过。双轮回读、反例和对照脚本的退出 0 仅说明读数复现。
- 仍为 OPEN。工程方与 #249 核签发版、首图来源、图号和范围，#281、#184 复核原厂证据，#246、#252 处理缺字和差异。未提供历史盲测隔离证据或合格新留出集。新收件入口仅筛除已知字节副本。变更后另目录双轮复验。回退只撤销本轮 D 线提交，旧证据不动。未推送、未对外送测。

## 2026-12-21 · [#282 第三轮独立正向核验](https://github.com/happyrust/pid-cad/issues/282)

D282-03 从 `fc64a358e` 继续。仅改独立验收脚本、合成测试及脱敏记录。[正向隔离、命令和读数](../../evidence/2026-12-21-issue-282/forward.md)附[首图与逐幅读数](../../evidence/2026-12-21-issue-282/forward-sheets.csv)。未改生产识别、写出或其他工作树。

- 先红后绿。缺模块退出 2，首批 38 项通过。补充日期误判、范围及复用回执 3 项先失败，修复后 41 项通过。图签、状态与错轮 10 项先失败，最终 51 项通过。两轮各 16 个真实副本反例全部拦截，原样对照通过。早期辅助程序用原厂属性编码读取生成件及按 XML 空白比较删关系样本时各有失败，改用实际字典与重读后的属性和结构复核，未更改生成件。
- SQ1 至 SQ3 的 485 件、SQ5 的 94 份原生 PID、独立工具和运行清单均回读。未将 SQ4 作为输入。原始 DWG 独立分幅两次，4 份 104 幅，93 工艺，11 其他，Pilot 另列。隔离环境分别执行 XML、双写及出图三路线两轮共 630 路。每轮前两路线 105 组全部生成，出图 104 组，F04-S001 缺字失败无残件。首图加全图每轮 23,923 条绑定，工艺 22,341 条。两轮各路线稳定，业务对象、属性和关系一致。93 幅工艺的报告没有跳项，另有未映射 513 次图块和 3,301 次几何形状。
- 两次执行 `python -B scripts/sppid/forward282.py` 复核六批，均退出 1，保留 9 幅工艺标题缺失、3 幅平衡表跳过、1 幅图例出图失败。独立读取原始图签、OLE 活图形、XML 及 376 份参考 PID 的内部保存记录。两套全集件、四套原生件较晚保存。时间顺序不作为签发依据。扫描原图有两幅人工转绘来源，未混入 DWG 成绩。
- `python -m pytest scripts/sppid` 中间 940 过，最终 953 过、0 败、0 跳过。Ruff 检查和格式检查均通过。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，与基线一致。Rust 和 Cargo 输入本轮无差异，增量格式适用文件 0。复用 D282-02 的库测试及双 Clippy 读数，未重报为新编译。库测试 8,361 过、135 默认忽略，相关 9 项分 10 次补跑全过。双 Clippy 707 / 1,107 条警告。
- 正向识别不读人工答案，写 PID 仍需空白模板。无外部符号库的显示有差异。未进行原厂试开、发布或外送。#282 保持 OPEN。后续由识别线核图块属性、符号和跳项，#246 核字符，#249 核范围及版本，独立新图待后续提供。变更后另目录双轮复验。回退只撤销本次 D 线提交。

## 2026-12-21 · [#282 图签位置和历史依据独立复验](https://github.com/happyrust/pid-cad/issues/282)

D282-05 接续计划 `a7df78fbe`，复用 `36708e5ec` 封存的正向结果。[独立方法及命令](../../evidence/2026-12-21-issue-282/title-audit.md)与[93 幅清单](../../evidence/2026-12-21-issue-282/title-checks.csv)仅含脱敏读数。未修改生产识别、其他工作树或原件。

- 先复核 SQ1 至 SQ3 的 485 项、SQ5 的 94 份原生 PID，SQ4 未参与识别。两份首图 PID 内容及文档身份相同，各自来源及工程版次仍需确认。R001、R002 的备份异版保留隔离。另一批历史清单按名称及摘要能对上当前 94 套 282 份 PID、Data 和 Meta，R024 当前件一致，未证明损坏旧件至替换件的完整链。94 份 Meta 的版本日期只有一个取值，R091 原生件保存晚于该日。
- 新测试先因缺少模块退出 2，补实现后 21 项通过。对两套原图派生文件分别执行 `title282.py`，各退出 1，报告逐字节相同。93 幅中 30 幅原文一致，54 幅的上下两行均在原图图签定位，9 幅源标题为 ATTRIB，覆盖报告缺失。另用原图文字最近邻复查，93 项相符。两轮各 811 次反例和持续缺失检查，均拒绝或标记，零误放。首次整理本地定位清单指错缺字记录目录，改为第二轮定位并与第三轮两份失败记录核实，已完整回读。
- 原 630 路的 2,510 份产物和交付压缩包 531 个条目完整回读，没有重做转换。上轮 9 幅标题、3 幅共 15 个跳过项和 1 幅 PDF 缺字未消除。当前工艺图签确认数不代表工程签发数。本批 104 幅、93 工艺候选和 94 套参考件口径不变。
- `python -m pytest scripts/sppid` 974 过，0 败，0 跳过。Ruff 和格式检查通过。架构报告 33 对、183 文件，和原基线逐字一致。无 Rust、Cargo 或生产输入改动，新增 Rust 格式检查适用 0，沿用 D282-02 同源码库测试 8,361 过、135 默认忽略，相关 9 项分 10 次单跑通过，双 Clippy 707 / 1,107 条既有警告。未重新编译。
- #282 仍为 OPEN。D1、D2 的来源、版次和范围待签认，D3 等整改证据按同版复验，D4 缺合格事前隔离证明或新原图留出集。未试开、未外送、未推送。回退只撤销本次提交，保留原始证据。

## 2026-12-21 · [#282 首图副本、工艺范围及逐版证据](https://github.com/happyrust/pid-cad/issues/282)

D282-06 自 `3b6354697` 继续。[范围、版本及命令](../../evidence/2026-12-21-issue-282/process-scope.md)附[逐幅结果](../../evidence/2026-12-21-issue-282/process-scope.csv)。只改独立核验及输入清单。原图只读，保留所有历史版本，未改生产识别，未推送、未外送。

- 转绘人确认，首图历史副本是直接复制的同一 PID，已自行删除。旧清单严格核验先报 SQ1 漂移。新增显式迁移，须由独立旧清单核实删去的同名副本与保留件具有相同大小和内容摘要，其他变化继续拒绝。原 SQ1、SQ2、SQ3 共 485 项保留，新清单 7 + 475 + 2 = 484 项，禁用项仍为 467 个内容摘要。当前首图与 R045 图号、完整图名、图签日期和文档身份相符，DXF 来源角色保持分离。
- 两次 catalog 退出 0，references 与 reconcile282.py 各两次仍退出 1，当前 94 套对照、旧版归属核验结果一致。实际使用 SQ1、SQ2、SQ3 和 SQ5，未以 SQ4 或对照数据修正自动识别。范围工具首次试验期间修订了图名标点规则，两轮结果不同被拒绝，保留该次记录。固定版从两个独立分幅目录复验各 104 幅，scope282.py 均退出 1，结果逐字节一致。另用封存文字和导出件独立核对日期、标题与双向清单。
- 104 幅图签均找到完整日期，含旧规则漏读的逗号格式。原 93 幅工艺候选和 F03-S002 合计 94 幅，图号原样一致 90 幅、仅连字符差异 3 幅、冲突 1 幅，关联 91 套不同参考。46 幅参考图签日期相同，48 幅未取到对照日期。四来源中 88 套内容一致，另 6 套各保留两个内容版本。版本选择不以保存时间代替签认。R024 历史替换链和原有错版缺件继续隔离。
- 复用同版 630 路已封存成果，未重复生产转换。94 幅每轮 470 件、22,348 条绑定、无跳项，F03-S002 至 011 共 10 幅报告缺标题。3 幅工艺原理流程图另列，连同新增流程图各对两轮五件独立回读。4 幅图例、3 幅平衡表按确认无需智能化。保留 15 项跳过和 1 幅 PDF 缺字记录，不计为修复或通过。
- 先红后绿。副本迁移 22 项、范围与日期等 14 项、图名冲突 2 项、无效副本记录 1 项先失败，最终新增专项 47 项通过。两次真实副本反例各 15 组，拒绝 11 组，待核 4 组，零错误放行。`python -m pytest scripts/sppid` 1,021 过、0 败、0 跳过。Ruff 与格式检查通过。架构报告退出 0，33 对、183 文件，同基线。无 Rust、Cargo 或生产程序变化，Rust 增量格式适用文件 0，沿用同源码库测试 8,361 过、135 默认忽略，相关 9 项分 10 次单跑通过，双 Clippy 707 / 1,107 条既有警告。未重编译。
- 保持 OPEN。待明确 3 幅边界图的智能化范围、核准冲突与同版配对、复验未解决的工艺标题和其他必验项，并补独立留出证据。版本或范围变化须按新清单另目录重验。回退只撤销本次 D 线独立提交，保留旧快照，不恢复已删除的副本。

## 2026-12-21 · [#282 智能化范围确认与双轮复验](https://github.com/happyrust/pid-cad/issues/282)

D282-07 接续 `ef8bd41b7`。项目方确认 3 幅工艺原理流程图无需智能化。[范围依据与复验方法](../../evidence/2026-12-21-issue-282/process-scope.md)及[104 幅清单](../../evidence/2026-12-21-issue-282/process-scope.csv)只调整独立验收范围，未修改原图、生产识别或导出程序。

- 4 份 DWG 共 104 幅。原 93 幅工艺及自控流程图和 F03-S002 工艺流程图共 94 幅纳入。3 幅工艺原理流程图、4 幅图例和 3 幅平衡表共 10 幅排除，待定 0 幅。仅 F02-S009、F02-S010、F02-S017 三行变更。排除项不计为通过，保留原诊断。SQ1 至 SQ3 的 484 项和 SQ5 的 94 份原生 PID 复核无漂移。
- 先红后绿。范围测试先失败 3 项，修复后专项 48 项通过。按两套独立分幅目录分别运行 `scope282.py`，两次均退出 1，报告逐字节相同。独立按原图代号复核纳入及排除名单。两轮各对 104 幅原样核验，再对内存副本模拟缺行、错误归类及分类与标题矛盾，每轮 29 组均拦截。
- 复用 D282-03 封存的正向产物，未重跑生产转换。每轮 94 幅共 470 件逐件复核摘要，22,348 条绑定、42,470 个业务对象、35,720 条业务关系、跳过 0。原 93 幅、当前 94 幅及 94 套参考对照的结果与 D282-06 一致。排除项历史 15 个跳项和 1 幅图例 PDF 缺字仍留档。
- `python -m pytest scripts/sppid` 1,022 过、0 败、0 跳过，退出 0。Ruff 检查通过。默认 88 字符行宽与既有文件格式不合，新旧两版按 108 字符检查均通过。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，与基线逐字一致。Rust、Cargo 输入无改动，增量格式适用文件 0。沿用 D282-02 同源码库测试 8,361 过、135 默认忽略，相关 9 项分 10 次单跑全过，双 Clippy 707 / 1,107 条既有警告，本轮未重新编译。
- 保持 OPEN。F03-S002 至 F03-S011 的覆盖报告缺标题，图号冲突、异版和同版配对、原厂历史依据、带位号对象复核及独立留出验证仍待完成。相关修复由原专项负责，D 线收到同版候选后在新目录双轮复验。未推送、未外送。回退只撤销本次独立提交，旧证据和本机原件不变。

## 2026-12-22 · [#282 原图文字、同号版本与五件独立复验](https://github.com/happyrust/pid-cad/issues/282)

D282-08 从 `04287b18b` 继续。[验收依据和命令](../../evidence/2026-12-21-issue-282/witness.md)附[逐幅读数](../../evidence/2026-12-21-issue-282/witness-sheets.csv)。仅新增独立核验程序、合成测试和脱敏证据。未修改原图或生产程序。沿用 D282-03 的正向产物，未重新运行生产转换。

- 先红后绿。初始缺模块退出 2，首批 32 项通过。补模型与反例时 12 项失败。小批先发现 PDF 文件名和绑定列表类型假设错误，各补 1 个失败用例。后续毫米单位、项目号、来源和图形检查等先失败 11 项，补采集与关系检查再失败 5 项。最终专项 68 项通过。备份初查只读到外层，改为读取内层归档，SQ3 两份备份分别核回 94 份。SQ1 至 SQ3 484 项、SQ5 指定 94 份原生 PID 已核。SQ4 不参与。
- 4 份 DWG 共 104 幅，原 93 幅加普通工艺流程图 1 幅纳入，排除 10 幅。两套分幅各读 35,063 条文字并核对坐标。两组同号图各差 264 个右下图签图元，第一组另有 3 个图块展开后在框外。6 套异版按内容分别保留。58 幅版次待核，R024 旧替换链仍缺。
- `witness282.py collect` 两轮退出 0，诊断两轮退出 1，各自逐字节一致。每轮 470 件、22,348 条绑定、42,470 个业务对象、35,720 条业务关系、0 跳过。第二种方法再查两轮，每轮 20 组真件副本反例均拦截。6,085 处完整格式文字中 1,174 处无同名项。逐件追到参考 PID 活动绑定的优先项为 21 幅 104 组，暂未完成工程裁决。另 10 幅自动报告缺图名。未将未命中数当作漏识设备数。
- `python -m pytest scripts/sppid` 中间 1,069 和 1,084 项通过，最终 1,090 过、0 败、0 跳过，退出 0。Ruff 和 108 字符行宽格式检查通过。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，与 D282-02 基线相同。Rust 和 Cargo 输入无变化，增量格式适用 0。沿用同源码库测试 8,361 过、135 默认忽略，相关 9 项分 10 次单跑通过，双 Clippy 707 / 1,107 条既有警告。本轮未重编译。
- 保持 OPEN。工程方核配对及版本，D 线待同版候选复查图名、位号、必要属性、关系和预检。现有 104 幅均有开发验证记录，D4 仍需独立留出证据。未推送或外送，回退仅撤销本次提交，保留原件及旧证据。

## 2026-12-22 · [#282 新版图幅、规则和阀门独立复验](https://github.com/happyrust/pid-cad/issues/282)

D282-09 接续 `f0d9ebea3`。[本轮口径和复验方法](../../evidence/2026-12-21-issue-282/batch-rules.md)附[新版逐幅表](../../evidence/2026-12-21-issue-282/batch-sheets.csv)。仅作独立取证，未改生产识别、原件或其他工作树。图号采用原始 DWG。SQ2 指定手绘全集只作格式和可配项参考，未审核，其他历史件不用于定版。

- 新版 4 份 DWG 共 96 幅，92 幅纳入，4 幅图例只取规则。原重复 2 幅、平衡表 3 幅、原理图 3 幅已移除。旧版逐项保留。89 幅同号、2 幅仅连字符不同、1 幅登记笔误按确认处理。Word 与图例 621 条记录，按批次和释义去重 518。两轮来源提取退出 0，清单一致。
- 先红后绿。缺模块退出 2，先过 12 项。补图例布局和手绘比较等先失败 6 项，补来源、阀门图和别名等先失败 7 项。修正合成笔误位置、补齐缺失导入及生成件属性编码读取。补功能列和空白标注测试先失败 2 项，最终专项 42 项通过。分幅回执最初把整数当作列表，修正并重验，分幅各有 33 个警告计数。
- 两轮各 92 幅、460 件，逐件核对 PID、Data、Meta、覆盖报告和非空 PDF，图形和业务标识对应。出图前后的 PID 与两份 XML 字节一致。 每轮 41,719 个业务对象、35,093 条关系、21,965 条绑定。阀门候选 2,876 个，唯一同号 2,704 个。其中 503 个能追到不同管段，2,199 个连接未齐，另有同管段、多重各 1 个。第二方法双轮逐项复核一致，每轮 16 组控制检查通过。手绘不一致或未匹配项未作为自动失败。
- `python -m pytest scripts/sppid` 先后 1,123、1,128 项通过，最终 1,132 过、0 败、0 跳过，退出 0。Ruff 及 108 字符行宽格式检查通过。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，同基线。Rust 及 Cargo 输入未改，增量格式适用 0，沿用同源码库测试 8,361 过、135 默认忽略，相关 9 项分 10 次补跑全过，双 Clippy 707 / 1,107 条既有警告。本轮未重编译。
- 保持 OPEN。正向功能已跑通。自动端口、必要属性、10 幅自动报告图名及独立留出仍有缺口。操作系统访问隔离本次未重新取证。收到同版候选后另目录两轮独立复验。未推送、未外送工程资料。回退只撤销本次提交。

<a id="d282-r8"></a>

## 2026-12-29 · [#282 D3 端接复核](https://github.com/happyrust/pid-cad/issues/282#issuecomment-8178535374)

P1-1229-R8，共同参照 `f0a141d70`，专树父提交 `116690402`。[范围、独立遍历、反例和回退](../../evidence/2026-12-21-issue-282/p1-1229-r8.md)。OPEN，未签收。

- 原始失败。首次 41 败，含近端与远端重复占用漏报、单侧缺管线漏报各 1 项，另 38 项缺新增接口。首次回归 106 过、1 败，重复归属被额外计为缺失，修正后 226 过。补等量换绑对比后 228 过。再补远端所有者及分支类型变化的 2 项先败，保留各次日志。测试失败退出 1。
- 在本线离线 Python 环境，按批检查空间，`$env:PYTEST_DISABLE_PLUGIN_AUTOLOAD='1'`，`$tmp` 指向本批全新独占的临时目录。执行 `python -B -m pytest -p no:cacheprovider -q --tb=short --basetemp $tmp scripts/sppid/test_endpoints282.py scripts/sppid/test_recheck282.py scripts/sppid/test_isolation282.py scripts/sppid/test_rules282.py scripts/sppid/test_witness282.py`。最终 230 过，含新增 54 项，0 败、0 跳过，退出 0。既有 fitz 弃用警告 1 条。Ruff 0.17.8 对两个变更脚本执行 `check --no-cache`、`format --no-cache --check --line-length 108`，另执行 `git diff --check`。
- D 线本批私有脚本 `python -B endpoints_r8_v3.py $prior $mode`，`$prior` 指向原 D3 封存目录。使用本轮事先核定的原始和修订清单，依次执行 `lock`、`collection-project-{1,2}-{dwg,dxf}` 四个独立批次和 `close`。首次按跨文件句柄相等检查退出 1，保留失败。复核版次和完整位号唯一对应后只比较线索。最终六步均退出 0。四批同一 226 个候选，无端口记录 122、单侧缺管段对端 17、单侧有管段对端 87。每批内存反例 648 次拒绝、87 次标记。合法开放确认 0，工程均未决。
- 本轮限独立核验器及证据。未改 Rust、生产转换和共享资料。共享门禁由 #195 在重锁后统一复验。D3 所需完整实物、生产凭据和工程裁决待补，D4 无合格留出。只回退本轮本单改动并保留证据。

<a id="d282-r3"></a>
## 2026-12-28 · [#282 独立复验与接触筛查](https://github.com/happyrust/pid-cad/issues/282#issuecomment-8156450339)

P1-1228-R2，R3 接续，参照 `f0a141d70`。原图封存、历史实物、拒绝反例、隔离及回退见[专项记录](../../evidence/2026-12-21-issue-282/p1-1228-r2.md)。保持 OPEN。

- 先红后绿。收件与清单 16 败、12 过。追加批末漂移、规则及空白图等检查后 9 败、30 过。最后 5 项保留清单与来源绑定反例修复前全败。以上按迭代分列。最终新增 44 项随本线专项全过。
- 专树 PowerShell 执行 `$cases = (Get-ChildItem -LiteralPath scripts/sppid -Filter 'test_*282.py' -File).FullName`，再执行 `python -B -m pytest -p no:cacheprovider -q --disable-warnings --tb=short @cases`。9 个文件，434 过、0 败、0 跳过，退出 0。1 条为现有 fitz 接口弃用警告。Ruff check、Ruff format --check --line-length 108 和 git diff --check 通过。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，持平。
- 6 次实际收件筛查均退出 1，旧版 104 幅与新版 96 幅、母图 4 份全部命中已接触。D282-09 旧实物小批每轮 12 幅 60 件，两轮逐项一致。每轮 15 项实物反例均拒绝，1 项正常重序列化对照通过。旧成果仍有 10 幅缺图名、95 个候选端接未齐。未跑参照提交的生产转换及 D4，未验不计通过。
- 无 Rust 或 Cargo 变更，新增 Rust 格式检查适用 0。共享全量六项及同版交叉验收留 #195 统一复验，不沿用旧候选签收。回退只撤本单提交并保留原始记录。

## 2026-12-22 · [#282 自动端接和留出独立复查](https://github.com/happyrust/pid-cad/issues/282)

D282-10 接续 `4de386a6f`。只更新独立验收脚本、合成测试、[复验方法](../../evidence/2026-12-21-issue-282/recheck.md)及[92 幅清单](../../evidence/2026-12-21-issue-282/recheck-sheets.csv)。不改生产识别、其他工作树或原件。

- SQ1 至 SQ3 按现行清单复核。SQ2 仅有上轮已确认的一份 DWG 版本变化和其备份。SQ4、SQ5 未作为输入。4 份母图对应 92 幅工艺图和 4 幅图例。手绘资料仅供对应线索。
- 先红后绿。缺模块退出 2，第一批 16 项通过，实图首次报告回读因元组与 JSON 数组类型不同被拒。补齐序列化、范围及异常输入测试，最终专项 22 过。两轮各核 460 件及 21,965 条图形绑定，诊断均退出 1，报告逐字节一致。每轮 17 项控制均拦截或保留异常。
- 全量 2,876 个候选中 543 个有两端不同管段，2,331 个两端未齐，另有同管段及多重各 1 个。此前 2,199 个只指手绘唯一同号子集。10 幅图名缺失。两轮已接触筛查均识别现行 4 份母图、96 幅现行和 104 幅旧版分幅。未执行独立盲测。
- 全量 Python 1,154 过、0 败、0 跳过。Ruff 和 108 字符行宽检查通过。架构报告 33 对、183 文件与基线相同。Rust 和 Cargo 输入无变化，增量格式适用 0，沿用 D282-02 同源码库测试 8,361 过、135 默认忽略、相关 9 项分 10 次单跑成功及双 Clippy 707 / 1,107 既有警告。未重编译或重做生产转换。
- 保持 OPEN。等待修复候选与独立留出证明，换版后另目录复验。未推送或外送工程资料。回退仅撤销本次独立提交，保留原始证据。

## #283 · 专项 E 回执、图模绑定与源图保护（2026-12-21）

本地分支 `codex/export-e-283`，接续 `1683bf70f`。会话 E283-1220B。详见[脱敏验收记录及复跑步骤](../../evidence/2026-12-21-issue-283/README.md)。本单保持 **OPEN**。

- 回执新增反例先 24 败、87 过，修复后 111 过。发布自比先 1 败，补证据反例后定向 116 过。历史 5–7 槽保留逐槽判读，仅标准八槽全接受触发阶段完成。Rust 专项先 4 败、1 过，修复后 5 过。补齐 Meta 身份校验后，误收的 4 类错误文件全部拒绝。
- SQ1 双格式两轮，CLI 与桌面控件合计 40/40，Windows 实窗命令另 20/20。换版、删除、同名冲突、写入失败均保留旧件且无新残件。每路正例 75 条绑定，XML 等价排版计数不变。SQ2 每轮 104 幅中取 93 幅工艺图，33 幅重号受阻，60 幅通过。每入口 300 件、11,317 条绑定，逐件回读及跨入口、跨轮对比一致。
- 原生对照单列。SQ1 直接匹配 127/147，反向未匹配 34。SQ2 直接匹配 40,513/46,402，另有模型差异 5,831、PID 缺图形 58、反向未匹配 10,444，索引不一致 2 份。两轮各 95 组文档身份相符，严格三件套均未通过。差异位置已独立核实，保留给 #281、#282、#184 复核。
- 六项门禁退出 0。库 8,368 过、135 默认忽略，其中 14 项按本轮样本另跑两轮通过。双 Clippy 707 / 1,107 条，格式和架构无增量。SPPID 811 过、平台 594 过、37 个令牌同步。未推送或送测。待 #230 锁定共同候选、#231 独立重放，原厂与甲方接收证据另行跟踪。

## #283 · 映射草稿恢复与双入口复验（2026-12-21）

E283-1221C 接续 `97c34f381`，处理 #282 交接的模板环境差异。详见[复现、复跑和回退记录](../../evidence/2026-12-21-issue-283/README.md#5-映射草稿恢复与旧预检复验)。

- 先红。五种配置双轮 4 过、6 败。隔离目录内复现旧预检写出 XML。修复草稿提前返回导致的范围错误，忽略项和人工例外恢复为仅此实例。修复后定向 2 过，配置对照 10/10。旧预检四种操作均拒绝，新预检两种格式均能写出。
- 六项门禁及平台检查退出 0。默认和真实模板环境各 8,369 过、0 败、135 默认忽略，逐项状态一致。14 项另跑两轮通过，余 121 项未计通过。双 Clippy 707 / 1,107 条无新增，增量格式和架构无新增。SPPID 811 过、平台 594 过、37 个令牌同步。
- SQ1 双入口 40/40，实窗另 20/20。SQ2 两轮各 60 幅、每入口 300 件、11,317 条绑定，跨入口及与前两轮逐件一致。33 幅的 126 组重号仍拦截。#282 的 `fc64a358e` 与本轮 94 套正反向计数逐份一致，原生严格核对仍为 0/95。待工程裁决及 #230、#231 同版复验，保持 **OPEN**。

## #283 · 工艺图转换与文件格式复验（2026-12-22）

E283-1221D / E283-1221E 接续 `4a97ee214`。详见[真实图范围、文件复核和回退](../../evidence/2026-12-21-issue-283/README.md#6-识别转换和导出格式复验)。

- 先红后绿。回执缺件、异图错配和损坏文件先 2 败、1 过，首次修复后 3 过。对象和关系计数及核对副本提示另 2 败，修复后定向共 16 过。CLI 和桌面共用文件校验，保留正常文件格式及重号保护。
- 94 幅工艺图由默认 93 幅及单独补测的 1 幅流程图组成。DWG、派生 DXF 各两轮，每轮每种输入 470 件、22,348 条绑定，导出跳过 0 项。两种 XML 跨格式一致，10 份 PID 和 2 份 PDF 存在字节差异，后者同尺度渲染像素相同。常规分幅预检 60 幅通过、33 幅拦截。覆盖报告 10 张缺标题。
- 两套库测试各 8,374 过、0 败、135 默认忽略，14 项另跑双轮通过。双 Clippy 707 / 1,107 条无新增，格式与架构无新增，SPPID 811 过、平台 594 过、37 个令牌同步。双入口 40/40，实窗另 20/20。原生严格核对 0/95，独立集成和外部接收待核。未推送，保持 **OPEN**。

## #283 · 结项计划和专项复核（2026-12-22）

[结项计划与验收矩阵](12-issue-283-closeout.md)以 `0bab20b2d` 为程序候选。E283-1222F 只补资料和复核，程序、测试及依赖未变。沿用第 6 节同版门禁，未重新编译。

- 新跑回执专项两轮各 112 过，40,320 种全接受排列及 512 次正逆序接受或拒绝组合均符合预期。144 次同值或冲突重复均拒绝。新跑 CLI 和桌面控件保护 40/40，命令行边界两轮各 20/20。
- 按 #282 已确认的 104 幅清单核对，94 幅纳入、10 幅排除、0 幅待定。重读两种格式、两轮共 376 套，每格式每轮 470 件、22,348 条绑定一致。5 个管线对象无管段挂接，23 条设备或容器记录名称为空，交对应专项核查。
- #230 尚未锁定包含本次修复的共同候选，#231 尚无同版独立复验回执。原生差异、工程和外部验收仍按原单跟踪。保持 OPEN，未推送或外送。

## #264 · F2 管路独立取证与双轮复验（2026-12-21）

**结论与基线**　从 `1ea58e991` 在 `codex/export-f2-264` 接续 [#264](https://github.com/happyrust/pid-cad/issues/264)。[逐项证据、代号、错误处置和复跑方法](../../handoff/issue-264/network-recovery.md)与[初查回执](https://github.com/happyrust/pid-cad/issues/264#issuecomment-7892925129)分列。只改独立核对工具、回归用例和记录。没有改生产转换、工程判定和保存保护。保持 OPEN，不推送。

- **先红后绿**　缺少旧版混合口径回执时原脚本无法锁定修复后的首图球阀，且反画校验固定使用 C24。四组网络测试初始 99 通过，新增 18 项先失败，补齐双格式身份校验后 117 通过。第二批 3 项先失败、118 通过，补全独立摘要、跨轮身份与四幅反画校验后 121 通过。未安装可选 DXF 读取库的环境另复现 4 项失败，隔离测试依赖后 121 通过。真实 DXF 的读取和文字句柄校验在独立取证环境完成。14 个受控反例全部拒绝，含换版、漏幅、同名替换、重复体、篡改和反画范围变化。
- **来源与工具**　SQ1、SQ2、SQ3 共 485 项复核前后内容不变。独立首图、4 份图集原图、104 对分幅与工艺选择 93 对逐项核定。旧私有目录未恢复，另建冻结基线。按 #193 的单图新建确认分别复核普通、审定两路。预检使用同源调试副本，正式采用 F2 自建的转换器、图模探针、编辑重导、备份探针和改号对照五个调试程序。二进制指纹变化后重新生成并验证首图报告。43 份规则和目录、发布手册仅作关系定义、端序和分组参考，未获现场版次认证。
- **实图与反画**　#249 冻结与回读、#250 两种分幅、首图双格式双轮、`run_network_audit.py`、`phase1_network_audit.py verify` 和 `sources` 均退出 0。11 幅重点图每轮每格式 55 件、4,075 条绑定。正式 93 幅双格式两轮共 372 次，每轮每格式 465 件、186 份严格 XML 零违规、22,341 条绑定，同格式两轮逐件一致。跨格式 10 份 PID、2 份 PDF 字节不同，交 #252。独立读取与正式探针均为 542 个直接绑定、372 个可比较口径、5 项阀型和 3 项口径差异。反画和 `verify_network_matrix.py` 退出 0，8 组均通过，四幅六条短管无自环。14 份封存清单回读通过。
- **逐侧与待核**　9 对象、10 流程共 20 个物理侧别。每个正式包按流程展开 40 条直出、24 条成功重导、16 条受阻记录。6 条流程重导前后物理侧别、端号和对端一致，仍待工艺确认。4 条流程因两图 9 组 18 个独立来源对象的重号保护被阻断，未改号 0、单改目标 1、非目标和重复同步 0、拒绝保存零残件。每轮 `compare_network_runs.py` 和 `review_network_ends.py` 均退出 1。前者保留 4 条受阻和 4 条端面资料不全，后者保留 4 条受阻和 6 条工艺待核。第 7 项保留右端至调节阀，管号和管径空。第 8 项右端至管件，左端短横线转竖线接另一横线内部。首图两侧 DN100 上 2 下 1，审定下侧连管口。请 #257 核重号身份及作用域，#251、#242、#243、#244 和工艺负责人复核版次、阀型、宿主、开口、引线及变径后同版重跑。无依据不放行。
- **门禁**　`cargo test --offline --locked --lib` 首次退出 101，8,349 通过、12 失败、135 默认忽略。12 项均因自定义构建目录下协作服务不在测试查找位置，单跑复现。将本次已构建的同版服务复制到私有测试程序查找目录，核对字节后 12 项单跑通过，全库复跑退出 0，8,361 通过、0 失败、135 默认忽略。两档 `cargo clippy --offline --locked --lib` 及追加 `--profile test` 均退出 0，主库警告 707／1,107，与同源基线一致。无 Rust 文件变更，`scripts/fmt-newhunks.ps1` 逐文件检查无适用项。未新增格式偏差，`git diff --check` 通过。`python scripts/arch_check.py report` 退出 0，33 对、183 个文件，前后报告一致。`python -m pytest scripts/sppid` 初次 781 通过、1 项未选定配对环境跳过。按锁定的 pid-parse 工作区单跑该项通过，新增测试后全套 786 通过、0 跳过，退出 0。
- **默认忽略专项**　135 项列入本机清单。本单涉及的 `real_tag_sync_controls`、`verify_original_pair_after_promotion`、`phase_one_tag_inventory`、`real_sheet_promote_edit_and_save_back_to_pid_roundtrip`、`real_tag_sync_inventory`、`s05_replay_real_dxf`、`s01_replay_frame_batch` 用同版库测试程序各执行两轮，14／14 通过。其余 128 项保留默认忽略，未计入通过。每轮 93 幅核对 32,413 处文字，89 幅另测单改号，重复升格漂移 0。预检 60 幅通过、33 幅因 126 组重号被拦截。桌面控件回放与 CLI 按同一 60 幅名单每轮 300／300 件原始字节一致、11,317 条绑定。未做现场原厂试开、发布或对外送测。

## #264 · 逐端复验补充与对端摘要修正（2026-12-22）

[专项交接](../../handoff/issue-264/network-recovery.md)记录复跑步骤、原范围与新增线索。基于 `19a8e9e92`，仅更新独立检查。工程验收保持 OPEN。

- **先红后绿**　管号与管径未变时，旧摘要漏报管段远端的分支点或在线仪表丢失。新增 3 项先失败，网络测试 121 过、3 败，修复后 124 过。首个裁剪测试副本缺少发布规范等资源，38 败、69 错误、682 过。重新导出完整固定提交再应用补丁，789 过。专项工作树 `python -m pytest scripts/sppid` 复跑 789 过，独立扩展用例 47 过。架构报告与原候选一致，`git diff --check` 通过。
- **实图**　历史 SQ1 至 SQ3 共 485 项回读，SQ5 仅作对照。固定原候选完成 93 幅 × 两格式 × 两轮共 372 次转换，每轮每格式 465 件、22,341 条绑定，与原同格式 465 件完全一致。跨格式保留 10 份 PID 和 2 份 PDF 差异。反画 8 组通过，自环 0。两轮各 548 项反例均被拒。原 9 个对象两轮重新计算后结论不变。每轮 compare 和 review 均退出 1，4 条流程仍受阻，6 条待工艺确认。
- **对端**　扩展取证 53 项中，原版 DWG 升版失败另列。剩余 52 项按修正后的摘要回读，29 项受阻，19 项原记录稳定，4 项检出对端丢失。双格式双轮 16 条变化均检出，76 条无此变化的记录未误报。重跑矩阵退出 0 且逐项一致。首图 12 阀另查，24 侧中 6 侧重导缺端、4 侧失去对端。无改号对照同样复现。
- **范围**　Rust、Cargo 和生产写出逻辑无受控变更。沿用同版库测试 8,361 通过、135 默认忽略、相关 7 项另跑两轮 14 次通过，以及双 Clippy 退出 0、警告 707 / 1,107。Rust 增量格式适用 0 件。当前工作树重新运行 Python、架构和实图回执检查。独立调试探针不用于交付。私有证据留本机，未推送、发布或外送。
- **范围更新**　按 [#282 的确认](https://github.com/happyrust/pid-cad/issues/282#issuecomment-7918370195)，首图同内容副本已移除，原 485 项不改，现有 484 项逐一核对一致。补测 1 幅工艺图和 3 幅边界图，共 16 次补充转换。每轮每格式 20 件、775 条绑定、8 份 XML 零违规。当前 94 幅明确范围每轮每格式 470 件、22,348 条绑定，10 幅报告缺标题。跨格式差异仍按原范围记录。另 3 幅边界未签收、7 幅无需智能化。
- **保存及控制**　升版写出拒绝后零残件，改用原 DWG 版本进行隔离诊断，两轮冷开均保留 1 个自定义对象的原始字节与身份。无改号试验 5 幅 × 两格式 × 两轮、每次 4 个时点。首图和 4 处扩展异常在首次升格写出即复现。专项修正检出全部 16 次对端变化，未修改生产转换路径。当前仅证据一致性通过，工程审核未通过。

**首图验收入口**　新增 `audit_first_valves.py`，在原两套封存包上同时读取全部阀门。新增测试先复现缺入口、改号映射、回放缺轮及遗漏邻件检查，修正后 22 项全过。全量 `python -m pytest scripts/sppid` 最终 811 过、0 败、0 跳过，独立扩展 47 过，架构报告无增量。命令回读实图退出 1，两种模式各 24 侧与独立清点逐项相符。错误摘要、同一目录充当双轮、替换探针 3 项均退出 2，无结果残件。实图工程缺口仍未清零。

### #264 · 编号资料与逐端证据复核（2026-12-22，F2）

- **范围与输入**　基于 `e4392c28a`，新增独立核查与合成测试，未改生产逻辑。复用 SQ1–SQ3 及前轮冻结的程序与资源。D282-07 按 `04287b18b` 的 104 幅、94 纳入、10 无需智能化核对。新增资料 12 份正式或历史业务文件、11 份过程记录，475 份内容已存在。新副本、原件与旧资料清单均逐件核实。工程资料、原始位置、凭据和图面只留本机。
- **先红后绿**　新入口缺失时收集失败。使用旧完整号匹配方式的对照 20 败、25 过，补充名称和来源判定后 45 过。大小写与入口反例先 2 败、50 过，修复后 52 过。单号与注释或合写模型并存、非规范前缀等再现 6 败、58 过，最终专项 64 过。无候选及未核标注保持非零退出，旧文件不覆盖。
- **真实样本**　94 幅 × DWG/DXF × 2 轮，读取 376 份既存导出，范围和投影相同。每轮 2,712 处候选经独立组码核对。13 幅两次 CLI 共 26 次，12 次为纯名称一致，14 次按预期留核，非预期失败 0。两张清单以 OOXML 和独立读值加 SQL 核算，10,347 行中 8,883 条进入统计，1,624 次合并后 7,259 个唯一对象。历史表人工意见均空。表格去重不放行实体重名。
- **工程复验**　两份备份 108 个阀口中 86 个可追到对端，20 个管段无对端，1 个仅残留点号，1 个无管段。原 9 对象 10 流程的两轮比较与逐侧复核各退出 1，4 条重号受阻、6 条待工艺确认。矩阵退出 0，8 组反画，自环 0。首图全阀复验退出 1，两模式每种 6 侧缺端、4 侧丢对端、8 侧两路无记录、6 侧记录一致。篡改、复用同轮、换探针 3 类反例均退出 2。旧封存复核与一致性检查通过，工程审核未通过。
- **门禁**　`cargo test --offline --locked --lib` 首次 8,349 过、12 个协作服务查找失败、135 默认忽略。按实测可执行文件查找目录补同版服务，单跑 12/12。一次重试与实图测试争用正在运行的程序，待实图完成后串行复跑全库退出 0，8,361 过、0 败、135 默认忽略。忽略名单与基线相同，相关 7 项各单跑两轮，共 14/14。双 Clippy 退出 0，707 / 1,107 条警告，项目源文件诊断与基线无新增。无 Rust 文件变化，增量格式适用 0。架构报告退出 0，与原报告逐字节相同，33 对、183 文件。`python -m pytest scripts/sppid` 875 过、0 败、0 跳过。离线资料页回读 21 表、192 图，桌面与窄屏验证，无外部请求。
- **结论**　仅资料清点和技术回读通过。#257 需实体同号依据或核准改号，#242–#244、#251 需工艺签认和生产修复，#282 核对旧版替代及图框归属。按 [交接文档](../../handoff/issue-264/network-recovery.md) 在更新后双轮复验。未推送、未发布、未外送，本单保持 OPEN。

### #264 后续 · 识别与导出功能候选（2026-12-22）

- **输入与边界**　基于 0664cde47 的独立候选。使用 SQ1 至 SQ3 冻结材料，先用原始文字与图面确定核对范围。只在本机比较参照件，识别过程未从历史清单补值。
- **先红后绿**　旧版图框标题用例失败，原图 10 张缺标题、50 处利旧没有拆出干净位号。旧版首图有 6 侧丢端口、4 侧丢对端。新增偏移阀块和竖向断口用例先为 177 过、2 败，修正尺寸判定后 179 过、1 败。修复未识别图块占用后专项 180 过、0 败、9 默认忽略。
- **真实图**　94 张 × 两格式 × 两轮。每轮 470 文件和 22,660 条模型图形绑定。完整阀号匹配 2,437 提升至 2,523，固定分母 2,610，含 59 个断口候选。新增 222 个设备候选。工作副本 110 次通过，普通保存 52 次通过、50 次按预期拦截原图重号，未出现非预期失败。负例 7 项通过。首图 16 侧原有记录保持、8 侧未记录。
- **门禁**　两次早期试编译受内存约束中断，串行复跑完成。全库 Rust 8,378 过、0 败、135 默认忽略，相关本地实图测试 7 项各跑两次，14/14。Clippy 开发与测试配置退出码均为 0，分别 707、1,107 条警告。新增格式差异 0，架构 33 对、183 文件，SPPID Python 875 过。
- **结论**　[功能核验与工作副本说明](../../handoff/issue-264/recognition-working-copy.md)。原图同号、推断定位、缺失尺寸与工程判断集中留核。未推送、未更新桌面端、未外送，工程签认与甲方平台接收仍待核。

### #264 · 独立工作副本与普通保存复验（2026-12-23）

- **范围**　取证线 0664cde47，候选 12fd38e5d。先固定第 7、8 项及首图的原图身份，再核其余对象。SQ1、SQ2 和 SQ3 仅用封存副本，模板、映射、字体、符号和备份探针均核对。未回填参考答案。
- **先红后绿**　新增核对入口前测试收集失败。补充反例时 6 败、24 过，修复清单、候选和逐侧字段校验后 32 过。补充同名控制功能与同类仪表区分用例先 2 败、36 过，最终专项 38 过。同一批次、错误摘要、缺件和变更回执四项实测均拒绝。独立回读命令退出 0，工程评估 10 条待核。
- **实测**　9 对象、10 流程、20 侧。双格式双轮 40 次直出，40 次工作副本重导，24 次普通重导，16 次普通保存按重号保护拒绝且无残件。8 侧原有记录保持，12 侧缺记录。每轮反画 8 组通过。回读四轮每轮 94 幅、470 件、22,660 条绑定，管段自环零。同口径筛查 550 个直接绑定、378 个可比口径，原 5 项阀型及 3 项口径差异仍在，未增加新冲突。
- **门禁**　本轮只新增独立 Python 核查、测试和文档，未改 Rust。Python SPPID 913 过，架构 33 对、183 文件。复核固定候选既存门禁回执，库测试 8,378 过、0 败、135 默认忽略，相关实图 7 项双轮 14/14。双 Clippy 退出 0，警告 707 和 1,107，与基线相同，新增格式偏差零。未以本轮脚本检查代替 Rust 重新构建。
- **结项**　[本地技术复验及后续条件](../../handoff/issue-264/working-network-20261223.md)。原两图 9 组及附注拆分后新增 1 组均保留，正式改号许可与工艺证据待补。原 4 条普通重导受阻，另 6 条需工艺意见。原单保持 OPEN，未推送、未外送。

### #264 · 现行 92 幅及两种保存路径集成复验（2026-12-23）

[版本、逐侧判据、操作入口与待核事项](../../handoff/issue-264/integration-20261223.md)。在 `838b44966` 上合并独立取证和识别两线。SQ1 首图、SQ2 更新母图和两套分幅摘要已核。事先封存原图，核准模板、映射、项目符号及字体单列，不读手绘答案生成输出。前文旧版 94 幅数字只作历史对照。阶段一以本轮同版结果接手。

- **失败与复验**　前序首图丢失对端、原图图签属性缺失及位号附注误入标识的失败与修复见前文。集成时首轮构建因合成测试编号替换触发版本检查中止，重新锁定后再跑。架构差异初次把提交号当目录得到无效基线，改用对应干净工作树。桌面复核初把超额对象数当组数，改为逐幅比对独立台账并分别核算，未改放行条件。独立核验 4 种错误证据退出 2，7 个改号或覆盖反例退出 1 且旧件与源图不变。
- **门禁**　Rust 1.102.0-nightly、Python 3.12.14。`cargo test --offline --locked --lib` 两轮各 8,396 过、0 败、135 默认忽略，状态名单相同。相关 7 项实图另跑两次共 14/14，其余 128 项未计通过。`cargo clippy --offline --locked --lib` 及追加 `--profile test` 两轮各退出 0，707 / 1,107 条存量警告，同工具链按文件及消息无新增。`scripts/fmt-newhunks.ps1` 配合新增文件 rustfmt 检查 17 个 Rust 文件，新增偏差 0。`python scripts/arch_check.py report` 和目录 diff 均为 33 对、183 文件，无增量，pid 仍未分层。锁定配套 pid-parse 的 `python -m pytest scripts/sppid` 每轮 1,432 过、0 败、0 跳过，专项 243 过，均退出 0。两处默认路径依赖 610 项前后相同，另复核三处共 3,578 项。未变更界面、桌面发布或依赖。
- **实测**　92 幅双格式双轮 368 次，1,840 件逐项通过，单批 22,276 条绑定。原 10 幅缺图名已补。#282 独立回读两轮退出 1，未签收。常规队列 91 幅中 59 幅通过，32 幅受保护，两轮各 295 件桌面控件与 CLI 一致，重号清单退出 3。逐端 40 次直出、40 次工作副本、24 次普通重导成功，16 次保护拒绝，8 组反画两轮均通过。10 条流程仍待逐侧依据，#257 解除重点两图重号后复跑正式重导，#251、#240 按同版复验。保持 OPEN。

## #271 · 三类阀属性及来源核对（2026-12-24）

基线 `097216f3e`，解析器 `b89a1ee86`。独立工作树 L04-271。[逐字段依据、样本、验证顺序和回退条件](../../handoff/issue-271/README.md)。未改原件、位号与发布白名单，未用手绘回填。协调线和 A 线在途候选均未合入。

- **先红后绿**　目录初测 15 个失败。另复现同名错版仍出候选、显式原生类型冲突未拒绝、同号外部覆盖、实例口径冲突、把标准端型当作实例已证、手改型号触发端面等反例。补齐类型、映射、继承、覆盖保护及换版检查后专项通过。
- **小样**　项目索引及六件原件、20 项配置（15 必填）、M1 三条正向来源和 82 个口径通过。M1 六个内存负例全部拒绝。GV-01 和首图 12 阀各取 DWG、DXF 封存记录两轮，52 条属性回放符合预期。合成闸阀加核对记录前后，Data、Meta 字节相同。#184 R2 已有首图直出与升格每格式每轮 12 阀属性相同，仅 5 阀端口角色计数相同，余 7 个交独立逐侧复核。
- **范围**　已核基线 14 幅 101 条 GV，69 条带后缀。原先散线识别为 gate、变体 #11、五个候选点，型号未赋值、直接口径未见。只记候选和待核原因。#285 后续识别须按新候选重建分母。未扩大自动接管、现场、发布或接收范围。
- **专项结果**　Python 目录套件 160 过、37 项需 QA194_EXE 与 QA194_READER，未计通过。隔离 Rust 51 过、2 个外部样本用例默认忽略。隔离库与测试 Clippy 均通过，保留 tag_rule 的既有提示。隔离入口直接编译新增解析与原有 XML 写出模块，类型树、目录装载和包检查只覆盖抽取的相关逻辑，未运行完整应用。增量格式无新增，架构报告与同版比较均为 33 对、183 文件。
- **保留门禁**　完整库测试、产品双 Clippy、scripts/sppid 和新提交实际 DWG 保存重开、全图集双轮、项目全库装载均待验。本轮未做全量编译或批转，未触及留出与现场。#284 的原生锁库补丁、#285 识别在途变更及本单应由 #201 单独核对后再交 #230、#231，未放行、推送、外送或签收。回退停用本单提交并恢复旧项目锁版及原图例绑定。

### P1-1228-R3 · #271 实例与型号反例（2026-12-28 UTC）

参照 `f0a141d70`，已含 `8b02e457e`、`2059714f9` 和 #285 两批。[来源、分母、验法与回退](../../handoff/issue-271/P1-1228-R3.md)。只补离线检查、测试和记录，生产准入不变。

- **先红后绿**　新增检查首轮 52 项失败，历史来源错配等再见 8 项失败。Python 类型专项 161 + 19 = 180 项通过。隔离 Rust 47 项通过、2 项忽略，含三族缺型号、显式清空、空白及全必填对照。使用局部函数和管线 UID 替身，未跑整应用。
- **实测**　首图 12 阀另计。92 幅 DWG、DXF 两轮冻结投影每组 3,323 个图形、2,673 带号、2,511 建议、812 待核，带号中 162 受阻、702 缺直接口径。旧 101 条 GV 均续配，87 成员保持、12 裁附线、2 换绑无共同成员，新增 1。字段回放 2,685 条，GV 102 无自动型号。历史样本 52 条，合成 Coverage 和 Data 五个对象另验。利旧标记编辑后可能转成字符串，实物重开待核。
- **交接**　#272 可接规则适用性与人工覆盖反例，未启用继承。#251 先证实际连通。项目锁版及实际直出、普通升格重导、端序和发布接收待验。#195 统筹六项，#230 重锁，#231 复测。回退只撤本轮增量。

### P1-1229-R8 · #271 装库、换版和属性重开（2026-12-29 UTC）

接续 `ae5773d00`。[实测范围与复验步骤](../../handoff/issue-271/P1-1229-R8.md)。限三类阀六件，未改放置、识别、继承和发布准入。

- 装库首轮六项失败，另复现索引前导分隔符、当前与回退资源换版及同名错误定位。修正后隔离 Rust 70 项通过（含利旧探针），3 项私有资料检查忽略。Python 35 项通过。三个 Rust 文件格式新增差异为零。
- 合成 728 条目录经实际项目 API 装载。16 种错误候选拒绝后项目锁与已装目录字节保持。双项目同名异版隔离，旧版可升级、可按已存锁回退。三族两格式重开后逐项撤去 15 个必填输入，共 90 次分别阻塞。人工覆盖和清空保留。利旧布尔值编辑后变成字符串，重开后仍可复现，交 #272 核对。
- 仍待同版实物、#269 和 #270 依赖、#278 与 #284 双入口及端序、共享门禁和发布接收。保留原始失败和原库，异常时仅撤本轮增量。未签收。

### P1-1229-R10 · #271 正式 UID 依赖复验（2026-12-29 UTC）

父版 `f17c2df20`。[完整产品九项入口、三项实物缺口与恢复条件](../../handoff/issue-271/P1-1229-R10.md)。隔离工程移除管线 UID 替身，按产品锁直接链接 pid-parse 0.11.8，核实际构件。六次定向各通过一项，覆盖装库、UID、重开、缺型号和写出保护。回执检查器先红后绿，30 项通过。仍为合成目录和局部工程，未启用忽略测试。#195 待确认正式组合及三项白名单。缺同版完整目录、94 份名称口径样本及原厂严格格式语料的本线授权交接。回退仅撤本轮增量。

## 2026-12-24 · #184 · 绘画 B184-1224 独立离线对账

[完整对账与复跑清单](../../handoff/issue-184/offline-audit-1224.md) · [反例](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8026789692) · [#192](https://github.com/happyrust/pid-cad/issues/192#issuecomment-8026792222)。起点 `097216f3e`，pid-parse `b89a1ee86`，A 线两文件旧补丁与 #285 探针另批。保持 OPEN。

- 两轮按包核历史 94 套和三组自主件，后者各为双格式、首图 1 加图集 92。每组 75 加 22,276 个表示闭合。自主路径全空，同目录 PID 唯一。15 幅与旧同号异图 Meta 字节完全相同。首图 12 阀自主 End 16、Tap 0，手绘 End 6、Tap 18。图集三类 2,687 个带号实例，101 个 GV 型号为空，适用规则待核。历史 v2 严格复算 19,026 项 Data 差异。
- 独立脚本初读漏聚簇动态属性，枚举基表方向、接口校验参数和负例报错预期先后修正。双轮最终复核退出 0，历史 46,402 个表示中 40,513 直接符合、5,831 模型待核、58 未定位。每轮 87 个隔离反例均被独立检查拦截。#284 反例中错库也可给出字节相同的 XML。#285 M285-05 未有同版三件。
- 仅提交脱敏资料，本机脚本和底稿不入库。产品六项门禁未重跑，留 #230、#231 同版执行。未使用 IDA、未访问现场，未签收或外送。回退停用本轮表和文档。待 #189–#192 复核实际插件及平台回执。

### #184 续验 · 2026-12-24 · B184-1224-R2

[两入口与历史逐项证据](../../handoff/issue-184/offline-audit-1224-r2.md) · [验收进展](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8033127513)。集成 097216f3e，A 线 c9c80db05，pid-parse b89a1ee86。仅离线，保持 OPEN。

- 核首图四套与旧正确库各五件一致。集成补丁对照的泄放压力在 A 线修复前后均缺失，保留集成 f4de73888。两路直连小数坐标首查未命中，改按两种空间估计及源图句柄复验。直出和升格 12 阀的位号、引用和属性相同，6 个各少一口，1 个角色改变。双轮脚本与清单核对退出 0。
- 复读 94 套历史件。58 个未定位模型带 113 个归属端口，未见 End 或 Tap。58 组同图对照和 116 个替换反例符合预期。#285 wE 两格式两轮 368 张图集探针记录，留 14 幅 29 处复跑表，新版三件待验。未启用互操作工具，未改产品，六项门禁留共同候选，真实发布与接收均未验。回退只停用本轮文档与证据。

### #184 · B184-1224-R3 共同候选独立复验

[逐项读数与复跑清单](../../handoff/issue-184/offline-audit-1224-r3.md) · [双格式双轮回执](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8038009684)。本地 b7dfaa312，解析器 b89a1ee86，旧基线 097216f3e。远端 8b02e457e 只读类型配置。

- 首图两组各四套均保留泄放压力。项目库首轮 DWG 取协调封存件，其余三组用同版程序和库锁在本线重放。368 套 1,840 件，同格式双轮五件字节相同。单组 22,276 条绑定、10,502 次放置、2,687 个三类带号阀、55 项泄放压力。相对旧版 28 幅 30 处容器占位已替换，XML 未变。跨格式每轮 PID 9、PDF 2、Coverage 1 份不同，Data、Meta 各 0。
- 两轮常规各 59/91，32 幅拦截。15 幅旧同号异图中 10 幅可通过重号预检。#285 wF 仅探针，14 幅 30 处已列清单。原生字符串尾部、可选句柄和压力汇总初查失败，修正独立检查后双轮及交叉回读均退出 0。低盘暂停后补跑，无生产改动。未重跑产品六项门禁，保持 OPEN，定制发布和平台接收待独立实证。

## #284 · A284-01　原生 PID 符号写出与离线复核（2026-12-24）

**范围与版本**　A-183 在 d2efe9de3 上增量修改。远端 fix/pid-export-geometry 复核为 097216f3e，配对 pid-parse b89a1ee86。旧实测候选仅为该集成版叠加 d2efe9de3 的 `src/io/pid_write/index.rs` 和 `server_doc.rs`。本轮从 A 树构建，未把旧树的识别、身份、XML 和回执实现移入集成线。按 PIDREF-01 固定 SQ1 双格式原图、SQ2 现行范围和 SQ5 模板、目录与样式版本。手绘对照仅在源图判断后复核，不参与写出。只跑首图和相关回归，未重做 372 套。

**先红后绿**　每格式用同一原图、模板和目标工程运行 `pid_convert`。原版缺库仍退出 0、产五件，45 次放置均为交叉线。仅替换一项同名定义也退出 0，本体符合数从 45 降为 41。缺失、损坏和空体原已拒绝。缺库种子不变测试先报意外成功，Python 首次 2 失败、73 通过。写出器现于修改种子之前校验锁定资源、可见本体、放置和已有站点引用，移除交叉线回退，不再借用默认页。错误附图元号或放置次序。普通线、折线、文字不要求库。项目按 #273 读取锁版，离线用 #183 事先封存的路径清单和独立摘要，配置与几何清单见[候选核对说明](../../handoff/issue-185/pid-candidate.md)。本轮实测使用后者，未实测安装态项目锁。不得从待测目录生成预期值。

| SQ1 每种输入每轮 | 结果 |
|---|---|
| 目标库 | 145 模型、129 业务关系、75 绑定，45 放置、15 定义均符合封存几何。PID、Data、Meta、Coverage、PDF 与本树修改前同输入逐字节一致，重写拒绝 |
| 未选库、未锁版、过期清单、同名换型、缺件、损坏、无可见图形 | 各退出 1，转换数 0，失败回执留存，无五件残件。DWG、DXF 双轮合计 28 次拒绝 |
| 独立反例 | 按隔离测试输入另固定摘要，双格式各核空体、损坏、缺失，6 次均定位阻断。错误工程、旧回执和异体文件另由独立核对拒绝 |
| 普通图形 | 直出 Sheet6 共 323 条线、47 条折线、171 条文字，未绑业务的线与折线各 298、42。原有图纸流与旧候选相同。直出与升格分别核实对象表 642/642、650/650，文字定位 171/171，字高符合 137/171，虚线无样本 |

**工程待核**　12 个带号阀沿图元、表示、模型、位号联查到定义，所选本体与清册均符。230、237、240、243 的引用和 Default 轮廓与手绘不同，交 #285、#278 复审选型。单项换型的 4 个受影响实例与上述四处手绘差异分表。直出 End1 9、End2 7、Tap 0，手绘总 End 6、Tap 18。241、245 没有端口记录。230、237、242、246 各有一个。按原图、方向、连接点和管段逐侧交 #242、#254 核实，不补连。覆盖报告仍有 2 个未映射块，14 个放置名称为空，含 8 个页间对象，逐类看是否应有位号。此处无工程签核。相对旧集成候选，A 树正例只有 Data 中一项 ReliefPressure 缺失，修前修后相同，交 #184 及协调线保留集成实现。模板及几何核对无法证明真实连通或位号齐全。

**本树门禁**　所有 Cargo 批次按 D、E 空间、进程、独占锁和进程级 E 盘目标与构建目录核实。首次全库 8,352 过、18 失败、135 忽略。6 个 PID 命令正例补显式合成资源，12 个协作测试在新版 Cargo 输出布局下未找到已编译服务。在本树专用缓存中给同一服务程序补测试查找位置的硬链接，不改协作源码。18 项单独复跑全过。

- `cargo test --offline --locked --lib -- --test-threads=2` 最终 8,370 过、0 失败、135 默认忽略。写出专项 51 过。另单跑 7 个不同的默认忽略用例，写出 3、真实编辑保存 1、版面 1、升格归属 1、符号普查 1。12 份模板往返，728 份符号中 727 可绘、1 空。版面双格式分目录复跑，直出和升格每图均为 45/45 本体符合。
- `cargo clippy --offline --locked --lib` 及加 `--profile test` 均退出 0，707 / 1,107 条告警。增量格式检查 8 个既有文件新增偏差 0，两份新文件 rustfmt 通过。架构报告与原读数相同，33 对、183 文件，保留 pid 未分层。SPPID Python 1,000 通过，预检专项 76 通过。
- #195 审核时按本单提交的文件差异取改动。两份写出文件含 #183 前置修复，另带写出模块、锁版和测试夹具，预检两文件及操作说明需带入。其他 Rust 文件只取测试增量，账本单独摘录。五个集成专有测试需补相同夹具，见 A284-01 证据。#230 锁版后由 #231、#254 独立复核。回退仅撤销本单增量，保留原图与反例。未运行 IDA，问题可由自主写出路径及单变量反例解释。原厂受管重开、编辑、同批恢复、发布和接收均未验，未推送、未交付。

## #284 · A284-02　原生写出绑定、五件回读与首图逐侧复核（2026-12-25）

**版本与范围**　A 线父版 c9c80db05。#230 已验本地 b7dfaa312 含 A284-01，本次八项源码、测试和使用说明在两个父版本上逐文件相同。复查远端 8b02e457e 为 #271 增量，与 b7dfaa312 同父 097216f3e；本单未集成。保留集成版泄放压力、严格回执、项目类型与独立验收分工。解析器 b89a1ee86。沿用已冻结 SQ1、SQ2、SQ5、模板、规则及样式，手绘只作事后独立比对。

**先红后绿**　单独去掉完整属性行，图元 150 仍可成功放置，专项 83 过、1 失败。补全正式直出及升格前的绑定检查，复跑 84 过、5 默认忽略。缺号两通阀在写图前拦截，两项旧命令正例给第二个合成阀增加明确源文字，保留原缺号样例验证失败不覆盖。底层真实 A1 分两次增补仍通过。清单重键、非相对路径、选页子图元重复或错属、断链与矩形边引用单独验证。预检新增回执及端口反例先 10 失败、90 过，修后 100 过。模型文字空白时沿真实引用和类型枚举核算。不同工程、旧回执、错体、悬挂引用、借用标签、变换及混批另 19 项对照全部拒绝。

| 本树检查 | 实测与边界 |
|---|---|
| SQ1 锁定离线清单，DWG、DXF 各两轮 | 4 套五件与 A284-01 正例逐字节相同。每套 45/45 次放置、15 定义、75 绑定、145 模型、129 业务关系，重复写入均拒绝。每轮每格式 17 个异常输入，共 68 次拦截、成果残件 0。无真实安装态项目清册，未签真实选库成功 |
| 直出及升格 | 两格式两轮另加最终复跑。两路径均为 45 个符号对应冻结来源，56 条标签结构可追溯。14 个空名称分为页间 8、联锁 1、在线仪表 4、绝缘接头 1。直出 247 对升格 209 的双行标注与位号文字相符，识别记录缺直接标注句柄，留 #285、#254 核归属 |
| 版面 | 171 行文字均定位，18 个转向保留，按原判据字高 137/171。另 34 行均为 17 组圆内文字，28 行原高 2.0 mm、6 行 1.8 mm，圆半径 3.85 mm，既有布局调为 1.5785 mm，与原生读数一致。未改阈值，#255 待核。两处未知形状各三笔，在两条路径各保留一次且无业务绑定，是否应映射仍待判定 |
| 12 阀 | 型式及 Default 轮廓差异为直出 230、237、240、243，交 #285、#278。直出 End1/End2/Tap 为 9/7/0，升格 7/3/0，手绘 3/3/18。按完整位号、源图与本图内身份联查，直出 230、236、239、240、242、243 升格各少一条记录，234 角色变化。24 侧表仅列原始关系和几何提示，交 #242、#251、#254 核验 |
| SQ2 | 只读复查封存 92 幅四组共 368 套 1,840 件，逐图核哈希、Coverage、PDF 渲染、绑定与嵌入本体。每组 10,502 次放置、1,259 定义。三类阀 3,311 个，原按型号漏 725。624 个无号分布 70 幅，另 1,338 个无直接口径、2,680 个业务端口数偏离二，计数可重叠。声明点和实际连通需分别核实。旧包读数不能外推为本版重导 |
| 六幅选样双入口 | 三幅因缺号拦截，另三幅产出仅供核对。NS1-011 两格式较封存集成件均少 3 个球阀，识别统计中置信度中档由 3 变 0，放置由 6 变 3。该图未通过，交 #285、#230 查同版识别与入口差异。未借用历史对象补图 |

**六项门禁**　全库两次均 8,378 过、0 失败、136 默认忽略。另跑七个不同真实用例和一项新增实图跟踪，12 份模板、728 份符号普查，727 可绘、1 空。双 Clippy 最终使用 lib 和 lib 加 test profile，均退出 0，新增两条告警消除后为 707 / 1,107。五份 Rust 增量格式新增 0，架构报告仍为 33 对、183 文件，pid 未分层。SPPID Python 两轮各 1,024 通过。Cargo 在本树专用缓存按空间、独占锁、进程和元数据核对，协作服务用同版硬链接适配测试查找位置。

**交接**　证据索引 A284-02。#230 重锁包含本单及 #271 的同版候选，#231 重验各资源策略、两种入口和正式放行分母。风险图分列，不得套用既有 A284-01 验收结果。换回上一版时只撤本次指定增量，保留基线和失败证据。未改识别、重号或 XML 规则，未接触厂商软件。当前差异未触发原厂重存取证，未用 IDA。安装态项目锁、独立回读、工程签认及受管与接收回执仍待验。

## #284 · A284-P25　集成线合并复验（2026-12-25）

在集成线保留 #184 对账、#271 阀门属性与 #283 严格回执，合入 b7dfaa312 已核写出范围与 A284-02 的八项文件增量。复用 2059714f9 的单行编译前置。A 树独有的现场与历史提交未随本次合入。以下为合并源码实测，和前两节分开计数。

- 首轮隔离环境未解析本机 cryoglyph，Python 缺少 ezdxf，1,526 过、6 失败。按现有本机依赖补齐隔离目录并复跑。全库 8,445 过、0 失败、136 默认忽略，定向 85 过，另跑 7 个真实用例及两格式来源跟踪。双 Clippy 退出 0，707 / 1,107 告警。12 份 Rust 文件增量格式无新增，架构报告仍为 33 对、183 文件，pid 未分层。SPPID Python 1,532 过。
- SQ1 锁定离线库双格式双轮，4 套各 45 放置、15 定义、75 绑定、145 模型、129 业务关系，保留一项泄放压力。15 种异常输入共 60 次阻断，成果残件 0。重复覆盖拒绝。同格式两轮五件逐字节相同。
- 六幅抽样双格式各三幅产出、三幅因缺号阀拒绝。NS1-011 本次两个入口均读到 6 放置、73 绑定。三只球阀的原生定义路径、完整位号与放置矩阵均与封存对照一致，旧 A 树少三只的差异未在集成版复现。
- 仍需 #285、#278 核四处型式，#242、#251、#254 核端接和标注，#230、#231 对同一版本复验。原厂受管、实际项目锁、发布、接收、工程签收及全图集新版本均未由本批代验。保留原始失败、证据及 #284 开放状态。

## #285 · 阀门映射、多画法和位号归属（2026-12-25）

[候选说明、逐幅计数及复跑](../../handoff/issue-285/README.md) · [原图判断](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8023984683) · [首图对照](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8026936283) · [保护与换版](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8047849630)。

- **版本**　项目远端起点 `097216f3e`，最终 `8b02e457e` 加隔离的 #271 编译前置和 #285 本地增量，解析器 `b89a1ee86`。未与 A 线及协调线本地提交混签。原远端 `parent_dir` 返回路径引用，额外问号令库测试报 E0277，按同文件既有调用修复，不更改错误传播。
- **先红后绿**　首轮 6 项中 4 失败，复现 XF00 误绑、争用、分行和孤号。后续补齐形体、附线、叠字、同组保护、视图和换版反例。第一版实图首图丢一球阀，全批一度 GV 95/109，旧版三个同号集合变化。修正同类竞争和图形资格，最终 27 个本单常规测试通过。初次全库的协作服务路径、报表及人工绑定失败、Python 版本和临时目录错误均已修正复跑。
- **实图**　SQ1 两格式双轮每次 51 来源，8 球阀、4 截止阀原始成员与完整位号通过，4 变送器不变。默认视图 8/12 同手绘，四项交 #278。#264 另四项原文与图形 4/4 保留，未签工程类型。SQ2 已接触的 92 幅共 368 次，184 对跨格式核对和 184 对同格式复跑无差异。每组按紧排原文同句柄 GV 102/109、GLV 754/788、BV 1763/1818。图形记录 3,323，配对建议 2,611，712 个需核后才能绑定，另有 120 条文字记录。18 幅 42 处差异。125 组、264 命中、139 超额，常规 32/91 仍拦截，另 1 幅单列。XF00 实图原样未见，工程指标及盲测未验。
- **门禁**　Rust 1.102.0-nightly、Python 3.12.14。wM 版库测试 8,455 通过、0 失败、136 默认忽略，两个相关只读实图测试两格式双轮 8/8 通过。其余忽略项不计通过，涉及旧样本、实窗、改号、PID 写出和外部库的用例须按原线和同版条件另验。双 Clippy 退出 0，707 / 1,107；与控制版比三处协作测试原有栈提示各减少 1,760 字节，无新增告警位置。15 个 Rust 文件增量格式为零。架构 33 对、183 文件，与控制版相同。Python SPPID 1,432 通过。
- **交接**　#278 接候选，#257 核同位文字与重号，#271 核类型和缺口径，#284、#184、#254 复核实物，#230、#231 重锁集成。回退只撤本单识别增量。原图、手绘、审批和历史证据保留。未推送、发布、送测或签收，OPEN。

### #255 · 筛除法兰后保留分行标签的借用来源（2026-12-30，本机）

- **范围**　从 #285 交接点 `bc9511228` 另做本单增量。[#255 调度核对](https://github.com/happyrust/pid-cad/issues/255#issuecomment-8196060841)及 #240 的 `da8ed3fb9` 提供合成 DXF 对照。本轮只用合成输入，未读取真实图纸、作废材料或独立留出。
- **复现**　两轮各三种合成 DXF。筛选前按元件位置登记的源圆及两行文字，在前置法兰被剔除后仍指向旧位置。无筛除的对照匹配，切断阀在末尾时丢失来源，后面有球阀时来源错挂球阀。两轮均退出 1。Rust 定向 68 过、2 败、3 忽略，两项失败分别命中丢失和错挂。
- **修复**　沿用法兰判据，在同一次保序筛选中用保留位置重新登记只读来源，删除被筛掉元件的引用。无筛除时不动原表。没有按位号或距离回配，没有把借用文字改成可编辑文字。未修改原图、坐标、阀型、端点、写出、改号或重号门禁。
- **复验**　修复后定向 71 过。追加配件改用实际根部阀恢复入口，并扩入分行和仪表控制后 75 过、0 败、3 默认忽略，含 [本单 4 项](../../../src/io/pid_convert/borrowed_source_tests.rs) 和 #285 常规 44 项。两借用者之间连续筛掉两项，保留多组来源的顺序，两个追加件均未继承旧引用。原合成例程重新生成两轮共 6/6 匹配，另用修复前的同一批文件逐件回放 6/6 匹配。阀体、成员、位号、可编辑句柄、范围、端点及元件顺序与对照一致。两个旧文件增量格式差异 0，新测试文件 rustfmt 通过。
- **复跑及回退**　在本单专树按 AGENTS.md 查盘、核缓存和独占锁，运行 `cargo test --offline --locked --lib issue_255_borrow`。独立图形复核按 `da8ed3fb9` 的 `pilot_borrowed_fixture.py` 与同版探针，在新目录复跑，三项均须 matched。回退仅撤本次 #255 提交，保留 #285 交接点。两项私有映射与一项真实保存测试未运行。#240 另做独立实物复测，#195 接收组合门禁和推送。原框、实窗、工程归属与原厂重开仍待核，保持 OPEN。

### #285 R8 · 共用交叉形的阀型和位号保护（2026-12-30，本机）

[本轮范围](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8179197114) · [原图证据、分类与复验](../../handoff/issue-285/r8.md) · [逐幅表](../../handoff/issue-285/r8.csv)。

- **版本与边界**　从项目集成线 `f0a141d70` 起步，复核 184 个冻结的开发输入及首图两格式。先封存原图，后对照 #278 的问题清单。未使用异常轮次或 #282 留出。只改识别、候选与映射保护。
- **原图判断**　原 439 个候选中，325 个无中央横划且空号，首遍 324、恢复 1。另有横划缺号 12 个、带号 102 个，其中 69 个有后缀。对照 711 个带号截止阀，168 个无横划候选存在同形异类对照，叠加尺寸、层与邻线条件仍有 103 个。首次文字邻域检查报 38 条差异，修正多行文字取点并分开图块属性后，972 个模型文字锚点一致。无锚点为 159 个，先前的 173 作废。
- **先红后绿**　共用形状族误判闸阀，54 过 1 败，修后 55 过。混排、仅清单反例复现待核丢失，58 过 2 败，修后定向 60 过 0 败，本单常规 44 过。3 项默认忽略，保存保护按完整测试名独立补跑，另两项私有映射样本未跑。六个 Rust 文件增量格式差异为 0。D 盘曾降至 13.655 GiB，暂停新批次，恢复后查盘续跑。脚本初版对重号计数误取长度，已修正并重算。
- **同版复验**　92 幅双格式双轮共 368 次，同格式 184 对、跨格式 184 对一致。每组只撤掉 325 个无据闸阀推荐，320 缺号、5 冲突。337 项逐件对应，102 个带号对照完整。3,323 个图形保留 2,511 个建议、812 个待核，空号 650 个涉及 72 幅。首图另 4 次，8 球阀和 4 变送器保持。两格式保存各核 92 幅，均拒绝 32 幅，重号命中 264。复验程序拦截 9/9 人为变更。
- **交接**　工艺方核阀型、位号及无号例外，#278 核审阅，#195 回收并执行同版六项，#282 独立验收，#284、#184、#254 核实物。工程正确率、盲测及正式交付未验。仅本地提交，回退只撤本轮增量，保留原始判断与失败记录。OPEN。

### #285 第二批 · 原图成员和待核保护（2026-12-26，本机）

[验收口径](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8062857114) · [失败复现](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8064106258) · [口径与低盘记录](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8069009980) · [多段线证据](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8069940866) · [批次 P 的逐项读数与恢复](../../handoff/issue-285/batch-b.md)。

- **控制**　项目集成线 `cb9460fcb` 已含编译前置，专树合并点 `a5d172713` 保留首批 `7006ed3a4`。先查同版源码和冻结输入，控制两格式与首批的阀门结果一致。
- **失败到通过**　修正测试本身的 E0283 后复现双线只收 2/4、缺端面仍可配、孤圆只收 1/7、独立孤圆误配、分层 5/7、同类文字争用、混合图恢复 3/7。发现边框扩展多取 3 个尺寸，修后与控制逐项相同。四斜线缺两面、两点直多段线漏收、外侧附线漏记均先红后绿。中途报表变量重名已改并用原输出重算。D 盘降到 19.55 GiB 时暂停新批次，恢复 26.91 GiB 后补跑。
- **实测**　首图双格式双轮 12 阀、4 变送器保持，首图 4 处视图与历史 4 例独立待核。开发 92 幅共 368 次，两种比较各 184 对无差异。原图补入 23 幅 177 个阀体的 384 根线，含 29 个截止阀、148 个球阀。原 102 个带号闸阀保持。3,323 个图形中 2,511 建议、812 拦确认，另 120 条纯文字。常规 91 幅仍拦 32 幅，125 组、264 命中、139 超额。准确率及独立留出未验。
- **六项及专项**　Rust 8,483 过、0 败、137 默认忽略，双 Clippy 707 / 1,107 无新增，10 个 Rust 文件格式增量 0，架构 33 对、183 文件，Python 1,532 过。两项只读实图忽略测试双轮两格式共 8/8 通过。仅本地提交，按上述交接复核实物及发布，恢复时只撤本批。不代签。

## #183 · A183-1226-FIX01　同层阀门与端口复核（2026-12-26）

以项目集成线 f0a141d70 为基线。按 PIDREF-01 使用 SQ1 原图及 SQ5 同版资料。独立预期取自转换前的受控 CAD。手绘结果只作对照。原件、私有清单、版本摘要和回执留在本机。

**问题和修复**　同层球阀的六条阀体笔画被再次登记为管道，出现 8 段、0 端口。导出在构建管网前排除已放置管件的所属线。转成可编辑图时也排除所属笔画，保留自定义层的独立管道。成对外侧短线仅在两边各有唯一轴向管段、无支路干扰时作普通图形保留。无图框小样保留邻近的独立线。新检查参数见 [单阀离线复验](../../../scripts/sppid/inline_valve.md)。用预先固定的直线端点、端口名和所连对象检查，输入异常退出 2，预期冲突退出 3。默认不授权交付。

**先失败再通过**　Rust 首次三例失败，随后两例分别复现外侧线和普通线问题，再复现一例自定义层管段丢失。最终 7 项定向通过，含支管保护。Python 首批 26 例失败，后加的缺失绑定、普通线两项也先失败。最终新增 30 项通过。单阀与普通线 18 组，基线 8 组符合、10 组拦截，修复后 18 组符合。另有 PT、PG、TT、TG 四组双行位号。22 组各用受控 DXF 和从它另存的 DWG 各两轮，88 次符合限定预期。每图五件跨轮及跨格式一致。独立逐口核 72 次，仪表另核 16 次，28 项既有故意错误被拦截。仅为受控样本，不统计为整图准确率。

**真实图与原厂对照**　首图 DWG、DXF，普通和本图审定各两轮共 8 套。最初 32 项源清单缺审定设备，旧件同样失败，切换至已有独立锁定的 34 项扩展清单复核。五件与基线逐字节相同。普通 75 绑定，审定 80 绑定。12 只阀仅 16/24 侧有声明，7 个同轴候选和 1 个偏轴点仍待核实，未补造连接。参考库球阀主定义页与手绘件按图层、成员及引用对象换算为 20/20，PT 为 12/12。球阀目录选中另一页有 15 项，写出 9 个可绘成员。参考差异、端口与选型仍待同版原厂裁定。未将参考库计数作为自主文件通过依据。

**软件门禁**　首次因测试入口未在预期位置找到协作服务，12 项失败。在专树按摘要核实同版本测试服务后，协作定向 14 项通过。Python 首次有一项临时目录不合规、一项缺配套解析器。用本轮缓存配置和锁定的配套版本 b89a1ee86 重跑。
- `cargo test --offline --locked --lib` 退出 0，8,490 通过、0 失败、137 默认忽略。另跑 8 项相关真实材料专项，图面按两种输入分别执行，每轮 9 次，两轮均通过。涵盖 12 份空白模板相关检查、原图图形与模型、平台内保存重开、导出回读及历史 XML 严格校验。
- `cargo clippy --offline --locked --lib` 及加 `--profile test` 均退出 0，保留 707 和 1,107 条警告。6 个 Rust 文件用 `scripts/fmt-newhunks.ps1` 比对，新偏差 0。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，既有 pid 未分层。`python -m pytest scripts/sppid` 退出 0，1,562 通过，无跳过。
- 同一版本运行 `pid_convert` 的双格式双轮及独立 `pid_candidate.py` 检查。模板、符号、输入及预期按本轮编号重锁。回退保留基线和原始证据，在隔离分支撤回本单提交后用基线重跑，不覆盖工程图。

**验收状态**　[本轮进展](https://github.com/happyrust/pid-cad/issues/183#issuecomment-8088697815)。平台内回读已核。#185 的独立实恢复及环境、#186 的受管登记、编辑与冷开、#184 定制发布、#192 实际接收均未验收。保留 OPEN。

## #183 · A183-1228-ENTRY01　关联位号、原厂试开与复验（2026-12-29）

基线 2cdc69dcb，沿用本机 A 线专树。对照 SQ1、SQ5，按转换前冻结的输入、符号、模板、端口和用途分别验收。实际记录、原始图、私有清单、截图及其摘要保留在本机。未替换已登记图、直接写表或向外部送测。

**复现和修正**　单阀在 SmartSketch 打开时返回错误 5 和空文档。仅还原文档摘要仍失败。239 份去重参考文件的同类服务按文档索引定位，2,612 条同类标签均指向同一服务。失败件有索引而无服务登记。保留其他流的对照件补登记后可打开。正式写出复用原有服务序号，缺失时仅追加已安装类的登记，不写安装位置。重新核算未被显式索引且无上级对象的槽数，补齐符号和属性行到依赖对象的两条 0xF9 反向引用。未由手绘件回填内容。

- 先复现引用为零及缺服务的两次失败，修后写出器 60 过、3 默认忽略，后者用真实材料补跑。预检最初接受空服务表、指错服务和三份只改一个图面字符的错误件。修复后单阀、接管阀、两行仪表原件均过，错误件均拦截。另有四个合法分行、空格和注释例先失败后修正。
- 第二批反例中错误的英寸口径、多余的第三个标签引用均曾通过。新检查按同一模型比对显式英寸值，整数、分数、等值小数按精确数值核对。原始单阀图面仅带位号。另在内存给其文字附加口径，4 英寸通过、8 英寸拦截。无附加尺寸不推断。24 组对照的 278 条有效反向引用逐项核实。候选检查 120 项通过。

**原厂实测**　同一原虚拟机 SQL 测试站点，按[方案 A](https://github.com/happyrust/pid-cad/issues/185#issuecomment-8067492178)做工程外有限取证。

| 试验 | 结果与限制 |
| --- | --- |
| [直接写出与原厂选择](https://github.com/happyrust/pid-cad/issues/183#issuecomment-8157648563) | 单球阀、双侧接管阀及两行仪表用 SmartSketch 各独立冷开 2 次，均选中单个符号，核对位号、模型类型、模型和表示标识、图纸标识。接管件两条线读到管段属性，另一条无此属性。未验证工程拓扑。坐标和表示名接口仍有返回错误 13、9 的情况 |
| [单字改号](https://github.com/happyrust/pid-cad/issues/183#issuecomment-8160512674) | 仅改 CAD 中一个末字母后重导两次，原厂图形程序冷开两次，均读到新位号和新文字。PID 仅两个逻辑流变化。图纸标识和图元号保持，模型和表示标识随重新识别改变，未证明原地改号保留身份 |
| [另存对照](https://github.com/happyrust/pid-cad/issues/183#issuecomment-8160721990) | 工程外另存为 IGR，改名和只读试验出现 440。保留原名的独立可写副本均重开。属性和文字的末字母依次为原样 A/A、只改属性 B/A、两处都改 B/B。另存改变服务和依赖记录。原厂帮助警示 SmartSketch 保存 PID 有损坏风险，不在原件回存 |
| [SPPID 与退出](https://github.com/happyrust/pid-cad/issues/185#issuecomment-8161569910) | 三件均出现只读图面和文件不属于活动工程的提示，确认后关闭。原厂已有图的副本提示不同。尚未找到无来源 Plant 记录的独立 PID 原件登记步骤。导入依赖来源 Plant，迁移重建分开验收。早期清理后台图形程序时发送线程退出消息后曾异常一次，已停用此做法。最终 678 份存量文件无变化，图纸 2、表示 12、三个位号命中 0，临时规则和相关进程无残留，原网络配置恢复 |

**离线实物**　22 组受控样本，DWG、DXF 各两轮共 88 套，各组五件跨轮及跨格式一致。独立复核另含改号 2 套和首图 8 套，共 98 套。普通首图符号 45、绑定 75，带本图审定设备时符号 50、绑定 80。两种模式均只有 16/24 侧阀端声明，未补造另外 8 侧。重建转换器后另核 16 套小样、2 套改号和 8 套首图，26 套的五件逐字节一致。22 组双格式双轮及 98 套独立结果复跑一致。上述分母有重叠，不相加。

**软件门禁**　同版专树，按空间和独占锁串行。首次全库 8,480 过、12 失败、137 默认忽略，失败集中于协作服务未在测试查找位置。构建同版服务并核对测试副本后定向 14 过。一次排队超时后重新按锁排队完成。Python 首轮最终增量有一项因缺配套解析器跳过，指定 b89a1ee86 后单项及整套重跑。

- `cargo test --offline --locked --lib` 退出 0，8,492 过、0 失败、137 默认忽略。另用 `-- --ignored --nocapture` 补跑 8 个相关用例，版面按两种输入分别执行，双轮 18/18 通过。覆盖真实种子写出及边框、原图和模型对应、保存保护、位置、平台内编辑存回重开及历史 XML 严格回放。其余 129 项未计入通过，本机按用例登记。
- `cargo clippy --offline --locked --lib` 及加 `--profile test` 均退出 0，707 / 1,107 警告，与既有基线按消息、文件和源码行比对无新增。8 个 Rust 文件用 `scripts/fmt-newhunks.ps1` 对 Git 原字节基线，新增偏差 0。`python scripts/arch_check.py report` 退出 0，33 对、183 文件，沿用既有 pid 未分层提示。`python -m pytest scripts/sppid` 退出 0，1,582 过、无跳过。
- 本机证据索引为 verified-guest117、checks123、Matrix115、recheck115、real106。回退仅在隔离分支撤回本单增量，保留原件、失败证据和既有现场数据，用原基线和同一输入重跑。

**验收状态**　#185 同批独立实际恢复、最低权限、受控中转和运行器待验。#186 需受支持的独立原件登记、业务属性编辑、保存退出并由管理器冷开两轮。受管 0/16、正式 0/8。#184 指定 SPF 发布及 #192 接收、重投和升版仍待实证。保持 OPEN。

### #183 原机登记对照与三文件导出复核 · A183-1229-CHECK01

- 同版原机只读复查。测试站点 4 条工程绑定均指向来宾本地 SQL Server，使用共享内存。2 张登记图的备份副本中按属性记录核得 12 个唯一图元与表示组合，10 个有模型、2 个无模型，均与库内引用相符。单张对照的 6 个表示关联 3 个模型，位号全空。另一张图有 3 个表示沿模型关联到 2 个非空位号，含两个表示共用一个模型。对应文件属性记录未见 ItemTag，不能把数据库读数计为文件直接读号。按标识去重的记录核对未判定全部历史流的有效性。
- 单阀、改号、两侧接管阀和仪表四组的文档、表示、模型和所查位号在测试工程中均未命中。Drawing Manager 的 View 需要已有版本，自动化示例依赖工程库。未发现适用于任意外部 PID 的独立校验入口。没有重复试开，保留原 SPPID 显图后报工程归属的结论，文件有效性与 SPPID 对象位号仍待验。两份备份记录与只读副本复核一致，退出时 678 份文件无差异，2 图 12 表示，未更改网络、工程或业务数据。
- 先红后绿。原非出图路径可放行转换后被改名的模型。首图按已核 12 个阀模型两两交换名称，旧 Rust 联查拦截 0/66，新联查 66/66，每组定位两处不符。12 套封存正例合计 626 个表示通过。同图改号前后及异图两组双向错配，修复前后均拦截 4/4。CLI 与桌面共用交付路径重读当前字节，按图元、表示、模型比对 ItemTag 与模型 Name，核表示归属与 Meta 文档版本关系。双空仍留工程复核，XML 单出没有 PID 可核。测试覆盖共享实现，未另做桌面实窗回放。
- Rust 全库 8493 通过、137 默认忽略。首次缺协作测试服务，补齐后复跑通过。双 Clippy 均退出 0，707 / 1107 条告警。三文件新增格式偏差 0。架构报告 33 对、183 文件。SPPID Python 初跑存在依赖和临时目录问题，首次复跑 1581 通过、1 跳过。指定配套解析器 b89a1ee86 再跑 1582 通过，无跳过。
- IDA 互操作沿用同版帮助和文件差分，未获得新的原厂文件级拒绝诊断。正式恢复、同版独立发布和平台接收仍待验。未推送、未外发送测。

## #184 · 第四轮自主 XML 与 #190 同版映射复算（P1-1228-R2）

[范围、反例、命令和复跑](../../handoff/issue-184/offline-audit-1228-r4.md) · [业务交接](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8156459026) · [上轮实物](../../handoff/issue-184/offline-audit-1224-r3.md)

- **基线**　远端和专树起点 `f0a141d70`，pid-parse `b89a1ee86`。仅 B 线独立诊断、测试和交接。SQ4 三件 04.02.17.01 与 SQ5 三份相同 M1 分别复核。未改发布配置、解析依赖或生产入口。
- **先红后绿**　行为反例先有 7 项失败。后续错厂、视图、缺所属类、信号端位和同长换表 5 项失败，末批型号冲突与缺列表 2 项失败。修后新增 96 项通过。Python 3.12.13 九文件专项 306 / 306 两轮通过，均 0 失败、0 跳过、退出 0，早期 PDF 依赖跳过已补跑。四文件 Ruff 检查和格式退出 0。
- **定义**　1,921 条映射边、1,499 个目标。缺 112 个，50 个有正向属性路径、62 个待查。另有 1,022 条属性到列表引用中的 6 条缺 3 个列表。694 条属性路径中 265 条带处理条件。58 条层级链、87 节点、77 相邻边。端点全局 58/58，组件 57/58。独立检查首版查询引入 55 个空键，改按原始边复算，两轮及第三份 Map 的使用分组一致。
- **实物与记录**　旧首图双格式双轮每套 75 个绑定、12 阀，小端反例 150/150 拒绝。R3 `b7dfaa312` 项目库 92 幅封存记录每组 42,056 对象、35,144 条业务关系、22,276 绑定、2,687 阀、55 项泄放压力。78,101 次枚举使用分为带条件字段路径 15,209、仅目标 36,049、仅类变体 26,843。旧三图默认 / v1 / v2 严格格式问题 24 / 6 / 0，v2 仍有 18 处组件缺口及 1 处重复 End。两轮统计退出 0，XML 诊断均退出 1，回读一致。#285 全集 92 幅已分序，带号与建议数相差 162，仍待核图。
- **OPEN**　未取得新版首图及图集同版五件与独立来源回执，整包仅合成联检。历史 19,026 项严格差异仍保留。#195 负责共享六项，#230、#231 待集成复验。#189 生效证据、#190 余项、#191 受管同图定制发布和 #192 独立发布接收待验。未操作现场、发布、投递或代签。回退只撤本轮原子提交，保留本机按单按轮证据。

## #184 · #190 未解映射目标逐项复算（P1-1229-R8）

[分组、首个实物差异与复跑](../../handoff/issue-190/target-audit-1229.md) · [上轮实物](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8170332101)

- **范围**　远端和本地远踪 `f0a141d70`，本线 `5dc6f20aa`，依赖 `b89a1ee86`。仅增加 B 线独立工具、合成反例与交接。未改发布规则。
- **先红后绿**　跨列表及编码等 8 项、作用域和去重等 9 项、错层和类冲突等 7 项先失败，修后新增 75 项通过。Python 3.12.13 十文件双轮各 381 通过、0 失败、0 跳过。Ruff 检查和格式通过。实物附查的整数计数读取错误已修正并复跑。
- **未解 112 → 112**　正向属性路径缺失 62 项、部分作用域满足 40 项、全部路径作用域满足 10 项。父值在用 26 项、仅同根 76 项、未见 10 项。无直接命中。189 条单位边两侧匹配。12 组诊断均退出 1，第三份 Map 独立复算 1,344 条记录，差异 0。
- **实物**　首图每套 13 次、图集 20 幅每组 297 次父值使用。按成功子集封存代号排序，第 1 幅带前身风险，连接件和过程点各净减 6。无风险标记的第 7 幅有同图元号换模型与表示，第 8 幅枚举增 6 减 3。均无证据归因于未解目标。
- **OPEN**　其余 72 幅实物、6 幅前身风险、默认和旧配置复验、3 个列表及 1 组组件端点仍待核。#189 交生效依据，#191 核同图定制发布，#192 独立接收，#195 统筹共享六项。未投递或代签。回退只撤本次提交，保留证据。

## #184 · #183 联查影响与多表示反例（P1-1229-R10）

[证据、反例与复跑](../../handoff/issue-184/binding-audit-1229.md) · [修复交接](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8184167108)

- **版本**　B 线 `954dc7add`，共同起点 `f0a141d70`。只读对照 `a06bfcae5`，未合入或运行 A 线代码。仅新增本线独立核验和测试。
- **反例**　合成件先修正严格格式。正例通过后复现额外活动绑定漏检，补根流、同名异模型、共享模型多表示、孤立表示和父值归属检查。新增 50 项通过，0 失败、0 跳过，Ruff 两项通过。
- **实物**　26 个目标对应 2 个在用父值。图集每组 77 个仪表宿主各 1 个表示，51 个双空，26 个带名中 2 个同名异模型。另 220 个管线宿主无直接表示。两组实物内存错挂与两组孤立反例均拒绝。12 组逐图复核一致，未见共享模型真件。
- **OPEN**　未修改映射或发布规则。待 #183、#195 提供获准的同版共享模型三件及独立预期，保留前身、剩余实物、生效配置、指定发布、独立接收和组合门禁要求。回退只撤本轮提交，原件与证据保留。

### #271 · 编辑等级后保持三类阀利旧标记（2026-12-29 UTC）

- **版本与范围**　参照 `f0a141d70`，专项父版 `a59927d9d`。仅修改属性面板、PIDSETPROP 和手工覆盖的字段保存，保留未编辑值的 JSON 类型。没有放宽读取或发布判据。见[回归与交接](../../handoff/issue-271/P1-1229-reuse.md)。
- **先红后绿**　Windows 完整产品库精确四项先失败。真实撤销重做经双格式字节重读的 192 组有 48 处利旧标记类型变化、24 处状态二元组变化。内置闸阀独立磁盘冷开 24 组有 12 组失败。修复后两组全部通过，产品定向合计 17 过、0 败、0 忽略。回执检查自测 31 过，实测日志核足 13 项。四文件增量格式 0。两批产品库各 68 条告警。
- **待验**　合成及内置样例只验本地 Data XML。三项实物未启动。实际工程库、原生 PID、发布接收和共享门禁按 #195、#184、#284 及原分工继续。未启用 #272 继承。仅撤本次增量可回到原专项父版。整单 OPEN。

### #249 · P1-1228-R3 · 核对冻结母图、首图原始构形和开发集配对（本机，OPEN）

参照 f0a141d70。四母图、首图双格式、92 幅开发图各两格式与同版清单逐件相符，独立两轮复算一致。首图 DWG、DXF 原始记录各 711 条，独立 DXF 可比 670 条，缺失 0、字段差异 0。先固定原文、成员及几何，随后才查写出和手绘。缺输入、换字节、错提交、错图幅、重复行及坏计数六类均拒绝。#285 表 3,323 图形，2,511 建议、812 待核，650 未配号。同号 32 幅 125 组 264 命中，另 43 幅无重号仍有未配号。历史 104/93 及备份异版留原账，未重新认定。

### #250 · P1-1228-R3 · 逐幅比较两轮准备结果和边界警告（本机，OPEN）

参照 f0a141d70。两轮分别 prepare-only。各 96 幅，常规 91、流程 1、图例 4，双格式逐件及分幅观察一致。开发集 92 对相同，无缺项或额外对。33 幅有警告，跨框 30 幅 138 次，共用 8 幅 26 次，重复 2、重叠 1、疑字 1。复用轮次、错帧、遗漏及错计数反例已覆盖。默认及项目资源、双入口、取消重试和逐幅五件仍等 #257 同版名单与 #253 实窗。

### #254 · P1-1228-R3 · 隔离读取首图原生标签并独立校核伴随文件（本机，OPEN）

参照 f0a141d70。先封存原图，再离线单读 40 个 PID，最后核 Data、Meta 和平台读回。累计 1,900 个符号、480 个阀的模型、位号及所属文字相符。每套 17 组双行共主，16 组有原图文字句柄，B16 缺文字句柄、宿主偏约 7.6453。B06 和 B14 同名异主。模型属性正确却借用文字的反例先失败，补强后拒绝。独立复核错版 8、错号 8、二进制反例 32 均检出。平台混配错版仍见 64 次类型、248 次来源变化，需读入负责人判定。四处视图、锚点、真实双图切换及原厂回执待验。

### #242 · P1-1228-R3 · 区分阀门物理侧、端口和未改号升格路径（本机，OPEN）

参照 f0a141d70。新增隔离示例 pid_first_promotion 及逐侧核验。首图 12 阀 24 侧，14 触及、8 偏移、1 竞争、1 无邻线。直出及两个合法单改号对照各记录 16 侧。无改号升格及冷开均为 10 侧，三条双端短管对应 V04 上与 V10 下、V06 上与 V11 下、V08 下与 V12 上。V01 上 End2 转 End1，端口仍为 2。V02 下、V07 左、V12 下另失对端。历史 7/24 不作现值。保留缺证、端序、重复占用、Tap 与错口径反例。开放、错接与遗漏待工程核准。

### #243 · P1-1228-R3 · 核对设备管颈来源、管口宿主和支路端点（本机，OPEN）

参照 f0a141d70。上三下一共四处。显式审定 20 套、80 次管口核对，宿主、端序、位置及朝向一致，普通组未带入审定设备或管口。无改号升格及冷开 N4 管口在，短管失去根部阀对端。入口至 V07 右侧约 1.75288，缺独立外接证据。已测错宿主、同距竞争、复用管颈与重复臂。入口、正式管口类型和批准排除仍待验。

### #244 · P1-1228-R3 · 逐臂核对清管三通、根部阀和网络分支差异（本机，OPEN）

参照 f0a141d70。直出三通和根部阀候选分别有 3、1 个端点关联，未改号升格及冷开均为 0。分支 6 变 5，消失站点原图有 4 端点和 1 内部线竞争。五处保留站点中四处共 11 个臂位改变，9 个失去管号及 DN150，3 个反向，重合 1 个。曾只按站点计数，新增方向与逐臂归属反例后能检出。真实分接、重复笔画、引线和桥接须工艺确认。

### #251 · P1-1228-R3 · 对齐首图线路、阀侧路径和分行文字位置（本机，OPEN）

参照 f0a141d70。首图四个变送器配准，九条管号文字均保留。V01 双侧 DN100，分支主管两臂 DN150。直出 11 侧径一致、5 待核，未改号升格 7 一致、3 待核。V12 下路径约缩短 3.048。手绘仅对照，原生参考属性缺 ItemTag，独立核文档与 Data 后，阀端 End1/End2/Tap 为 3/3/18。V07、V10–V12 视图不同，V09 口径文本不同但数值相同。错序、错向、同名异主和分支消失已测。未扩展独占流程，支路边界、变径、全图集实测和每阀 13 项必需字段仍待。

### #240 · P1-1228-R3 · 封存首图五路径核验、逐侧差异和复跑条件（本机，OPEN）

参照 f0a141d70。[交接和逐项读数](../../handoff/issue-240/README.md) · [24 侧表](../../handoff/issue-240/sides.csv) · [复跑命令](../../handoff/issue-240/replay.md)。依据 #240 交接 8156448005、#195 调度 8157695530。仅改本线核验工具、合成回归及脱敏资料。

- 实物按双格式、两种设备处理、双轮、五路径冻结 40 套 200 件。40 套在对应路径中逐件重复一致，8 组升格与重开一致，16 套与直出出现逐侧或支路差异。24 份保存 CAD 各复核 711 条，16 个合法单改号各变一条目标属性和一条文字。8 个非法双后缀退出 1，无交付残件。逐侧表复核覆盖 960 个观察位，原始证据及固定摘要保留在本机对应单号的轮次目录。
- 定向先红后绿。首次缺模块，随后换控制阀、同物硬链接、同站点改臂、只留属性却缺原生文字四例实红。补强后 74 项过，合并 10 个既有相关测试文件共 495 项过、0 失败、0 跳过，退出 0。40 套实物复读和两轮分幅复算均退出 0。手绘辅助探针报文档不唯一，独立读取 UTF-16 文档属性与 Data 的两轮一致，辅助路径保留未通过记录。
- Rust 1.102.0-nightly、Python 3.13.17。独占锁内离线构建 5 个 dev 示例退出 0，库 42 条警告，新增探针无警告。rustfmt 与增量格式无新增，架构报告 33 对、183 文件，22 个 Python 文件格式与 F、E9、I 检查通过。本线未重跑全库、双 Clippy 或全套 SPPID，#195 负责同版共享门禁与相关忽略项。#255 等 #278 稳定后核八视区，#253 等同版 Windows 程序、锁库和正式通过名单。原厂、发布和接收未验。
- 下一步由 #241 协调无改号升格差异及工艺核定，#240 复核同版实物。回退按本轮本地提交相反顺序撤销工具及资料，保留原始证据和历史工作树。未合并、推送、送测、签收或关单。

### #241 · P1-1228-R5　首图升格首次丢失层（2026-12-28 UTC）

- [接续](https://github.com/happyrust/pid-cad/issues/241#issuecomment-8167181476) · [复跑、分工与回退](../../handoff/issue-241/README.md)。基线 `f0a141d70`，沿用本线 `a041e9e2d` 封存的 SQ1，双格式、普通及显式审定、两轮共 8 组。#283 `d2f05d757` 按独立账本与代码核对，未混入候选。
- **先红与定向检查**　新核验用例首次执行缺方法，退出 1。补齐后 `python -B -m pytest -p no:cacheprovider -q` 指定首图用例 86 过、0 败、0 跳过，含本单 12 项。持锁 `cargo build --offline --locked --example pid_first_stage` 退出 0。示例 rustfmt 及本单 Python Ruff 检查退出 0。仅核验工具及资料，生产未改，#195 同版六项及忽略项待验。
- **实图**　40 套已逐件核对。每组识别 38 段，作者主遍过滤小于 2 mm 的 3 条独立双阀短管，其余 35 个跨度与作者表完全匹配。未改号升格及冷开 16→10 端，单改号可回放至 16 端。16 份作者表冷开 160 端不漂移，8 份作者 DXF 独立核 80 端。120 次短管观察中 72 有绑定，48 仅有图形。实图差异检测退出 1，8 组均复现。
- **最小反例**　两阀一线正反画两轮，每轮 1.5、1.999 mm 共 4 例直出 2 端、作者 0 端，2、2.001 mm 共 4 例均为 2 端。两轮各退出 1。交作者升格负责人处理管段准入，分支、入口及工艺意图待判，未动 #183 写出，保持 OPEN。

### #241 · P1-1228-R6　双阀短管升格和无号末段（2026-12-29 UTC）

- [判据、逐侧差异、复跑及回退](../../handoff/issue-241/README.md)。参照 `f0a141d70`，本线父提交 `9d46285d6`。核过 #183 与 #283 本地增量，未发现同项修复。只改作者升格的段准入、归属、无号标记读取及定向测试，保留普通 2 mm 保护和两个回退。
- **先红后绿**　旧版正反向 1.500、1.999 mm 四例直出 2 端、升格 0 端，2.000、2.001 mm 四例正常。新增边界单测首次失败，退出 101。初版恢复表内 16 端，导出只有 15 端，既有冷开回链断言失败。无号末段归属修正后该项通过。再用两阀自带标注复现无管号时异径误接，正反向均误收。最终版 2 与 4 英寸两例均拒绝，2 与 2 英寸两例均双向保留，原 8 例均有 2 端。竞争、符号成员、交叉、错向、错桥、非管层及短多段线反例通过。
- **实物**　同一已核首图双格式、两模式、两轮、五路径，共 40 套 200 件、960 侧。每组 38 条识别段全部入表，重复新增 0。16 套未改号升格和重开均从 10 恢复到 16/24 侧，保留原 160 端并新增 96 端。三条短管 120/120 有绑定。16 份作者 CAD 冷开 256 端双向一致，8 份 DXF 独读 128 端，8 份工作副本无作者表。24 套对照逐件不变。相对修复前共 136/200 件逐字节一致，异径保护前后 200/200 件相同。无号末段 1 条拓扑宿主变化、导出仍无号。文字和符号放置对齐，PDF 一段端帽和接合样式变化。
- **定向验证**　Rust 1.102.0-nightly，独占锁下离线构建 5 个示例，升格模块 54 过、0 败、4 忽略，其中首图双格式冷开和改号回存另跑 2 过，余 2 项大范围改号验证按分工未跑。首图 Python 86 过、0 败。库构建 42 条警告，测试构建 68 条警告。4 个 Rust 文件新增格式偏差 0。架构报告及基线差分 33 对、183 文件，无增量，既有 pid 未分层。#195 统一复验同版全库、双 Clippy、全套 SPPID 等门禁。
- **未验与回退**　每套仍缺 8 侧记录、5 个口径待验。与直出相比有 1 侧端序、3 侧对端及其中 1 侧几何差异，分支 5 对 6。管口入口、三通和根部阀、图面及实窗、工艺裁决均独立待验。保持 OPEN。只撤本次提交，保留旧版专树和各轮证据。

## #184 · #271 利旧状态二元组与双格式复核（P1-1229-REUSE）

[复核范围、验法与恢复条件](../../handoff/issue-184/reuse-audit-1229.md) · [#271 交接](https://github.com/happyrust/pid-cad/issues/271#issuecomment-8196057598)

- **版本**　B 线父版 `812d19aaa`。远端和远踪 `bf594dd22` 未含 `8a5e63b1d`，本地集成 `ad789d712` 已含。仅只读比对产品代码。
- **先红后绿**　合成件先见缺接口、两格式同增未列管件、空白身份及来源变体或类错配漏检。补核完整四阶段与两格式，三族 96 份、闸阀三种口径 24 份均为合成投影。本线定向双轮各 156 项通过，0 失败、0 跳过，Ruff 两项通过。
- **实测**　历史 92 幅投影 2,687 阀，50 个利旧分布在 6 幅，均未进入现有成功子集。参照 20 幅每组 302 个目标阀和两套首图各 12 个均新建，双格式双轮逐实例一致。20 幅内存反例 4 类各 302 次，1,208 次均拒绝。双轮复跑汇总一致。
- **OPEN**　原始作者属性未随现有实物提供。#271 报告的产品测试与本线独立回读分列。待 #271、#195 交修复版四阶段原件、冷开件和独立清单，#230、#231 补 72 幅。生效配置、未解映射、指定发布和独立接收仍待各线核验。回退仅撤本次提交，保留本机证据。

## #272 · 复核 #271 利旧修复

- [独立复核](../../handoff/issue-272/P1-1230-reuse.md) 旧双格式 4 份错误 XML 被新判据拒绝，旧失败批次 6 份 DXF 复现类型变化。#271 修复版封存产品日志 17 过，成功图纸未留存。本线检查器先红后绿 50 过，8 项产品用例仅收集。
- 未修改生产规则或启用继承，待同版组合候选及工程依据。原始封存件只读保留。

### #283 · P1-1228-R3　配对阀改号和失败保护（2026-12-28 UTC）

- **对象与基线**　[调度](https://github.com/happyrust/pid-cad/issues/283#issuecomment-8156443743) · [A183-1225-RDP03](https://github.com/happyrust/pid-cad/issues/195#issuecomment-8065782235)。项目远端与跟踪引用同为 `f0a141d70`，已含 #283 的 `838b44966` 和 #264 的 `097216f3e`。#183 本地 `2cdc69dcb`、`1b494b631` 另线核过源码，未合入本候选。仅取 E 线已封存的 SQ1 双格式首图和种子，固定合成测试符号库。原件、锁、摘要、命令及结果按单按轮留在本机。
- **先红**　`cargo test --offline --locked --lib -- issue283_paired_valve issue283_invalid_suffix --test-threads=1` 两项失败，退出 101。DWG、DXF 各用普通设置及审定设备设置跑两轮。合法改一处，两路均保留 12 阀的 16 个连接端口、3 段阀间短管。尾号再加一个字母后，工作副本 8 次拒绝，普通作者 8 次都成功落盘。配对回放失配后进入通用转换，三段小于 2 mm 的线仍能按坐标找到，模型绑定均消失，六阀各失一端，已连端口降至 10。总绑定反从 75 / 80 升至 79 / 84。另有错库锁及坏模板 4 次留 CAD，跨类型 2 次误放行，普通作者合法文件的 Coverage 未带最终 PDF 字节数。
- **修复**　导出前核对转换来源、独立文字和原阀号。两路复用既有阀号解析，保留前缀、3 至 8 位数字和可选单个大写字母。尺寸及利旧附注留在原文。首版误拦已有重号消解，补红测后仅为仍有同类同原号对象的作者保留已有消解编号，独立改号仍拒绝。示例两路共用同卷暂存、冷开、五件校验、原图版本复核和禁止覆盖的发布。原图重号按 #264 约定保留空目录。工作副本标记未审定。未改 A 线写出、身份模块、#264 独立核验脚本和管段阈值。
- **同版复验**　用 `cargo build --offline --locked --example pid_convert --example pid_author_replay --example pid193_probe`，原图直出作对照，分别跑 `pid_author_replay` 及其 `--working-copy`。每种设置固定相同源图、目标和输入摘要。两轮 8 套直出及 16 套合法改号共 120 件、1,860 条绑定。逐一回读 PID、Data、Meta、Coverage 和 PDF，按原标识归一化比较关系、端点和图形，普通 75、审定设备 80 条，均保留 16 个端口、30 个管连接器和 3 段短管。16 次异常尾号及 24 次占用、错锁、坏模板、跨类型、重号目标和缺原号均退出 1，无新残件。旧 PID 对新 Data、新 PID 对旧 Data、旧回执对新件各拒绝 16 次，Meta 可相同。另在暂存后对测试副本等长换版、删除、抢占目标各 8 次，全部拦截，旧件不变，8 次未变对照成功。
- **定向检查**　`cargo test --offline --locked --lib -- issue283_ --test-threads=1` 16 过。扩展组含上述用例及去重、打包、桌面队列、源图和回滚，100 过、0 败、4 默认忽略。另单跑 `verify_original_pair_after_promotion`、`real_tag_sync_inventory` 各两轮通过，后一项每轮 2 图、2 次编辑、漂移 0。其余私有映射选择和 #264 双控制待相应输入。Python 回执槽、身份预检、预检回执、交付构造、工作网络和阶段一网络六组共 234 过。以上成功命令退出 0。七个 Rust 文件格式增量 0，架构报告与基线相同，33 对、183 文件。`git diff --check` 通过。
- **边界与回退**　未改号升格冷开对照只证明作者拓扑自身 10 个绑定端口均回写，直出参照有 16 个，交 #183 / #264 核通用升格与短管。#195 在共同候选补全量和双 Clippy，#230 / #231 重锁并独立双轮，#284 核真实库。真实桌面窗口与生产 CLI 换版、完整批次、原厂和接收回执仍待验。保持 OPEN。回退仅撤销本单原子提交，保留原图和隔离证据。

### #283 · P1-1229-R8　整批失败与回执保护（2026-12-29 UTC）

- [调度](https://github.com/happyrust/pid-cad/issues/195#issuecomment-8179195348)及[分幅合同](https://github.com/happyrust/pid-cad/issues/250#issuecomment-8169807825)。从本线 d2f05d757 接续，父版 f0a141d70。复读共同参照的两种资源各两轮，分幅清单、识别顺序、排除项、首错位置和磁盘实物一致。首错在第一幅放行图，正式件和暂存残件均为零。原摘要没有逐项执行记录，余 58 幅按首错停止逻辑推定。重号超额按每幅命中数减组数核对。保留全部原始失败，未重导全图集。
- **先红后绿**　真实缺号图放在两张对照图之间，CLI 虽返回 1，旧版仍生成与成功子集相同的材料表、回路表。两表合报和各自单报共误写 4 件。现按整批回执拦截两表，保留失败摘要、逐幅诊断和合法成功件。相同反例零误写，成功对照两表逐字节不变。分幅回执先后复现 18、9、4 项漏拒，补逐项状态、检查及对象关系总数、输入版本、Coverage、独立实物和空件检查。旧版桌面摘要只核已有字段，新增逐项记录须完整。保留原桌面首错停止与 CLI 逐幅继续。
- **实图**　冻结同版输入、种子和项目库，DWG 与 DXF 各两轮，每轮队首、队中、队尾同一缺号图及全成功对照。桌面 iced 控件与后台任务、CLI 各 16 批。12 次异常各保留桌面 0、5、10 件，未执行 2、1、0 幅，CLI 各保留 10 件并退出 1，无整批表。失败或未执行项零新件。两端共有 100 件逐字节一致。桌面占用重试 12 次、CLI 16 次，原件均保持。首图另做双入口双格式双轮，8 次合法，换版、删除、占用、写盘失败共 32 次均拒绝，40 个旧件未变。独立回读 8 套对照件、552 条绑定，通过文件核对，未做原厂签收。
- **定向检查**　独占锁内运行 cargo test --offline --locked --lib --no-run 和 cargo build --offline --locked --example pid_convert。定向 Rust 两轮各 34 过、0 败，唯一默认忽略的 issue283_replay_delivery_queue 已按上列 16 批单跑。回放用 OCS_REPLAY_QUEUE 指定有序隔离副本，OCS_REPLAY_FAIL_AT 从 1 计失败位置，0 表示成功，另设全新 OCS_REPLAY_DIR、OCS_REPLAY_SEED 和已锁项目库。Python 五组 217 过，含分幅 51 项。CLI 公开文件边界 20 过，清单保护 9 过。四个 Rust 文件新增格式偏差 0，架构与上轮相同。D 盘不足门槛时中断的复验均在恢复后补齐。完整读数、程序和输入版本、原始回执及失败日志按单按轮留在本机。
- **保持 OPEN**　对照 #281 的 68f3bd4e8 独立接口，合成回放正逆序均为 15 隔离、77 缺确认，缺证据在预检和发布前都被拒绝。未把合成凭据接入正式链路。#195 组合候选须含身份模块及可信完整前身、批次锁、项目确认和撤销状态，公共保存入口再联验。#257 工程裁决、#230 全量六项及双 Clippy、#231 同版独立复验、真实窗口、原厂及接收待验。仅撤本轮原子提交可退回本线 d2f05d757，保留原始失败和隔离证据。

## #290 缺件申请与局部补绑（独立分支，待联调）

基线 `f0a141d70`。复用 #238 的映射文件、来源身份、决策簿和保存冲突检查。只改 `src/io/pid_convert/mapping/`。#274 负责工坊页面和自建修订，#278 负责映射页面与局部确认，#287 负责视觉。当前无新增可见界面。

- 先红后绿。独立 rustc 探针取实际 CSV 函数，构造争用且待复核的来源。原实现产生表头和一条误报，修复后只剩表头。探针替身仅验证 CSV 过滤。两项既有映射界面契约直接运行通过。架构报告 33 对、183 文件。
- Rust 验证情况。未启动。排队期间 D 盘降至 19.97 GiB，按约暂停。 全库、双 clippy、SPPID 套件及共同候选双轮另验。合成测试覆盖一件三处、拒审、修订、撤回、损坏、重复导入、同名异版、部分选择、重开与恢复。合成项目锁使用测试数据，不能作为实际安装证据。
- #278 从同一项目的已保存缺件决策调用 `File.workshop.request`，传入用途类型与编辑权限。只把真正缺件交给工坊。#274 用 `requests` 读取申请，用 `submit` 送审候选库的确切目标。用 `review` 传入所见历史长度、操作、经办人与依据。每次变更在副本上完成，再经 `Store::save` 保存。仅在授权会话使用，调用方负责真实身份和审核权限，导入仅限可信工程记录。
- #273 仍须独立预览与安装。#278 重读当前申请后调用 `affected`，以明确选中的来源 ID 调用 `preview`，确认时重新获取有效记录并对决策簿副本调用 `confirm`。沿用桌面原有版本检查、图纸暂存、撤销及保存。确认只更新决策簿。拒绝过期或冲突时丢弃副本，重新读取。未修改默认库或工程原图。
- 待验。需 #195 协调页面接线、工程授权及同版实窗。PIDREF-01 只读索引已查，历史代号对应关系尚待核实。尚未核准同源样本与实际修订。待原图独立判据固定后复验 DWG/DXF、应用撤销、冷开和再导出，由独立人员复读 PID、XML 及非目标对象。不涉及原生分析。回退时保留本版映射文件，恢复先前备份并撤回本单提交，避免旧版写回丢失新增字段。

### 2026-12-30 · #290 专树续验与 #278 隔离复核

承接本单 `c67b6e1e0`，共同基线 `f0a141d70`。保留上一轮磁盘中断及首轮原始失败。此次只检查映射模块，未修改页面、项目标准、原图或其他工作树。

- 同图同版按实体、原文句柄和去掉首尾空白后的位号核对，位号忽略 ASCII 大小写。无预置拦截时两处共用位号，旧清单输出 3 条，预期仅第三条。Rust 首轮 19 过、1 败。修复后同号、同原文均只剩 1 条，跨图同句柄分开。已核准元件的原块名与意向别名不一致也不会重复申请。
- 专树 21 项通过。合成项目新增一件，预览仅列 3/5，确认只改三处，保留两处例外。另选其中两处时保留第三处。覆盖退回修订、拒审、撤回、只读、损坏、重复导入、同名异版、换图、重读及恢复。审核历史和所选实例在确认前重新核对。调用方仍须从可信来源取得人员身份、权限及最新记录。
- 只读取 #278 的 `51eb4dfbc`，在独立样例重建两方源码。首次漏带编译资源 `web/discussions.json`，补齐同版文件后 30 项通过，含上述 21 项、#278 的 8 项普通回归及一项组合检查。组合检查覆盖三处球阀登记、原文归属变化、争用、仅余一处可申请和凭据重读。组合名单校验首次误在样例目录运行，已从专树对原日志逐名复核，两轮均无漏项、多项或忽略项启用。未采用其他轮测试产物。
- 复验时按仓库约定核对磁盘、缓存路径、在跑进程并取得独占锁。运行 `cargo test --offline --locked --lib io::pid_convert::mapping:: -- --test-threads=1 --skip mapping_private_pair --skip library_real_mapping --skip read_only_pilot_pair --skip replay_changed_members_and_holds`。专树 `cargo clippy --offline --locked --lib` 及追加 `--profile test` 均退出 0，主库告警 707／1,107 条，映射目录无诊断。五个 Rust 文件增量格式偏差 0，架构报告 33 对、183 文件，既有映射页面契约 2 项通过。
- 接入时先保留 #278 原文、失效凭据、逐例核对和保存版本检查，再叠加 #290 自基线起的净改动。缺件清单在上述过滤后排除争用、缺号和待核来源，再统计数量。#290 的用例放在工坊子模块，原映射测试文件与基线一致。局部操作对所选子集调用 `Book::preview` 和 `Book::apply`，不手工拼装预览。#278 后续 `8ce69e4ee` 未改映射。与 `865b072a5`、`4eb51a6de` 仅做文本预检，保留原账本整份内容，最后只追加本单段落一次。
- 本机证据代号 `P290-1340`。保留 `exact-red`、`exact-green`、`exact-pair`、`asset-pair`、`quality-clippy`、`quality-clippytest` 及名单、独占锁和输入核对记录。回退保留原映射及备份，撤回本次增量。待 #274 工坊和工程人员提供真实获准修订，#273 锁定实际选用版本，#278 完成同版页面接线和撤销。待获准同源 DWG/DXF、独立原图判据与实窗时段后，验证冷开重导及 PID、XML 和非目标差异。全库、SPPID 全套及 #201／#230／#231 共同候选另验。本轮未做原生分析，未签收。

### #292 项目、转换待办及工程清册联动（2026-12-30，本机）

[任务](https://github.com/happyrust/pid-cad/issues/292) · [复验步骤、反例及恢复条件](../../evidence/issue-292/README.md)

- 基线 `f0a141d70`，业务提交 `727adefc6`。同名批次串入旧配置和缺失输入丢当前结果两例，独立测试桩先失败再通过。原全量 8,477 过、13 败、137 默认忽略。核对同版协作服务及查找目录，12 项协作与 1 项切图逐项命中通过，最终全量复核同名项。
- 仓库公用 DXF 和 DWG 批量回归通过。合成图四类对象定位、改名、撤销、另存重开以及两次 15 册交付通过。主数据缺项、项目成员未打开、旧指纹和删除反例通过。隔离桌面两轮编辑与重开后清单一致。后台点击未验证选中，保留现场键鼠复核。
- 最终 Rust 8,493 过、0 败、137 默认忽略，双 Clippy 退出 0，警告 707 / 1,107。13 个 Rust 文件格式新增差异 0，架构 33 对、183 文件，pid 未分层。配对解析器后 Python 1,532 过、0 跳过。#278、#290 联调及 #201、#230、#231 共同版本验收待续，未签收。

## #288 · 双主题规范与代表页（2026-12-30）

[复核方法](../../handoff/issue-288/README.md) · #293 已选版本 · #287 主线

- **盘点**　以 `f0a141d70` 为对照，登记 3 个工作区 11 页，另列 7 项场景。原版窄窗有主操作换行、映射提示受限、导航图标重复和辅助文字对比度风险。
- **复查**　仅接收最终双主题交接。代表页与工坊可编辑稿、文字和间距表、交互状态及前后图在本机核对。15 个操作图标逐一检查，57 组文字配色抽样最低 4.826∶1。示意数据及配色计算只用于设计复核。
- **交接**　桌面沿用现有字体回退及紧凑布局，经 #289 复查。设计阶段未执行真实工程出图。桌面门禁见 #289，实窗与业务差异由 #287 分列。回退本节及复核说明不影响原始设计和工程模型。

## #289 · 桌面双主题与交互回归（2026-12-30）

- **版本和范围**　产品基线 `f0a141d70`，规范记录 `a8a17b280`，配套解析器 `b89a1ee86`。本批 25 个 Rust 文件、15 个界面图标。在 3 个工作区和 11 个页面接入双主题及导航。绘图调色、符号模型和工程输出由各自业务层负责。
- **先红后绿**　原版左栏起点为 44，贯通布局断言要求 0。调整后通过。首次全库 8,494 过、1 败，补齐 SVG 显式尺寸后复跑通过。实窗又发现映射候选文字被滚动条压住，854 逻辑像素宽回归测得留白约 0。为内外滚动区分配独立空间后，854 和 1,024 两档均通过。125% 实窗在 1,067、1,280 和 1,600 像素宽时两种主题均能分辨两条滚动条，1,920 宽时仅列表需要滚动。
- **状态保护**　首次启动采用渐变，旧 `light`、`solid` 兼容读取为渐变。选择只保存 `gradient`、`dark`。7 次隔离启动核实默认、暗色重开、两种旧值、渐变和未知设置，启动前后文件不变。自动用例另验保存、并发覆盖保护、筛选后原索引、候选、未存草稿、预览、撤销和过期编辑拦截。定向 17 过，界面组 153 过、9 默认忽略，结果与全库有重合。
- **门禁**　同版协作服务与隔离配置下，库测试 8,495 过、0 败、137 默认忽略。Clippy 库及测试配置退出 0，分别 707、1,107 条告警，修改行命中 0。25 个 Rust 文件增量格式无新增偏差。架构报告 33 对、183 文件，同控制版，未分层项仍为 `pid`。配套解析器核对通过，SPPID 1,532 过，平台契约 594 过。
- **实测与边界**　125% 隔离窗口同源配对 156 组，含合成图、只读及变宽场景。另有 234 张离屏图核尺寸和控件，未折算为实机。原始失败、配置及图像证据本地留存。未运行真实材料忽略测试。100% 和 150% 系统缩放、真实键鼠、真实工程与联合版本另验。回退时只撤本单产品及测试增量，保留用户偏好、工程和其他专线的保护。

## #287 · 主线复验与接续条件（2026-12-30）

[同版复验及重合文件](../../handoff/issue-287/README.md) · [规范核对](../../handoff/issue-288/README.md)

- **问题与证据**　原版窄窗主操作有截断和换行。#289 本机提交 `0d4b1e2a4` 修复后，核对同版应用、测试程序及 40 个产品文件，保留失败记录和复跑结果。125% 实窗 156 组前后图均已核对尺寸、来源与摘要，输入未变化。门禁和模拟读数见 #289。
- **未验**　324 格中 66 格核了窗口与导航，余 258 格待实窗。真实键鼠、工程原件、联合版本及出图验收由 #195 安排获准环境及同版输入后续作。统计不含默认忽略项。三方文本比较只供集成准备，未跨树合并。回退本单文档不影响产品，原单继续开放。

## #184 · 截止阀和球阀合成作者记录的冷开重导（P1-1230）

[分母、原始差异和复跑](../../handoff/issue-184/reuse-families-1230.md) · [上轮交接](https://github.com/happyrust/pid-cad/issues/184#issuecomment-8197659696)

- **范围**　应用、测试与参照均为 `075d2f771`。仅在合成直线上写入两类作者属性，实际无界面保存、撤销、重做、冷开和重导 Data。未用真实阀实体、真实工程、原生 PID 或 Meta。
- **先红后绿**　旧等级检查漏检双格式同时换错阀族。新增 43 项先因接口缺失失败，补核后定向双轮各 199 项通过，Ruff 两项通过。首次命令批结束时检查器变动，整批保留为失败，重锁后重跑成功。独立复读首差为编辑和重做新增两个空位号字段，按源码精确核键和值后双轮复读一致。
- **实测**　两批各 112 份，分别有利旧 64、新建 48，口径有值 72、缺属性 16、显式空串 24。每批 56 对双格式 Data 一致，跨批 112 个位置逐一一致。独立读取 112 份 DXF 原始属性。DWG 由同版应用另起进程冷开。六类反例共 672 次拒绝。
- **OPEN**　待实体与工程原件、原生写出、Meta、配置与映射、指定发布及独立接收，组合门禁归 #195。回退仅撤本次提交，保留原件和失败证据。

### 2026-12-30 · #290 图例映射的补库申请与局部补绑

- **范围**　基线 075d2f771 的工坊数据层已在，应用未调用。图例映射页选已保存的缺件，按 Ctrl+K 输入 > PIDPART。PIDPARTREQUEST 提交同组适格来源，PIDPARTSTATUS 查看状态、依据与送审版本，PIDPARTDRAFT 打开可用的本地草稿。工坊已有草稿或当前库锁定时保留原状。PIDPARTMARK 逐件选取或取消，PIDPARTCLEAR 清空，PIDPARTPREVIEW 预览。未逐件选取时沿用页面范围，清空后须重选或明确切换范围。沿用 #278 的确认应用、暂存草稿和撤销。未改 #287 布局或 #274 工坊页面。
- **工坊交接**　#274 在授权上下文调用 app.pid_shell.mapping.workshop_request(&app) 获取一份申请的 (id, packet)。用 packet.submit 提交核过几何、类型和端口的候选，再按所见历史长度调用 packet.review。可信审核方独立核对项目、身份、权限及最新结果后，回送 Message::Mapping(mapping::Message::WorkshopResult(Box::new(packet)))。映射文件仅保存历史，重载须重新核实。回传不选库。#273 独立锁定同一项目获准版本后，刷新元件库，再预览和确认。最小合成调用见 batch_export_tests/workshop.rs 的 Case::new、receive、install 和退回修订用例。
- **先红后绿**　底版申请记录实得 0、预期 1。首轮 3/4，刷新恢复单实例范围，原测试更换了未选第三图。保留单件保护，显式选本批后复验换版整批拒绝，6/6 通过。新增三项反例后 6 过 3 败，重复回执扩大选择、确认后编辑草稿仍指旧缺件、回传带走无关草稿均复现。修复后应用 11/11。五张合成 DXF 仅三处适格，另两处人工例外不变。单件、勾两件、重载后复核余下一件、撤销及原图字节不变均通过。另验退回后同名改端口、旧审核序号、项目锁版、拒审、撤回、只读、损坏、跨项目和多申请隔离。
- **本机复验**　证据代号 p1-1230-290-app。保留 red-request、app-01、red03b-app、v02 和 v03 各轮输入及原始输出。首个 red03 在路径日志捕获检查停止，改用子进程留取 plan 输出。v03 命令面板首轮因其他编译占用在运行前退出，原记录留存。最终按 v03、v03pa1、v03bu1 同源逐名复核，应用 11、映射页 4、映射模型 29、历史 14、面板 1、双主题按钮 1，共 60 过、0 败、0 忽略。v03cl1 和 v03pr1 双 Clippy 退出 0，警告 707 / 1,107，改动文件命中既有 item_at 生命周期。六个 Rust 文件新增格式偏差 0，架构 33 对、183 文件，pid 既有未分层。离线环境缺 pytest，以 runpy 直接执行图例映射两项契约，均通过。
- **待验与回退**　保持开放。仅无窗口合成夹具。#274 的可信受理与审核回传仍待生产接线，待真实工程审核、#273 实际选版、获准同源 DWG/DXF 及独立原图判断后，与 #278 联验实窗、冷开重导、PID、XML 和非目标差异。全库、SPPID 全套与 #201、#230、#231 同版联合验证由 #195 统筹。未启用忽略项，未操作真实库或修改原图。回退只撤本次提交，保留申请历史、备份和证据。

### #183 同版接管对照和改号前后核验 · A183-1230-PAIR05

**原厂实测，部分通过。** SPPID 2014 R1 工程读取接口按已登记标识读取了 2 张图、12 个表示。10 个表示有模型，2 个没有。3 个表示对应的 2 个非空位号与来宾本地 SQL 读数一致。自主 3 张图的 6 个表示、6 个模型在此前的工程查询中无命中。工程查询没有把自主 PID 当作输入文件。此前同版显图后因归属提示关闭，仍无法判定文件本身是否受支持。未替换登记图，未借用身份，未直写业务表。

- 创建独立新图前，两个测试库的 COPY_ONLY、CHECKSUM 和 VERIFYONLY 均通过，678 份文件有一致副本。仅在同版原厂应用内另画 4 英寸球阀和两侧接管。两轮数据库回读得到 4 个表示、2 个模型。管线模型对应两个连接段和一个额外表示，后者的具体类型待原机核实。按阀口逐一核实，口 1 接一段的末端，口 2 接另一段的起点。与平台接管样本的 28 套输出同向，未判断介质流向或绝对坐标相等。
- 原厂阀号输入三次均未保留，两轮查询均为空。默认规则下可在 Engineering Data Editor 限定 Active Drawing 复核当前管件。还未完成原厂同步改号、同版读取自主件和选中对象读号。原厂应用正常退出，最近现场核查原 678 份文件一致，3 图、16 表示，临时网络规则、原厂应用和活动业务事务均为零。随后只读补查在输入中失去前台，未提交。保留专属提示符待前台重新确认，未操作其他窗口。

**先红后绿。** 初次两侧接管样本的四组测试在改号或改回时文档、表示、模型或几何变化，定向用例复现。首修触发两侧不同管号被误接，修正后定向 271 过。另以两阀、五种接管分别改两阀，10 组中 4 组失败，含 3 组身份变化。最终仅对可证明来源的单一改号保留原始分配键，发布现号。重放前复核全图管件，发现完全未绑定的管件时保留编辑图的拓扑。10 组共 70 阶段重测通过，定向 272 过、11 默认忽略。

- 单阀、接管阀、仪表和复杂首图各跑 DXF、DWG 双轮，每组经初始、重复、重开、改号、重开、改回、重开七阶段。112 套三文件共 2,352 个对象与已独立核验的同批输出逐字节一致，改回 16/16 恢复，320 个其他对象及 416 条管线关系不变。错配 PID 与 Data 的 16 组均被拦截。直出 8 套复核一致。以上验证了平台导出，未代替原厂打开。
- 首图 12 个阀的原号和型号对上历史 SPF 对照。两种输入、直出和完整编辑两条路径共 264 次交换两个阀名，基础 XML 检查全部放行，PID 逐对象联查全部拦截。另取同一首图的工作副本，保留阀型和后缀，逐阀只改数字。双格式各两轮共 48/48 通过，检查 3,600 个图元绑定，3,552 个非目标对象保持，30 条管线形状与 25 条端口关系逐次不变。不同目标的 PID 与 Data 在同轮内交叉配对，528/528 拦截。若整套拿错，仍需独立预期对象和新号。追加第二个后缀的 4 次输入被工作副本拒绝，不计入通过。
- Data 沿图元、表示和 DrawingItems 定位模型，核 PID 活动属性与模型名称。Meta 负责文档、版本、修订和文件归属。接管阀 12 类错误中，基础 XML 拦 2 类，叠加二进制绑定累计 5 类，再加口径、型号、端口等独立预期累计 11 类。单改版本值需另有版本基准。
- 首图跨入口仍黄。直出和工作副本 75 个表示，完整编辑 79 个。差额全为管线连接对象。按本图几何逐段复核，30 和 34 条路径中有 23 条整条形状一致。3 条折线各对应 3 个表示，每处都含一对反向重叠短线。另 1 条折线对应两段，中间相差 5 毫米。直出另有 3 条短连接。两条路径的管件端口分别为 25 和 10，未认定全图等价，未强行改接。
- 门禁同版收尾。全库 8,495 过、0 失败、137 默认忽略。Clippy 库及测试目标退出 0，库 707、库测试 1,107 条警告。归一化对照多出的 31 条中 19 条匹配库目标，12 条来自未改的集成测试，修改范围内无增量。六个 Rust 文件新增格式偏差 0。架构 33 对、183 文件。Python 首轮 1,581 过、1 跳过，核对本机锁定解析器 b89a1ee86 后整套 1,582 过、无跳过。
- 本机证据索引为 registered25-verified、verified-backup29、native-baseline56、endpoints83、red72、mixed74-audit、matrix74、reverse69、swaps80、retag95、source97、geometry98、retag98-geometry、web98、gates92、clippy98。隔离离线页在两种浏览宽度分别核过 252 条对象记录。恢复仅可沿 #185 同批受控流程，未做实际恢复。原厂独立读取、#184 正式发布、#192 实际接收等仍待验，保持开放。

### #250 · P1-1231 · 分幅预检、逐幅失败和双入口实物核对（OPEN）

基线 `54797529e`。核过 [逐幅复验与边界](../../handoff/issue-250/README.md)。合并两份既有脱敏表核对 92 个唯一键，无重号无空号 17 幅，无重号有空号 43 幅，其余 32 幅有重号。记录不足以把 91 幅常规、59 幅预检及交接中的 17 幅 CLI 成功项按同一身份逐幅关联。未读取受限实物或运行正式导出。

仅新增本单 Python 回执核验工具与合成测试。原整批验收、生产逻辑和交付权限保持。首轮环境缺 pytest，改用 Python 标准库。先后复现 8 处取消、残表和重试等漏拒，2 处跨名硬链接及重复输入漏拒，22 处绑定及日志漏拒。补齐冻结范围、拒绝时尚未创建输出目录、逐端统计及既有脚本联验后，两轮各 19 组、150 个子用例通过。另从独立 Python 进程核四种队列与错退出码，核验前后输入和回执文件摘要一致。

合成两成功一缺号依次置首、中、尾，桌面新增 0、5、10 件，后续未执行 2、1、0 幅，CLI 均为 10 件。三图全成功各 15 件。模拟 91 幅中 32 排除、59 放行、17 成功时 CLI 为 85 件，桌面第一幅失败后 58 幅未执行。模拟同一规模全部放行项成功时两端各 295 件。以上只检验回执判定，真实逐幅名单、双配置双轮、取消重试、冷开、实窗及工程交付仍待验。

### #247 · P1-1231 · 编号容量拒绝、逐幅重试与旧件保护（OPEN）

基线 `d5907e31f`。历史回执 7851313718 在一次 500 秒超时后，调试版 791.48 秒到容量检查。该种子从 516 起图形可用 7,676，图形需 10,520，属性需 10,107，拒绝后无残件，同名旧五件另测未变。回执 7862259951 在约 1.70 秒识得 61 框即拒绝。两个阶段均未导出整图。按 7864804195 逐种子复核，不能沿用历史余量。带种子直出在模型实体超过 8,192 且识得多框时先提示分幅，再读种子。直出与编辑保存均核图形、属性和散线余量，写入前另核首选编号、符号文档、去重后新增站点和标注宿主。图形段首保留，遇段间空缺截止。散线按本段尾号减起始号，再饱和扣除已命名对象预算与 64。

[回执核验](../../../scripts/sppid/verify_split_queue.py) 沿用 [#250 有序三幅对照](../../handoff/issue-250/README.md) 的输入和输出布局。仅在 `--fail-at 1`、`2` 或 `3` 显式加 `--capacity frames|graphics|shared|attributes|loose` 中的一项。依次核先分幅、图形本身不足、计入共段属性才不足、独立属性段不足、散线或标注未写全。核对诊断算术和可达上限，种子实占及两端实际资源另核。未识别诊断保留原始错误，退出 2。默认缺号检查和正式验收条件保持。

按原批次采集 CLI 的 `rc.json`，另记实际种子的 `seed_sha256`。重试前独立记录输出目录全体文件名与 SHA-256，仅对原失败输入在同目录同配置重试。把独立的 `summary.json`、`command.log`、`rc.json` 放在 `cli/retry`。重试 `rc.json` 记录整数 `rc`、原输入绝对路径 `input` 和 `sha256`、原输出绝对路径 `out`、`seed_sha256` 及重试前文件名到摘要的映射 `before`。同因拒绝、未启动后续校验、零新增、邻图字节不变才返回 1，交付标志始终为假。取消、写盘失败及异因重试另列。

**先红后绿**　原工具不支持容量对照。新增反例先后复现 9 处种子、事前清单和共段归因漏拒，6 处审阅、交付与匹配统计漏拒，3 处重试统计不完整或矛盾。修正后以 Python 标准库分别执行 `python -B -X utf8 -m unittest discover -s scripts/sppid -p test_split_capacity.py` 和同命令的 `test_verify_split_queue.py`。最终两轮各 8 组 110 子例、19 组 150 子例通过，零跳过。合成首、中、尾失败时桌面分别新增 0、5、10 件，未执行 2、1、0 幅，CLI 均保留 10 件。独立进程脱敏检查初用数字目录名误命中计数，换唯一标记后两轮各 11/11，五类拒绝退出 1，五次换种子退出 2，全成功退出 0，文件摘要保持。

**待 #195 同版安排**　新增 `issue247_large_multiframe_precedes_seed_loading` 和 `issue247_loose_budget_stops_before_reserved_tail` 仅核源码。前者用无效内存种子标记 8,192 与 8,193 个实体、61 框与提取后单框的拒绝顺序，后者核三处段尾。既有编号分配用例见 `pid_write/oid.rs` 与 `capacity_failure_preserves_identity_and_symbol_sites_for_retry`。配合 `recovery_rejects_partial_loose_geometry`、分幅取消、写盘回滚和批次取消重启用例复跑。编译资源按总调度排队，本轮未启动 Rust、桌面或真实导出。真实种子、独立分幅名单、旧五件、逐幅重试、取消与写盘失败均需同版实测。仅在合法边界与同版原厂仍有可复现差异时交 #187。回退只逆向撤销本单提交，保留旧回执及其他专线成果。

## #294 · 开图缺少 SHX 字体

- 基线 075d2f771。开图沿用本地查找与替代字体，按标签页记录缺字，编辑和校审状态栏手动查看，命令历史显示图名和缺字。空源禁用下载，取消上游默认源。只读和脚本不能下载，下载后不自动重开，不覆盖已有字体。
- 先红后绿。连续开图用例在旧逻辑首图触发弹窗，修复后 missing_fonts 3 项通过。包含不同普通与大字体、按图隔离、脚本、只读及空地址。用例注入文档，未计作实图。
- Rust 库前两轮均 8620 过、12 败、142 忽略，协作程序缺失。核对本树服务 manifest 与 SHA256 后，协作组 14 过。同版协作服务就位后全库复跑 8632 过、0 败、142 忽略。
- 双 Clippy 完成，分别 707、1107 条警告。fmt-newhunks 10 个文件无新增偏差。架构报告 33 对、183 文件，pid 未分层。默认 Python 缺 pytest，首次可运行环境 14 败、2613 过、3 跳过。核对 pid-parse b89a1ee，使用带 ezdxf 的 Python 3.12.14 和 E 盘独立临时目录复跑 2630 通过。
- 仅源码补丁在 54797529e 独立索引检查可应用。未合入、未发布。截图原图、窄窗实机、真实字体服务、出图与断网抓包仍待验。日志保留在 pid-brand-shx-294。回退本单提交可恢复原行为。

## #296 本机 SHX 查找与许可核查

问题底版 075d2f771，独立基准 54797529e。仅使用合成 DXF、自绘单字 GB 大字体及本机回退。本机 red、baseline、green 保留先红后绿记录。基准连续补字重开 4 次，缺字清单清空而渲染仍回退。扩展为 7 例后基准 5 过 2 败，新增高优先级同名文件和首次补齐均沿用旧查找结果。桌面加载时按图纸目录清除查找缓存后，文件打开路径 7 例全过。字节加载入口同步修改，未单独实测。

- 合成文字 A中A，字高 10。缺失、支持目录、设置目录、交付包 Fonts、图纸同目录的排版前进量依次约为 30、25、26.67、28.33、30。缺失和同目录前进量相同，字形与下缘不同，单看宽度会误判。冲突重开由 26.67 恢复到 30。两轮各 7 页经 Poppler 254 dpi 栅格化，对照 5 例不变，另 2 例由回退或设置目录恢复为同目录图像。图纸输入逐字节一致。
- 主树编译入口 plan 后 test --lib，筛选 local_shx_reopen、io::font_repo::、scene::text::shx::、a_missing_font_file_is_searched_for_once、chinese_shx_aliases、transmittal_fonts_resolve，18 过 0 败 0 忽略。子进程隔离全局目录设置，计入父测试一次。Python 本机清单测试 4 过，另验未登记同名冲突、五件缺失、仅本机登记与无效输入。增量格式无新增，架构 33 对、183 文件，pid 未分层提示保留。联合版全库、双 Clippy、SPPID 及双轮由 #195 串行复核。
- [目录与登记操作](../../../scripts/shx_audit.md)。未取得五种实际字体及逐件授权，未打包字体。待有权方提供本地副本、版本、校验值、使用与分发依据和同版工程图，断网复验实窗、DWG、DXF 和 PDF，交 #246 核对图例。未验证原路径覆盖已加载字体的热替换。原厂互操作工具本轮不适用。保留正式验收条件，回退仅撤销本单提交。

## #294 · 切图与切页后清除缺字按钮的旧坐标

- 基准 29882e9f1。沿用独立桌面合成 DXF 复验记录，975 份原证据校验一致。普通与只读两组均在切回正常图后画面无缺字按钮、缺字清单为空，ui_bounds 仍返回上张图的位置。
- 回归初稿的页面枚举名编译错误已修正。有效红测在保留位置表并连续重绘三帧后仍读到 [1398, 980.5, 106, 13]。现在切图、替换当前图或切页时随原绘图输入一起丢弃 PID_CHROME:status:fonts，仍可见时由下次绘制登记新位置。其余控件、字体查找和下载不变。
- 主树共享入口定向测试 8 项通过，含 missing_fonts_status_bounds_follow_the_visible_drawing_and_page。覆盖普通及只读、切回字体齐全图、窄窗切回缺字图、图纸核对与属性页切换，核对正交按钮仍可查询。两个 Rust 文件 fmt-newhunks 新增 0，git diff --check 通过。
- 证据目录 p1-1231-294-controls，完整用例和摘要见 check.json。原图、修复版独立实窗及联合版六项门禁待 #195 复验。首次默认应用窗口的品牌差异归 #295。回退本单提交即可恢复原坐标行为。

### #296 续验 · 重开同路径字体与旧图隔离（OPEN）

以 `29882e9f104f143cf7e85a1bacb569f452bae637` 为基准。仅自绘单字 SHX 和合成图纸。沿用两入口开图时按目录刷新查找结果的逻辑。每个文档首次命中某个字体路径时读取一次并用同一批字节算 SHA-256 和解析，主字体与大字体的版本只进排版、图集和 PDF 的内部标识。保存、传递和许可清单继续使用实际文件名。未改查找顺序、缺字提示或网络设置。

- 先红后绿。red 在 DXF 文件及字节入口均能立即补字，但原位覆盖等长且修改时间相同的文件后，两图重开共 4 处仍为 25，预期 30。中间版本以首个实体识别文档，edge5 在取得实体可写引用后先开图再重绘，4 种组合共 8 处旧图串用宽版。改用当前依赖中文档对象表的随机哈希状态和图纸路径区分读取实例，克隆沿用原状态。只缓存最近 1,024 个命中 SHX 的文档。淘汰、替换对象表或实际命中路径变化后再排版可能重新取字。已解析的不同版本随进程保留。
- DXF、DWG 分别用 `load_file` 与 `load_bytes_finalized`。同格式各 4 份输入逐字节相同。自绘 A中A 字高 10，缺字回退、窄、宽的排版前进量约 30、25、30，中字图集瓦片宽 64、41、68 像素。补齐后主图立即重开生效，原缺字图再排版可见，旧页仍回退。同路径替换并重开后，新图变宽，旧图、同目录邻图、写时复制前后快照和旧页保持窄版，邻图重开才变宽。还原文件再重开恢复窄版。另验空实体快照、损坏后补齐、主字体替换与 DXF 保存回读原名。
- 本机证据 p1-1231-296-check。green8 用 Poppler 254 dpi 逐页栅格核对 4 组各 17 页和 14 页对照，共 82 页、7 种图像。与 red 共同 27 页中 6 页按预期变化，含还原后仍保留宽字的重绘。与 edge5 共同 74 页仅上述 8 页变化。与 green6、green7 各 82 页一致。验证脚本 verify-296.py 与原始输出仅留本机。
- 专树用主树编译入口 plan 后 `test --lib '--'` 筛选 local_shx_reopen、字体查找、SHX、字体解析、图集、字形排版、传递与样式等，71 过、0 败、0 忽略、8,770 过滤。子进程计入父用例一次。库测试编译警告 67 条，未指向本次改动文件。两个测试环境变量都为空及都未设置时各单跑 1 过。Python 清单 4 过，4 个 Rust 文件新增格式偏差 0，架构 33 对、183 文件，pid 未分层。联合门禁由 #195 串行复核。
- 未操作桌面，未取网字。实窗、五种实际 SHX、逐份许可和同版工程继续缺证。待有权方提供获准副本、版本、校验值及使用和分发依据，断网复验实窗与出图，再交 #246 对照图例。回退只撤销本次续验提交，保留上轮目录刷新及许可核查。

### #249 · P1-1231 · 四轮证据与独立原图登记核对（OPEN）

基线 `9526895a9`。只改离线 Python 核验、合成测试和说明。先用原版复现 29/33。四来源五幅对照中，清单与总回执同时遗漏一幅、再移走该幅实物、同名改边界、冻结 JSON 重复字段且末值正确，旧版均返回 0。另测原图集合、硬链接、空输入、布尔或浮点计数、正常重排和唯一重试。独立进程首次启动暴露脚本入口漏传参数，先补命令行反例再修复，保留原始失败。

[复查命令和字段](08-phase1-full-set-validation.md#249-独立核对原始资料范围)。严格入口以独立交接的摘要固定原图侧清单，回读原图，按来源和键比较边界、类别、分幅 DWG 与派生 DXF，反向核查全部文件、总回执与四轮尝试。无独立依据时拒绝验收。单目录命令保留诊断并标记 `scope_verified=false`，不能用于签收。

Python 3.13.17、pytest 9.2.0。两轮各 79 项本单测试，连同首图输入、分幅准备、分幅导出、队列及容量回归共 165 项通过，另 260 个子用例通过，失败和跳过均为 0。原 33 项补充检查两轮全部符合预期，四项漏检在相应严格复核中均返回 2。独立进程每轮 17 项核过退出码、输出脱敏及核验前后内容和修改时间。旧夹具重放初次因未传逐幅键误拒两个正例，修正驱动后重验通过。记录在本机 F 线本单 P1-1231-verify-fix-9526895a9。

仅回读已授权的 `f0a141d70` 既有冻结与准备材料。每轮核四份原图、首图双格式、92 对开发图，两个准备目录各 96 幅，常规 91、流程 1、图例 4。未据此重建历史登记。旧四来源 104 幅及 93 候选、11 另列仍缺可独立重放的原版登记和四轮实物。未重新转换、编译、运行实窗或验收交付。恢复需保管方补齐原始版本和独立交接，交 #195 复验。回退只撤本次离线改动，保留所有原始证据和失败记录。

## #184 · 直出 XML 文件身份与表示复核（P1-1231-ACCEPTANCE，OPEN）

[验法、分母、失败和恢复条件](../../handoff/issue-184/meta-audit-1231.md)。起点 `ee4d90538`，沿用 `f0a141d70` 与 `b89a1ee86` 封存件。只新增独立 Python 检查器、用例和记录。夹具误改容器名已修复。新增结构、图纸名、封存及关系顺序四组检查先见 13、2、28、3 项失败，修复后专项 117 项通过。定向双轮各 586 项通过，无失败或跳过。Ruff 检查和格式通过。

- 图集 20 幅和首图两配置各两格式两轮，共 88 套。独立复算 528 个 Meta 标识、9,588 个表示及 35,260 条有向关系。双轮报告一致。132 次 Meta 同步换号、22 次表示替换、44 次阀名变化及 8 次首图配置交叉错配均被相应检查拒绝。两套首图的 Meta 可完全相同，仍须独立锁定 Data 与 PID。
- 每轮 22 对跨格式 XML 一致，2 对 PID 仅在 4 条文字的方向分量差 5 字节。未放宽容差。旧 PID 在 `57615562e` 后的标签服务检查受阻 88/88，服务表为空，另缺 10,720 条反向引用。单组图集 302 阀的 4,019 次待证字段保留。
- #195 与 #183、#230、#231 补现版首图和全 92 幅五件、独立来源及配置回执。另 72 幅未验。#189–#192 的配置、112 个映射目标、指定发布及独立接收仍待核。未改产品或发布规则，未做现场、全批重导或集成门禁。回退只撤本单原子提交，保留原始失败和证据。

## #272 · 管口与分支回归

- [独立记录](../../handoff/issue-272/P1-1231-branch.md) 复核 #195 合成双轮，补齐上轮回执。新增管口所属设备与支路覆盖用例，首轮误读管口位号导致 6 败，纠正后 DWG、DXF 两轮各 6 过。
- 研发自建图与现场工程分开。真实工程冷开、口径和重号核准、组合验收待办，自动继承未启用。

### #271 · 三类阀六件原件与目录绑定（2026-12-31 UTC）

- **来源**　父版 `8a5e63b1d` 已合入 `ee4d90538`。保持目录不变，只换同名原件，旧预览六件类型一致、变化零项。新增[单目录检查、反例与恢复办法](../../handoff/issue-271/P1-1231-profile.md)。未改生产路径或准入。
- **红绿**　四批依次 38、10、14、8 项失败，修正后各批累计 38、58、75、85 过。专树与集成版目录依赖下四组定向各 312 过。合成 OLE 与 XML 命令行两轮各核六件 20 点，17 个反例全部拒绝。另核 11 项错误脱敏。各组重叠，未相加。
- **待验**　真实目录、六件原件、94 份 Data 及同版原厂 Data、Meta 待提供。未启动真实忽略项、整批门禁或现场操作。#195 统一复核，整单开放。回退仅撤本次检查器、测试与记录增量。

### #285 R8 · 原图归属、逐幅验收表与独立封存复验（2026-12-31，本机）

[只读复验与恢复](../../handoff/issue-285/r8.md) · [逐幅验收](../../handoff/issue-285/r8-acceptance.csv) · [画法分组](../../handoff/issue-285/r8-styles.csv) · [已验生产版](https://github.com/happyrust/pid-cad/issues/285#issuecomment-8209123868)。

- **版本**　沿用 `bc9511228` 已封存的两轮开发图结果，在 `49f0600c6` 追加离线复验。生产识别、位号、审阅、原件和写出未改。原集成版两轮各 8,574 项通过的结果沿用 #195 的历史记录。此次没有重跑 Rust 全库、双 Clippy、真实忽略项或独立留出，Rust 格式增量无适用文件。联合版本由 #195 回收复验。
- **失败与修复**　原检查只拒绝 1/14 个替换反例，队列加相对比对拒绝 13/14，独立封存模式拒绝 14/14，正常对照通过。增加类型、归属、备选与审阅一致性反例时报 25 项失败，补强后 21 项和 55 子例通过。原图摘录及验收表两轮新增反例先分别报 2、3 项失败，最终本单 26 项及 81 子例通过。另拒绝 9 个报表变更和 13 个封存、选项及输入变更。首次回放辅助程序误将解析结果当作文件字节，修正后按原反例重放，保留失败。
- **实测**　开发 92 幅、两格式、两轮的封存输出逐项一致。只读复核 184 份输入，按同源文本 DXF 核 3,323 个候选及 2,793 条原文。重点 439 个交叉体按双格式摘录核对 337 个待核和 102 个带号实例。6 处带异类备选的建议原文独立，备选文字继续待核。按画法与成员数列 46 组。首图 8 球阀和 4 变送器保持。原保存检查两格式各拦 32 幅，重号各 264 次命中。无自动签认。
- **脚本门禁**　首次 1,544 过、2 败、1 跳过。临时基准位于仓库内且第三个临时变量未指向工作盘。修正进程环境后两项定向通过，完整脚本 1,546 过、1 跳过。按仓库锁定的解析器 `b89a1ee86` 核对配套源码，补跑原跳过项及新增反例。最终 Python 3.12.14 全套 1,558 过、81 子例过，无失败或跳过。架构 33 对、183 文件，原有读数不变。
- **待验**　337 项已独立签认 0 项。需工艺方给出同版图例、归属及无号或排除依据，另需 XF00 原样、首图视图与历史四例裁定、#281 的 15 幅身份、#282 独立留出和 #254、#284、#184 的同版实物复核。工程分母和正确率未验。撤销本轮只撤本次复验增量，原证据和历史失败保留。OPEN。

### #264 · 同版合成管段逐端核对（2026-12-31）

[采集、反例、独立复读和待验条件](../../handoff/issue-264/reopen-stages-20261231.md)。在 `075d2f771` 上只做 F2。历史读数与本轮独立合成件分列。未改生产连接、识别、原图、位号或审批。

- **先红后绿**　首批 13 败、9 过，补单条拓扑和指定短管的独立清单后 22 过。首差检查初次 21 败、43 过。复读检查初次 19 败、72 过。首次封存因空错误流文件失败。包级反例初次漏检 1 个额外文件，补固定集合后 15/15 拒绝。最终 9 个定向模块双轮各 429 过，0 败、0 跳过。
- **产品实测**　专树探针经主树入口构建成功，库报告 42 条警告。两轮各 5 类正反画 10 例，逐轮 20 个合成端口升格后 8 绑定、10 空槽、2 无槽。双阀短管与长管正常。根部阀、三口件和无号多段线管件每轮 6 例在首次升格出现差异。双格式共 40 次冷开，未见相对保存前的新增拓扑差异。两轮采集和独立复读均退出 1，未判产品验收通过。
- **门禁与边界**　rustfmt 通过，新增格式差异 0。架构报告两次相同，33 对、183 文件，pid 仍未单列。共享全量由 #195 统筹。历史 9 个非短管端仍缺两模式同版实图快照。#257 核准后补 4 条正式重导 0/16，另 6 条待工艺意见，#251 核原 20 侧，#240 总核首图。整单 OPEN。回退仅撤销本单提交，保留隔离证据。

### #264 · 联合版程序来源、双阀重放和逐端复读（2026-12-31）

[复现、逐类读数、证据边界和回退](../../handoff/issue-264/joint-reopen-20261231.md)。只做 F2。复用 `6747ce958` 独立探针副本，未重编，未接触实图、现场或共享池。旧版入口仍固定 `075d2f771`。

- **先红后绿**　旧入口真实新回执退出 2。两种双阀正画遇到旧作者路径拒绝。新测试首轮 45 败。第一次实现后因模拟回执缺解析器字段，25 败、129 过，补齐模拟材料后 155 过。比较层六种作者字段替换曾漏检，补齐 12 项红测后两模块 180 过。最终十模块定向双轮各 500 过，无失败或跳过。隔离反例 30/30 拒绝，其中采集 16、复读入口 3、逐例复读 11。核回原始九件摘要不变。
- **实测**　最终双轮各 10 例、20 个合成端，8 绑定、10 空槽、2 无槽。双阀四例重放与直出完全一致，三类非短管六例首差在首次升格。共 40 次独立冷开无新增差异。两次采集和独立复读均退出 1。过渡轮和注入反例未计入分母。
- **门禁及依赖**　架构报告两次相同，33 对、183 文件，pid 仍未单列。无 Rust 改动，未执行全批或忽略项。#195 统筹门禁，#240 接手 #244 产品修复及首图总核。历史两模式 6＋9 端仍缺同版实图链。四流程待 #257 核准后正式重导 0/16，六流程待工艺意见，#251 核 20 侧。整单 OPEN，回退仅撤本次 F2 增量。
