# #287 桌面界面复验与集成交接

产品 `0d4b1e2a4`，基线 `f0a141d70`。[规范复核](../issue-288/README.md) · [阶段读数](../../plans/2026-11-20-phase1-dwg-to-smart-pid/readings.md) · [总调度](https://github.com/happyrust/pid-cad/issues/195)

## 同版复验

锁定应用、测试程序、隔离配置、输入和元件库版本。先查磁盘、缓存目录与构建锁，按项目约定运行库测试、双 Clippy、增量格式、架构和配套解析器下的 SPPID 测试。可按下表筛选常规库测试，忽略项保持默认。两组定向读数与全库部分重合，不能相加。

| 检查 | 常规测试名或筛选词 | 要保留的反例 |
| --- | --- | --- |
| 偏好与导航 | `desktop_appearance`、`desktop_legacy_light_modes`、`desktop_workspaces` | 旧配置和未知配置启动不改写。过期进程不能覆盖较新选择 |
| 批量转换 | `desktop_status_filters` | 同一图可同时需复核、含兜底映射。过滤后按原图索引跳转，搜索无结果给提示 |
| 核对与编辑 | `desktop_narrow_review`、`desktop_geometry` | 长中文图名、窄窗、画布偏移、导出及编辑按钮相邻，不能遮挡 |
| 图例映射 | `mapping_buttons_apply_save_and_undo`、`comparison_views_keep`、`desktop_recolouring` | 内外滚动条分别留白。切换视图与主题保留候选、图纸展开状态、作用范围、预览和草稿。发生真实修改后仍拒绝过期撤销 |
| 工坊 | `desktop_library_symbols`、`comparison_includes_off_outline_ports` | 同形异义、外置端口、库版本变化，名称和图元身份不混用 |
| 三档离屏 | `desktop_scaled_layout_snapshots` | 在进程内指定独立可写的 `OCS_PID_SCALE_SNAPSHOT_DIR` 才生成图像。核对实际文件数量、尺寸和控件矩形，缺图单列 |

## Windows 现场条件

正式表为 18 个对象 × 2 个主题 × 3 档客户区物理尺寸 × 3 档系统缩放，共 324 格。客户区取 1280 × 720、1600 × 1000、1920 × 1080，缩放取 100%、125%、150%。每项记录请求和实际尺寸、系统 DPI、版本、输入代号、前后图、焦点和业务差异。客户区不一致、旧库或输入变化都要重新配对。

| 已核事项 | 数量 | 尚需独立检查 |
| --- | ---: | --- |
| 125% 实窗，11 页窗口和导航 | 66 | 所有页面的真实键鼠操作、长文字与焦点、重开和工程语义 |
| 同比例附加实窗 | 90 | 带数据 40、只读 8、变宽 42。不抵扣其他系统缩放 |
| 离屏模拟 | 234 | 11 页加命令面板和符号编辑共 13 项。字号回退与真实设备输入另验 |
| 独立启动 | 7 | 写入动作已有程序级回归。实际点击切换后退出重开仍待现场验证 |

还有 258 格缺相应的 Windows 实窗。包括 11 页在 100% 与 150% 下的 132 格，另有外壳、项目入口、命令面板、映射预览、符号编辑、项目库、保存与校审反馈 7 项的 126 格。已测 66 格仅覆盖窗口与导航。

由 #195 协调获准的隔离设备、系统缩放、键鼠时段与工程副本，避开独占现场及并行实窗。逐项检查快捷键、悬浮与禁用原因、输入焦点、跨图选择、撤销、保存失败后恢复、重开及输出。业务结论另交原专项与 #201、#230、#231 按同版复验。不得以模拟输入、设计稿或截屏数量替代工程签收。

## 集成保护

下表来自按产品文件逐一做的三方文本比较。分别与各线比较，冲突数不能相加预测最终合并结果。联合版本需再核文档账本、行为和测试。

| 对照 | 版本 | 重合产品文件 | 文本冲突段 |
| --- | --- | --- | --- |
| #278 | `459e19127` | `batch_convert.rs`、`batch_export_tests.rs`、`mapping/mod.rs`、`mapping/view.rs` | batch_convert.rs × 1、mapping/mod.rs × 1、mapping/view.rs × 12 |
| #292 | `daf6d15c9` | `batch_convert.rs`、`batch_export_tests.rs`、`bom/ui.rs`、`chrome.rs`、`export_modal.rs`、`local_settings.rs`、`review.rs` | batch_convert.rs × 6、review.rs × 2 |
| #290 | `60b6e435c` | 无 | 无 |
| 集成线 | `888729f5d` | `batch_convert.rs`、`batch_export_tests.rs`、`bom/ui.rs`、`chrome.rs`、`export_modal.rs`、`local_settings.rs`、`mapping/mod.rs`、`mapping/view.rs`、`review.rs` | batch_convert.rs × 7、export_modal.rs × 1、mapping/mod.rs × 1、mapping/view.rs × 12、review.rs × 2 |

- #292 保留项目创建、最近批次恢复、重新预检、待办同步、清册定位和旧引用校验。过滤、显示和跳转均按原始图纸身份核对。
- #278 保留逐例核对、状态过滤、同形图例的选型依据、失效与例外限制。不得采用已作废的现场结果。#290 缺件与补绑接入仍需业务验证。
- 集成线保留 #283 交付权限、失败与重试保护、全项目范围及阻断提示。技术导出的选择不能放宽正式交付条件。重合测试同时保留各线断言。
- 回退只撤本批界面、测试和对应读数，保留工程数据、配置、设计原件、验收记录及其他专线改动。换版后重新锁定输入并复验。

仅本机保存设计、截图、路径与原始输出。未推送、未发布、未合并至在测版本，正式验收保持开放。
