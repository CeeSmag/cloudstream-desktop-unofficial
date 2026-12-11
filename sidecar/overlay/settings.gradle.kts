pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        // Google's Maven Central mirror avoids repo.maven.apache.org 403/429 rate-limits on
        // shared CI runner IPs (e.g., AWS us-east-1), which otherwise also abort plugin
        // resolution when gradlePluginPortal() 303-redirects non-portal plugins there.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
        mavenLocal()
        maven("https://jitpack.io")
    }
}

rootProject.name = "cloudstream-windows"

include(":library")
project(":library").projectDir = file("android-reference/library")

include(":common")
project(":common").projectDir = file("common")

include(":android-stubs")
project(":android-stubs").projectDir = file("android-stubs")

include(":plugin-runtime")
project(":plugin-runtime").projectDir = file("plugin-runtime")

include(":player-abstraction")
project(":player-abstraction").projectDir = file("player-abstraction")

include(":desktop-app")
project(":desktop-app").projectDir = file("desktop-app")

include(":sandbox")
project(":sandbox").projectDir = file("plugin-sandbox")

include(":cs-sidecar")
include(":api-scanner")
