# AgentMemoryService 写入及检索对照

2026-12-12，Android 16 API 36 ARM64 模拟器，独立签名测试包 dev.moss.optbase 和 dev.moss.optverified。原应用 dev.moss.memory 保持运行，未覆盖其数据库。两组都走实际 Binder、JNI、SQLite WAL 和官方 Zvec。基线为 dfb4bf475fdf353ea341e6ada1f05c9c9992d4c5 加当时工作区的 android、Cargo.toml 与 Cargo.lock。外盘 before/source.tgz 的 SHA-256 为 d64776512be09fd8bddd22833761ba52caf886c7b991308d12e178cdd3af116a。

## 同负载结果

使用 64 条合成记忆，22 条全局、42 条项目。连续执行 64 次新增、64 次只改主题但重传同向量、每条再连续更新正文和向量 3 次。每批结束马上各查一次关键词、向量，耗时含最后两次读取。计数在独立构建副本中插入，到官方 C API 写入、刷新调用点和 SQLite trace 采集。测试代码不进入交付 APK。

| 批次 | 索引写入次数 前→后 | flush 次数 前→后 | 总耗时 ms 前→后 | 进程 write_bytes 前→后 |
|---|---:|---:|---:|---:|
| 新增 64 | 128 → 128 | 128 → 4 | 3135.16 → 144.16 | 17977344 → 2621440 |
| 主题 64 | 128 → 0 | 128 → 0 | 2627.73 → 63.51 | 20267008 → 1069056 |
| 连续修改 192 | 384 → 138 | 384 → 14 | 7826.83 → 415.50 | 65839104 → 6586368 |

320 次写入一共触发 640 → 18 次刷新。写入量取 /proc/self/io 的 write_bytes 差值，涵盖服务进程其他文件写入，不含设备级写放大估算。每批仅测一次。延迟回调的实际触发次数随机器负载变化。

64 个向量的 SQLite sum(length(data)) 为 2686 → 1024 字节，降幅 61.9%。这里只计向量载荷。迁移后原文件从 69632 增至 77824 字节，包含表、触发器、主题索引和空闲页，未做 VACUUM。旧库原地升级 64/64 条逐项与 JSON 解析后按小端打包的 FP32 位模式相同。四维不是模型维度假设，沿用现有接口。

| 路径 | 回表 SQL | 全部 SELECT | AIDL P50 ms | P95 ms | P99 ms |
|---|---:|---:|---:|---:|---:|
| BM25 | 10 → 1 | 11 → 2 | 1.049 → 0.843 | 1.428 → 0.982 | 1.498 → 1.114 |
| Flat/L2 | 10 → 1 | 11 → 2 | 1.147 → 0.560 | 1.886 → 0.662 | 2.408 → 0.690 |

每条路径预热 10 次、交替测 100 次，串行，计时含测试客户端请求封装、Binder 往返、服务处理和 JSON 解析。SQL trace 和统计字段会增加开销。Top-10 关键词命中均为项目记录，旧版未触发额外逐条全局主题查询。新版把覆盖判断合入同一条 SQL，跨 64 候选才另分一页。项目覆盖、越域、失效 ID 和分值映射另有 Rust 测试。

**排序与分值分开看。** 两个查询各 100 次有序 ID 均一致，关键词为 15、14、12、11、9、8、6、5、3、2，向量为 1 至 10。三批末的排序也相同。向量距离完全相同。迁移和重建前后同一旧库的两类结果含分数完全一致。独立重跑连续更新后，BM25 首条分数为 0.00187065 → 0.00448599。旧版单改主题也会重复 upsert，分数随写入历史变化。新版仍直接使用引擎分值和原项目加权，未作分值校正。依赖固定阈值的调用方需要重新校准。这里验证固定查询的回归，不能外推为任意语料召回率。

主表选用编译结束后的连续配对复测 paired。早期分开执行、与构建交叠的一轮分别在 base 和 verified。该轮关键词 P95 为 2.436 → 4.266 ms，向量为 2.672 → 2.997 ms，存在反向波动。只把 SQL、载荷和刷新次数视为较稳定的改进。模拟器成绩不能作为真机保证。

## 恢复和边界

- 旧版写入后覆盖安装新版独立测试包。迁移不触发重复索引写入。强停并移开该测试库的 flat4 派生目录后，下一次检索从 64 个 BLOB 分两批重建。生产服务目录未访问。
- 最终版 perfPending 在写入后观察到队列 [1,1] 并强停。临时让测试向量目录被同名普通文件占用。关键词先完成，向量打开失败，预期的故障轮日志 failure.log 显示测试客户端未取到 mode。恢复目录并重新绑定后队列由 [0,1] 变成 [0,0]，向量补写一次。普通和向量的 write / restart 两阶段测试均通过。
- 同一 ID 合并，最多 32 条一次 flush。SQLite 提交完成即可返回。服务仍绑定时每 32 次提交或 250 ms 延迟任务尝试同步。下一次搜索强制同步自己的索引。服务退出可留待重放。大规模重建会连续处理多批，首查仍可能阻塞。未验证掉电或损坏文件修复。
- 单元测试覆盖异常旧数据事务回滚、幂等、负零、次正规数、非法长度和类型、仅改元数据、作用域迁移及删除。旧版无法读新 BLOB，降级应恢复原始库。

## 复验

外盘目录为 /Volumes/apple external/AndroidVM/benchmarks/ams-opt-v1。before、after 保存无探针源码与 APK。base、verified、upgrade 的 apk 子目录是独立测试构建。paired 下保留逐请求记录、SQL 和刷新计数、迁移前后合成库、强停及失败恢复日志。

在仓库根目录执行以下命令。重新构建测量包使用新的独立包名和输出目录，避免已有测试结果和数据被复用。

```bash
# 先按 android/README.md 准备 V、ZVEC_ROOT、官方库和本地调试签名。
# 从 Git 分别提取两个版本的完整 Rust 工作区。prepare.py 只适用于改用 Gradle 打包之前的版本，使用 Python 3.12+。
mkdir -p "$V/benchmarks"
export O=$(mktemp -d "$V/benchmarks/opt.XXXXXXXX")
mkdir -p "$O/before" "$O/after"
git archive --format=tar.gz 957b382230626346f13b9e732fcf60b9f0387faf android crates Cargo.toml Cargo.lock > "$O/before/source.tgz"
git archive --format=tar.gz a89217bd89643b7ae48a4fbf5f67534653d929ff android crates Cargo.toml Cargo.lock > "$O/after/source.tgz"
A="$HOME/Applications/Android VM.app/Contents/Resources/start.zsh"
D=benchmarks/android-optimization
stamp=$(date +%s)
R="$O/run$stamp"
for spec in 'base before' 'verified after'; do
    read -r name ver <<< "$spec"
    pkg="dev.moss.trial$stamp$name"
    bash "$D/build.sh" "$name$stamp" "$ver" "$pkg"
    mkdir -p "$R/$name"
    for app in service test; do
        "$A" --check install --no-incremental "$O/$name$stamp/apk/$app.apk"
    done
    "$A" --check shell am instrument -w -e phase perfRun "$pkg.tests/dev.moss.memory.BinderTest" > "$R/$name/perfRun.log"
    "$A" --check exec-out run-as "$pkg.tests" cat files/queries.tsv > "$R/$name/queries.tsv"
done
python3 "$D/analyze.py" "$R"
```

在同一环境按 android/README.md 构建交付版。复验升级时用 after 快照、同一个 trial 基线包名和新输出目录构建，使用 install -r 后执行 perfRecover。工作区 Rust 和脚本测试分别使用 make test-workspace 与 make test-scripts。
