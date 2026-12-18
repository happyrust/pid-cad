# #194 阶段二元件库：两种截止阀的候选清单和离线验证

**这是开发验证包，不是可直接导入的元件库。** 只包含两个候选系列、五组历史受限规格和合成测试。没有原生图形、端口坐标或工程数据。本次新增接管准入为 0；未替换正式库。

## 先看规格

| 内部检索键 | 候选类型 | 明确毫米底图上的放置角度与公称英寸规格 |
|---|---|---|
| G1 | 截止阀一型 | 0°／1/2″、180°／1/2″、270°／3/4″ |
| G2 | 截止阀二型 | 0°／2″、270°／3/4″ |

G1 和 G2 为本包内部代称，不是原生目录 ID。依据：[第一种](https://github.com/happyrust/pid-cad/issues/194#issuecomment-7757053121)、[第二种](https://github.com/happyrust/pid-cad/issues/194#issuecomment-7759055765)。角度不是流向，不推断其他口径或单位。上述仅指过去有范围记录，不代表本次在产品中重新验证。

## 这次实测分两层

1. **新写的离线筛选器**（catalog194.py）。可按中英文名、类别或内部键查看；只读，不加载 AutoPID，也不读写阶段一数据。144 种组合中仅前表 5 种返回“有历史记录”，另外 139 种和 18 个异常输入均未匹配。所有结果都禁止实际插入、接管。candidates.json 是筛选器的只读输出，不是平台库配置。
2. **实际调用公开程序接口**（isolated_catalog.rs）。云端 Linux 上，用基于公开版 94dc348 的现有调试库，分别测试 SymbolLibrary 的独立装载、insert_symbol 的 5 次合成插入和 placed_ports 对每次两个端点的读回，以及坏定义和非法插入拒绝。3 个测试组通过。测试图形仅为带两个点的辅助线，**不是原生阀门、管线接入或桌面实机验收**。测试前后对比内置库、识别和发布等 6 个配置文件的内容摘要；未运行阶段一转换。

## 复跑

使用 Python 3.9 以上的标准库，在本包目录执行（Windows 可用 py -3 代替 python）：

    python catalog194.py list 截止阀
    python catalog194.py check G1 180 1/2 mm
    python catalog194.py check G1 90 1/2 mm
    python catalog194.py test

第三行预期返回 2，表示不在证据范围；返回 0 的查询仅说明规格命中，不授权接管。Rust 源文件供开发者在隔离测试副本中放入 tests/ 再运行 cargo test --offline --locked --test isolated_catalog（需完整本机依赖；本次直接链接现有调试库，未做该完整 Cargo 构建）。

## 下一步

在原资料所在地核对每个型号的原生来源标识、图形和已验证端点，按这 5 组限定规格逐项检查放置、双向接线、保存重开后的端点与同一管路关系；缺证不自动接管。只做独立可选库，不修改首图识别映射或输出模板，不把软件级验收混进来。

**换机补充：显式注册测试目标。** 当前公开基线的 Cargo.toml 设置了 `autotests = false`。只将该源文件放入 tests/ 不会被自动发现。在可丢弃的开发副本中，复制为 `tests/isolated_catalog.rs` 后，先检查根 Cargo.toml 没有同名条目；若尚未登记，追加以下段落，再执行上面的 Cargo 命令。不要变更正式工程。

```toml
[[test]]
name = "isolated_catalog"
path = "tests/isolated_catalog.rs"
```
