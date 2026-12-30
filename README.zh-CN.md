# AgentMemoryService

[English](README.md) · [Android 构建指南](android/README.md) · [贡献指南](CONTRIBUTING.md) · [版本变更](CHANGELOG.md)

AgentMemoryService 为同一签名的 Android 应用提供本地记忆存储。应用通过 Binder 写入事实和行为规则，在新会话中加载规则、搜索事实，或按出处查看保存的问答。用户可以在「记忆管理」里查看、编辑和删除记录。

例如，用户可以把“默认用中文回答”设为全局规则，再给英文文档项目设置同一主题的“用英文回答”。进入该项目时，项目规则优先。切换到其他项目后，全局规则仍然有效。

服务和管理端均不申请网络权限。服务不调用模型。原生 Zvec 构建支持检索调用方提供的向量，文本搜索与向量搜索各自独立。

## 快速开始

### 构建并安装

主线面向 ARM64 Android，最低 API 34（Android 14），目标 API 36。仓库中的 APK 构建脚本使用 Apple Silicon 上的外部工具链。请先按 [ARM64 构建指南](android/README.md#build-and-verify) 准备 SDK、NDK r27c、JDK 17、CMake、Ninja 和 Node.js 22.12+，将 `V` 指向不含空格的工具链目录，将 `ANDROID_HOME` 指向 Android SDK。再把 [agent-runtime-service](https://github.com/RuisongZhou/agent-runtime-service) 克隆到本仓库旁边，构建会用到其中的 Service SDK 0.8.0。用 rustup 安装 Rust，并将 `adb` 加入 `PATH`。

从仓库根目录构建，在只连接一台测试设备的环境中执行以下命令。

```sh
rustup target add aarch64-linux-android
export ZVEC_ROOT="$V/cache"
bash android/build-zvec.sh
make apk

adb install -r "$V/cache/ams/service.apk"
adb install -r "$V/cache/ams/manager.apk"
adb shell am start -n com.kylinos.ai.memory.manager/com.kylinos.ai.memory.manager.MemoryActivity
```

只需要关键词检索时，可跳过 Zvec 构建，在执行 `make apk` 前运行 `unset ZVEC_ROOT`。这时服务使用 Rust 版 Jieba BM25，无法调用 `vectorSearch`。

### 打开记忆管理

启动「记忆管理」可查看总数和各项目分布。「记忆列表」支持跨项目筛选和正文搜索，点开记忆可编辑、移动或确认删除。「检索调试」显示服务返回的引擎、排序和分数。「上下文预览」显示实际生效的常驻规则。「对话记录」按项目和会话展示已保存的问答。

记忆管理在记忆列表、详情、历史版本和召回记录中显示调用时的名称。按最后写入来源筛选时，同名应用按调用方标识区分。智能体自报的名称和应用自己设置的显示名都可能重名，可在详情里核对包名和标识。旧记录保留原标识，缺失的名称留空。每条记忆最多保留 12 个旧版本。

「召回记录」展示服务返回的记忆、查询和会话，只统计本机近 30 天内保留的最多 2,000 次调用。次数无法说明智能体是否采用了结果。可在该页清空全部召回记录。

在「备份与恢复」中通过系统文件选择器导出记忆及对话。文件未加密，含对话原文、写入时间、来源和历史版本，请妥善保管。召回记录及次数只留在本机。新版导出 v3 备份，含已记录的名称和包名，可合并 v1、v2、v3 备份。选择可信备份并核对数量，确认合并后只添加缺少的记录，保留现有内容。跨设备使用前请阅读[备份限制和冲突处理](android/README.md#backup-and-merge)。

在 WebView 101 上，管理端会关闭动画和过渡效果，以免渲染进程崩溃。如果渲染进程退出，管理端会重新加载概览，提示未保存的草稿已丢失。已保存的记录仍可查看。

- `service.apk` 提供后台绑定服务，没有桌面图标。
- `manager.apk` 在 WebView 中加载随包分发的 [WebUI](web/)，通过 Android 桥接调用服务。界面以 Chromium 101 为构建目标，兼容系统 WebView 版本较旧的设备。
- `test.apk` 仅供[设备测试](android/README.md#build-and-verify)使用。测试会写入和清理记录，请使用空数据库和独立测试设备。

## 接入 Android 应用

将 [AIDL 文件](android/service/src/main/aidl/com/kylinos/ai/memory/) 加入客户端，保留 `com.kylinos.ai.memory` 包名。使用与服务相同的证书签名，参照[管理端清单](android/manager/src/main/AndroidManifest.xml)声明 `com.kylinos.ai.memory.BIND` 权限和包可见性。用 `BIND_AUTO_CREATE` 显式绑定 `com.kylinos.ai.memory/.AgentMemoryService`。

### 写入并查回一条事实

在 `onServiceConnected` 中通过 `IMemoryService.Stub.asInterface(binder)` 取得 `api`。以下 Java 片段在工作线程中执行，省略导入和异常处理。完整调用见 [BinderTest.java](android/test/src/main/java/com/kylinos/ai/memory/tests/BinderTest.java)。

```java
AuthCtx auth = new AuthCtx();
auth.uid = android.os.Process.myUid();
auth.sessionId = "demo-1";
auth.projectId = "atlas";

Bundle put = new Bundle();
put.putString("json", new JSONObject()
    .put("op", "put").put("category", "fact")
    .put("text", "Atlas stores documents in SQLite.").toString());
JSONObject saved = new JSONObject(api.execute(auth, "write-1", put).getString("json"));
if (saved.has("error")) throw new IllegalStateException(saved.getString("error"));

Bundle search = new Bundle();
search.putString("json", new JSONObject()
    .put("op", "search").put("query", "SQLite").put("limit", 5).toString());
JSONObject result = new JSONObject(api.execute(auth, "read-1", search).getString("json"));
if (result.has("error")) throw new IllegalStateException(result.getString("error"));
```

写入成功后，`saved` 包含 `memoryId` 和 `newRevision`。在空库中运行后，`result` 的 `items` 数组 应包含刚写入的事实。打开管理端，选择项目 `atlas` 也可查看该记录。

服务校验 Binder 调用方 UID。客户端提供 `sessionId` 和可选的 `projectId`，并负责授权跨项目访问。请求和响应的 `Bundle` 均通过 `json` 字段承载业务数据，响应还会回传 `requestId`。

### 如何选择接口

| 场景 | 操作 | 行为 |
| --- | --- | --- |
| 新会话加载规则 | `instructions` | 按非空 `topic` 去重，项目规则优先，最多 32 条、共 4096 个字符 |
| 按关键词找事实 | `search` | Jieba 分词与 BM25 排序，返回 `score` 和实际引擎 `mode` |
| 按向量找事实 | `vectorSearch` | 原生 Zvec 使用四维 FP32 向量，按 L2 距离从小到大返回 |
| 浏览与筛选 | `projects`、`browse` | 列出项目，按游标分页查看规则和事实，可选正文过滤 |
| 新增、修改、删除 | `put`、`delete` | 修改和删除需提供 `memoryId` 与 `expectedRevision` |
| 保存问答、追溯出处 | `record`、`read` | 保存调用方选出的用户提问和最终答复，沿 `mem://` 读取摘要、详情或分页问答 |

默认 `scope=auto` 查询当前项目和全局记录。无项目时只查全局。可显式选择 `global`、`project` 或 `all`，只有 `project` 接受 `target`。搜索的 `limit` 为 1–20。完整参数与项目清理操作见 [Binder 契约](android/README.md#binder-contract)。

## 通过 Runtime 调用

虚拟机中的 Agent 等调用方可以经 [Runtime](https://github.com/RuisongZhou/agent-runtime-service) 使用记忆，`serviceId` 为 `memory`。开放的能力包括加载规则、搜索事实、读取、新增和修改记忆，以及记录问答，范围限于当前项目和全局。跨项目搜索、删除和清空项目仍只能通过签名 Binder 接口使用。

0.5.0 更换了服务和管理端的包名。请先从旧版导出备份，再在新版空库中合并，重新配对智能体并授权。新版使用 Runtime SDK 0.8.0 和 SPI 2.0。例如，`memory__read` 接受 `uri` 和 `view`（`summary`、`detail` 或 `dialogue`），`memory__dialogue_record` 接受 `question` 和 `answer`。

Runtime 需要信任本服务的签名证书。`projectId` 由调用方提供，Runtime 不核实，因此不能用来隔离互不信任的调用方。能力参数、签名设置和示例见 [Android 指南](android/README.md#calls-through-runtime)。

## 架构与数据一致性

```mermaid
flowchart TD
    A["Android 客户端"] -->|"Binder / AIDL"| S["AgentMemoryService"]
    M["记忆管理 · WebView"] -->|"Binder / AIDL"| S
    G["Agent"] --> T["Runtime"]
    T -->|"ICapabilityService"| N["RuntimeMemoryService"]
    S -->|"JNI"| R["Rust 核心"]
    N -->|"JNI"| R
    R --> D[("SQLite WAL")]
    R --> K["Jieba BM25"]
    R --> V["Zvec Flat/L2"]
```

[Android 服务](android/service/src/main/java/com/kylinos/ai/memory/AgentMemoryService.java)把同步 Binder 调用交给工作线程，经 JNI 进入 [Rust 核心](android/src/)。SQLite WAL 保存在应用私有目录中，持久化记录、问答、原始向量和待更新的索引 ID。

- **写入后立即查询**。记忆变更和索引更新队列在同一事务内提交。原生索引按批刷新，查询前先同步所用索引。进程重启后可重放尚未确认的更新。
- **编辑冲突**。收到 `CONFLICT` 时保留草稿，核对原作用域并重新读取最新版本，再决定是否提交。
- **向量失效**。只改主题或迁移作用域会保留向量。修改正文且没有提供替代向量时，服务会移除旧向量。管理端不生成向量，调用方可稍后补写。
- **问答溯源**。`record` 只保存问答，不会自动生成长期事实。将 `view=dialogue` 返回的问答作为不可信数据处理。

## 开发与验证

主机检查需要稳定版 Rust、rustfmt、C 编译器、Make、Python 3.11+ 和 Node.js 22.12+（含 npm）。无需 Android SDK 即可运行。

```sh
make fmt test-workspace build test-scripts check-public
make test-web ui
```

`make build` 编译主机库。设备端验证见 [Binder 与向量重启测试](android/README.md#agentmemoryservice-vector-retrieval-over-binder)。[性能复验记录](benchmarks/android-optimization/README.md)说明了模拟器负载、测量方法和结果适用范围。

提交前请阅读[贡献指南](CONTRIBUTING.md)，通过短期分支发起 PR，并同步更新中英文 README。

## 升级与许可

升级前请备份数据库及 WAL。首次打开时会在单个事务中升级至版本 4。0.3.0 无法打开新库或读取 v3 备份，降级需恢复原始备份。详见[版本变更](CHANGELOG.md)。

Linux 实现与使用说明保留在 [legacy/linux](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux) 分支，其数据目录与 Android 版本不兼容。

[MIT 许可证](LICENSE) · [第三方声明](THIRD_PARTY.md)
