// Overlay of the pinned file: adds the lifecycle classes that activities, dialogs and fragments hand out.
plugins {
    kotlin("jvm")
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

dependencies {
    implementation(kotlin("stdlib"))
    implementation(libs.kotlinx.coroutines.core)
    implementation(project(":common"))
    // The very versions Compose brings into cs-sidecar, so the package gets no further library.
    api("androidx.lifecycle:lifecycle-common-jvm:2.9.4")
    api("androidx.lifecycle:lifecycle-runtime-desktop:2.9.4")
}

sourceSets {
    main {
        kotlin.srcDirs("src/main/java")
        java.srcDirs("src/main/java")
    }
}
