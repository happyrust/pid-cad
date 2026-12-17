# #193 · 换机交接

仅为公开源码基线 94dc348082b4fe8b071d06ed48bfbdaa44e40c56 的独立交接分支，不是默认分支或安装发布。本轮仅整理已有代码与复跑材料，开发及产品验收暂停。不要把本分支视为另一台 Windows 上的未提交工作或私有共版完整镜像。不含客户资料、原生元件、私有依赖、账户、安装包。请使用新的工作目录；本地未公开的材料由有权限者另行携带，不上传公开仓库。

在新电脑用下面的命令只拉取本项，查看计划、代码和操作说明。独立交接分支之间不必合并。

~~~sh
git clone --single-branch --branch handoff/193-paired-audit https://github.com/happyrust/pid-cad.git pid-cad-193
cd pid-cad-193
git diff --stat 94dc348082b4fe8b071d06ed48bfbdaa44e40c56...HEAD
~~~

构建并非只需 git clone：参见同版本仓库的 [.github/actions/checkout-fork-deps/action.yml](../../../.github/actions/checkout-fork-deps/action.yml) 和 Cargo.lock。按该文件在仓库同级准备 iced、cryoglyph、bevy 的固定版本及对应补丁，另需 Rust、平台工具链、Cargo 依赖；离线运行先在获准环境准备依赖缓存。不要更改正在使用的项目/生产安装。

已有预检与交接保护改动已应用至 scripts/sppid/；双路离线核验器在本目录，探针在 examples/pid193_probe.rs。[完整操作步骤](paired-audit.md)中简写的脚本路径相对本目录；Cargo 命令在仓库根目录执行。

~~~sh
python docs/handoff/issue-193/pair193.py --help
cargo build --locked --offline --example pid193_probe --example pid_convert
~~~

公开夹具可由 generate_synthetic_tail.rs 按 paired-audit.md 在新副本生成，不携带客户 DWG/DXF 或手绘稿。cli-qa/ 是旧版 CLI 文件保护脚本、两份脱敏回执及说明；reference/ 内仅存过去的候选 CI 文本，不是工作流，交接不会启用它。先前结果为公开合成样例，不代表真实首图优劣、Smart P&ID TestPlant 或 SPF 接收。真实首图两种格式、授权资源、对照成果和目标系统需另行在授权环境具备。
