plugins {
    id("com.android.application")
}

android {
    namespace = "dev.moss.memory.tests"
    enableKotlin = false
    buildFeatures { aidl = true }
    sourceSets["main"].aidl.srcDir("../service/src/main/aidl")
    providers.gradleProperty("testLibs").orNull?.let { sourceSets["main"].jniLibs.srcDir(it) }
}
