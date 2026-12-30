plugins {
    id("com.android.application")
}

android {
    namespace = "com.kylinos.ai.memory.manager"
    enableKotlin = false
    buildFeatures { aidl = true }
    sourceSets["main"].aidl.srcDir("../service/src/main/aidl")
    providers.gradleProperty("managerAssets").orNull?.let { sourceSets["main"].assets.srcDir(it) }
}
