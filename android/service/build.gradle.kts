plugins {
    id("com.android.application")
}

android {
    namespace = "com.kylinos.ai.memory"
    buildFeatures { aidl = true }
    providers.gradleProperty("serviceLibs").orNull?.let { sourceSets["main"].jniLibs.srcDir(it) }
}

dependencies {
    implementation("com.kylinos.ai.capability:service-sdk")
    testImplementation("junit:junit:4.13.2")
}
