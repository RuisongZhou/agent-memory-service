plugins {
    // Keep in step with agent-runtime-service, whose SDK is part of this build.
    id("com.android.application") version "9.5.3" apply false
}

// build.sh passes these properties. Unit tests need none of them.
val buildRoot = providers.gradleProperty("buildRoot").orNull
val keystore = providers.gradleProperty("keystore").orNull

subprojects {
    if (buildRoot != null) layout.buildDirectory = file("$buildRoot/$name")

    pluginManager.withPlugin("com.android.application") {
        extensions.configure<com.android.build.api.dsl.ApplicationExtension> {
            compileSdk = 36
            defaultConfig {
                minSdk = 34
                targetSdk = 36
                versionCode = 1
                versionName = "0.1.0"
            }
            // Stripped by build.sh. The libraries are looked up on disk.
            packaging.jniLibs {
                useLegacyPackaging = true
                keepDebugSymbols += "**/*.so"
            }
            if (keystore != null) {
                val local = signingConfigs.create("local") {
                    storeFile = file(keystore)
                    storePassword = "android"
                    keyAlias = "androiddebugkey"
                    keyPassword = "android"
                }
                buildTypes.getByName("release").signingConfig = local
            }
        }
    }
}
