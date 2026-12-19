# 项目约定（OpenCADStudio / 智能 P&ID 平台）

## 默认仓库

- **本项目默认仓库是 `https://github.com/happyrust/pid-cad.git`**（远程名 `pid-cad`）。
- 任务单、Issue、阶段跟踪、验收记录一律在 `happyrust/pid-cad` 上，不在 `happyrust/OpenCADStudio` 上。
- 其余两个远程只作代码来源，不要当成本项目的任务仓库：
  - `origin` = `https://github.com/HakanSeven12/OpenCADStudio.git`（上游原作者）
  - `fork` = `https://github.com/happyrust/OpenCADStudio.git`（派生，仅 `main` 跟踪）
- `git config --local remote.pushDefault` 已设为 `pid-cad`；不带参数的 `git push` 走它。

## 分支与推送

- 主线在本地 `main` 上以原子提交推进，一个 Issue 一个提交。
- **阶段验收通过之前不推送**；推送时机由用户明确指示。
- 并行工作树（`ocs-pid-symbol-block`、`ocs-collab-off2` 等）各自分支推进，主会话改动不得跨树覆盖。

## 阶段一

- 权威文档目录：`docs/plans/2026-11-20-phase1-dwg-to-smart-pid/`
- 跟踪总单：`happyrust/pid-cad#106`
- 门禁六项：`cargo test --offline --locked --lib`、双 `clippy`、`scripts\fmt-newhunks.ps1`、`python scripts/arch_check.py report`、`python -m pytest scripts/sppid`
- 读数账本：`readings.md`（逐单一节，含先红后绿、真实图实测与门禁读数）

## 阶段一与绘图任务的原生资料（PIDREF-01）

- 开始、继续或接手阶段一及绘图编辑器（E01）任务时，先读 `happyrust/pid-cad` 对应 Issue 的正文和最新评论，查找 `PIDREF-01` 备注。未指定单号时从 #195 的当前分工定位。沿用原单的范围、分工和验收条件，不为查资料另开任务。
- 在当前工作树用 PowerShell 读取本机共享索引，按单号或备注中的资料代号定位相关条目。独立取证任务先记录并固定原图判断，再查原生对照件。

  ```powershell
  Get-Content -LiteralPath (Join-Path (git rev-parse --path-format=absolute --git-common-dir) 'info/PIDREF-01.md') -Encoding UTF8
  ```

- 只读本单相关的原生资料，核对项目和版本，用来复核研究方向、实现逻辑与验收用例。不得用参照数据回填识别结果、推定实际连通或代替原厂试开、发布及接收证据。
- 索引或资料缺失、版本不符时，说明缺口，继续能独立完成的工作，依赖该证据的结论保留待核。交接和验收时说明实际读取的代号、采纳或未采纳的依据及待核项。公开回填只写脱敏结论，私有索引、原件、工程标识、路径和摘要留在本机。

## 界面设计（Pencil 与阶段一二规范）

- 设计目录总入口：`docs/pid-platform/design/README.md`（任何设计师或 Agent 进行界面设计、扩展 `pid-studio-v2.pen` 或修改 `src/app/pid_shell/` 前必读）。
- 顶层产品原则与路线：`docs/pid-platform/design/01-界面顶层路线与设计原则.md`
- v2.2 视觉与令牌契约：`docs/pid-platform/design/02-v2.2视觉与画板规格契约.md`（唯一视觉源文件 `docs/pid-platform/design/pid-studio-v2.pen`）
- 一二阶段交互与 400ms 悬浮文案表：`docs/pid-platform/design/03-一二阶段交互与悬浮文案规格表.md`
- 核心工作流深度样板：`docs/pid-platform/design/04-核心工作流样板-E01绘图编辑器.md`

## 本地桌面端唯一构建出口（AutoPID）

- **唯一本地发布路径**：`..\AutoPID-latest\autopid.exe`（相对 `pid-cad/` 根目录，即 `e:\桌面\pid自主程序研发\AutoPID-latest\autopid.exe`），同目录附带 `version.txt` 记录构建时间、来源、Git 分支/提交与是否含未提交改动。
- **唯一构建与更新入口**：`powershell -ExecutionPolicy Bypass -File scripts/build-autopid.ps1`（离线环境加 `-Offline`；若已有现成可执行文件仅需同步出口可传 `-NoBuild -SourceExe <path>`）。
- **禁止散落编译副本**：所有对话与脚本均**禁止**在 `target/` 下新建 `*-acceptance/candidate/release` 等临时 `CARGO_TARGET_DIR` 副本输出独立 Release `.exe`；如需交付桌面可运行包，统一复用标准 `target/release` 并经上述脚本原子覆盖到 `..\AutoPID-latest\autopid.exe`。
