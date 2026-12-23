# Contributing

Use a short-lived branch and a pull request. Keep commits focused. Describe the problem, resulting behavior, compatibility changes and validation. Update both READMEs together. Record upgrade instructions in [CHANGELOG.md](CHANGELOG.md).

## Layout

- [android/](android/README.md) contains the Rust core and native adapter in `src/`, and one Gradle module each for the services, the manager activity and the instrumentation client. Run the JVM tests of the AgentRuntimeService adapter with `./gradlew :service:testDebugUnitTest` in this directory.
- [crates/memory-rules/](crates/memory-rules/) supplies pure rules used by storage and retrieval.
- [web/](web/) builds the manager assets. The page requires the Android WebView bridge.
- [standalone-app/](standalone-app/README.md) is a separate app, **Agent 记忆**, that packages the daemon of legacy/linux. It shares no code or data with the modules above, has its own build scripts, and neither `make` nor CI builds it.
- [benchmarks/android-optimization/](benchmarks/android-optimization/README.md) contains the isolated performance comparison.

## Checks

Use stable Rust with rustfmt, a C compiler, Make, Python 3.11+ and Node.js 22.12+ with npm.

```sh
make fmt test-workspace build test-scripts check-public
make test-web ui
```

The host build compiles libraries. CI runs the host checks and compiles the WebUI. For device changes, also follow the [Android guide](android/README.md) and run `make apk` with the external toolchain configured. Use synthetic data and a dedicated empty installation. Report the actual engine and device used.

Keep transport, runtime, storage, retrieval and pure rules separate. Validate external input at entry. Journal index changes in the record transaction. Keep tests next to behavior. Do not commit signing material, weights, databases, generated traces, build outputs or caches. Attribute copied code in [THIRD_PARTY.md](THIRD_PARTY.md).
