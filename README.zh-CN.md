# Android 记忆服务 AgentMemoryService

[English](README.md)

服务通过 SQLite WAL 保存全局和项目记忆，同签名应用通过 AIDL 读写。启用原生 Zvec 后支持 Jieba BM25 关键词检索和基于调用方所传向量的 Flat/L2 检索。模型接口尚未接入推理服务。

## 开始使用

1. 按 [ARM64 构建指南](android/README.md#build-and-verify) 在 Apple Silicon 上准备 SDK、NDK、Rust 目标、Node.js 和原生 Zvec。
2. 在仓库根目录执行 `make apk`，按[安装说明](android/README.md#offline-memory-manager)安装 `$V/cache/ams` 下同签名的 `service.apk` 和 `manager.apk`。
3. 打开「记忆管理」，切换全局或项目，可搜索正文、点开记录编辑或确认删除。WebUI 在应用内离线运行。

另见 [Binder 契约](android/README.md#binder-contract)、[开发与测试](CONTRIBUTING.md)及 [Android 性能复验](benchmarks/android-optimization/README.md)。运行仪器测试需使用隔离的空测试库。

[legacy/linux 分支](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux)保留原 Linux 服务和使用说明。原数据目录与 Android 不兼容。

[MIT 许可证](LICENSE) · [第三方声明](THIRD_PARTY.md)
