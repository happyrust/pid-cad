# #182 · 换机交接

仅为公开源码基线 94dc348082b4fe8b071d06ed48bfbdaa44e40c56 的独立交接分支，不是默认分支或安装发布。本轮仅整理已有代码与复跑材料，开发及产品验收暂停。不要把本分支视为另一台 Windows 上的未提交工作或私有共版完整镜像。不含客户资料、原生元件、私有依赖、账户、安装包。请使用新的工作目录；本地未公开的材料由有权限者另行携带，不上传公开仓库。

在新电脑用下面的命令只拉取本项，查看计划、代码和操作说明。独立交接分支之间不必合并。

~~~sh
git clone --single-branch --branch handoff/182-ui https://github.com/happyrust/pid-cad.git pid-cad-182
cd pid-cad-182
git diff --stat 94dc348082b4fe8b071d06ed48bfbdaa44e40c56...HEAD
~~~

构建并非只需 git clone：参见同版本仓库的 [.github/actions/checkout-fork-deps/action.yml](../../../.github/actions/checkout-fork-deps/action.yml) 和 Cargo.lock。按该文件在仓库同级准备 iced、cryoglyph、bevy 的固定版本及对应补丁，另需 Rust、平台工具链、Cargo 依赖；离线运行先在获准环境准备依赖缓存。不要更改正在使用的项目/生产安装。

六处现有界面改动已经应用到 src/，不要在当前分支重复应用补丁。验收样例目录提供可审阅的合成 ASCII DXF（V-8101）；原二进制 V-8202.dwg 与两幅自动测试 DWG 未上传。安装好项目依赖后，可完全从独立创建的合成场景 guard.rs 在本机新生成两张样图：

~~~sh
python docs/handoff/issue-182/replay.py . --make-manual-samples
~~~

该命令会显示输出路径，生成的是新图，不保证原 DWG 的逐字节复现。选中两份生成文件后依照[两图验收卡](两图验收卡.md)操作。下列程序会对单独归档的旧基线应用本目录的补丁，以比较修复前后，不会修改本工作树。repo 参数是完整 Git 工作副本。

~~~sh
python docs/handoff/issue-182/replay.py . --check-only
~~~

完整 UI 实验在准备好开发依赖后执行上述脚本，将 --check-only 替换成 --fixture-dir <两幅原始合成自动化夹具所在目录> --seed <本机公开测试 A01.pid 路径>（字体、驱动和资源按本地规则配置）；脚本会核对种子摘要。可选 --wgpu。脚本把本目录 11+3 个用例装入单独的归档，默认仓库测试不需要实验图。先前结果仅为云端离屏控件及应用测试，不是 Windows 实窗验收或工程放行。屏幕截图与中间产物不作源码依赖。
