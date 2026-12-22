pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "agent-memory-service"

// The Service SDK is not published yet, so it is built from a checkout of agent-runtime-service.
includeBuild(providers.gradleProperty("runtimeDir").getOrElse("../../agent-runtime-service"))

include(":service", ":manager", ":test")
