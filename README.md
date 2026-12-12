# AgentMemoryService for Android

[简体中文](README.zh-CN.md)

A bound Android service stores global and project memories in SQLite WAL. Same-signature clients use AIDL. The optional native Zvec build provides Jieba BM25 and Flat/L2 search over supplied vectors. Model providers are unconfigured.

## Get started

1. Follow the [ARM64 build guide](android/README.md#build-and-verify) to set up the SDK, NDK, Rust target, Node.js and native Zvec on Apple Silicon.
2. Run `make apk` from the repository root. Install the matching `service.apk` and `manager.apk` from `$V/cache/ams` using the [installation commands](android/README.md#offline-memory-manager).
3. Open **记忆管理** and select global or a project. Search the text, tap a record to edit it, or confirm deletion. The WebUI runs locally in the app.

See the [Binder contract](android/README.md#binder-contract), [development checks](CONTRIBUTING.md) and [Android measurements](benchmarks/android-optimization/README.md). Use an empty, isolated test installation for instrumentation.

The [legacy/linux branch](https://github.com/RuisongZhou/agent-memory-service/tree/legacy/linux) preserves the previous Linux service and its instructions. Its data directory is incompatible with Android.

[MIT license](LICENSE) · [Third-party notices](THIRD_PARTY.md)
