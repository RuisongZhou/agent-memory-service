plugins {
    id("com.android.application")
}

android {
    namespace = "dev.moss.memory"
    buildFeatures { aidl = true }
    providers.gradleProperty("serviceLibs").orNull?.let { sourceSets["main"].jniLibs.srcDir(it) }
}

dependencies {
    implementation("agent-runtime-service:service-sdk")
    testImplementation("junit:junit:4.13.2")
}
