# #194 · 换机交接

仅为公开源码基线 94dc348082b4fe8b071d06ed48bfbdaa44e40c56 的独立交接分支，不是默认分支或安装发布。本轮仅整理已有代码与复跑材料，开发及产品验收暂停。不要把本分支视为另一台 Windows 上的未提交工作或私有共版完整镜像。不含客户资料、原生元件、私有依赖、账户、安装包。请使用新的工作目录；本地未公开的材料由有权限者另行携带，不上传公开仓库。

在新电脑用下面的命令只拉取本项，查看计划、代码和操作说明。独立交接分支之间不必合并。

~~~sh
git clone --single-branch --branch handoff/194-inline-r2 https://github.com/happyrust/pid-cad.git pid-cad-194
cd pid-cad-194
git diff --stat 94dc348082b4fe8b071d06ed48bfbdaa44e40c56...HEAD
~~~

构建并非只需 git clone：参见同版本仓库的 [.github/actions/checkout-fork-deps/action.yml](../../../.github/actions/checkout-fork-deps/action.yml) 和 Cargo.lock。按该文件在仓库同级准备 iced、cryoglyph、bevy 的固定版本及对应补丁，另需 Rust、平台工具链、Cargo 依赖；离线运行先在获准环境准备依赖缓存。不要更改正在使用的项目/生产安装。

现有 R2 应用补丁已应用在 src/，请勿再次打补丁。examples/inspect194.rs 为只读核对器。globe/ 是两型既有候选规则和独立检查；save-reopen/ 是合成的保存/重开脚本与范围说明，不是实物端口验收。sources.json / verification.json 是本轮之前的告知性记录，非安装或授权凭证。既有实验只通过子进程配置加载合成形体，默认库未切换、新增正式接管准入 0。

例：在隔离的 Linux 开发副本（Python、ezdxf、Rust 及项目依赖已准备）执行：

~~~sh
cargo build --offline --locked --bin autopid --example inspect194
python docs/handoff/issue-194/verify194.py --help
~~~

完整重验可用旧基线的独立编译作为 --baseline，将本分支的 target/debug/autopid 和 target/debug/examples/inspect194 分别传作 --exe 与 --reader，--out 指向新建空临时目录。verify194.py 生成合成测试图，无须原生图档；按其输出路径用 cross194.py <生成目录> <读取器>、extra_guard.py <程序> <读取器> <临时目录> 复核。这只是复跑路径，本轮不开展产品验收。原生 .sym、来源实物和授权材料需私下准备，未通过项不计作工程库上线。索引、协同、旧图迁移和安装回退不属于本任务。
