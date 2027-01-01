plugins {
    kotlin("jvm")
    id("org.jetbrains.compose") version "1.11.1"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20"
    application
}

configurations.all {
    resolutionStrategy.force("com.fasterxml.jackson.module:jackson-module-kotlin:2.18.3")
    resolutionStrategy.force("com.fasterxml.jackson.core:jackson-databind:2.18.3")
    resolutionStrategy.force("com.fasterxml.jackson.core:jackson-core:2.18.3")
    resolutionStrategy.force("com.fasterxml.jackson.core:jackson-annotations:2.18.3")
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

tasks.test {
    useJUnitPlatform()
    // The race tests run many threads for a few seconds; a hang must fail the build, not stall it.
    systemProperty("junit.jupiter.execution.timeout.default", "60 s")
    testLogging {
        events("failed", "skipped", "passed")
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
    // What is shipped (`ShippedProgram`), without JUnit, Gradle and the tests, which are on the class path of the
    // tests too. In a file: a hundred paths are too much for a command line.
    val program = sourceSets["main"].runtimeClasspath
    val list = temporaryDir.resolve("program.txt")
    systemProperty("tests.program", list.absolutePath)
    doFirst { list.writeText(program.asPath) }
}

// What the app keeps in the user's own folders goes into the build folder while tests run, new each time.
tasks.withType<Test>().configureEach {
    val home = temporaryDir.resolve("home")
    environment("APPDATA", home.absolutePath)
    systemProperty("user.home", home.absolutePath)
    systemProperty("tests.home", home.absolutePath)
    doFirst { home.deleteRecursively() }
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
        freeCompilerArgs.add("-Xannotation-default-target=param-property")
    }
}

// CloudStream app/ classes that plugins link against (CloudStreamApp, AcraApplication, DataStore,
// DataStoreHelper, network interceptors, sync/account stubs, repository models) are adapted directly
// in src/main/kotlin/com/lagradost/cloudstream3 rather than copied from desktop-app.

val pitestRuntime: Configuration by configurations.creating

dependencies {
    testImplementation(kotlin("test"))
    // A made-up plugin in the tests runs scripts with the library's engine.
    testImplementation(libs.rhino)
    implementation(project(":library"))
    implementation(project(":plugin-runtime"))
    implementation(project(":android-stubs"))
    implementation(project(":common"))
    implementation(libs.nicehttp)
    // NewPipe's downloader (DownloaderTestImpl) for the library's YouTube extractor; the library
    // keeps NewPipe internal, so the sidecar names the same pinned version to set it up.
    implementation(libs.newpipeextractor)
    // BoringSSL-backed TLS provider (same 2.5.2 pin as official CloudStream) so OkHttp's TLS
    // handshake matches Chromium/Android much more closely than stock JVM JSSE.
    implementation("org.conscrypt:conscrypt-openjdk-uber:2.5.2")
    implementation("com.google.code.gson:gson:2.11.0")
    implementation("com.fasterxml.jackson.module:jackson-module-kotlin:2.18.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.10.2")
    // Plugin settings (PluginSettingsScan reads plugin bytecode; SidecarPrefStore writes the
    // KeyValueStore at once). Same versions as plugin-runtime and common.
    implementation("org.ow2.asm:asm:9.6")
    implementation("org.ow2.asm:asm-tree:9.6")
    implementation("org.ow2.asm:asm-analysis:9.6")
    implementation(libs.sqldelight.sqlite.driver)
    // Compose Multiplatform Desktop + headless Skiko raster for live plugin settings UIs
    // (both Jetpack Compose plugins and adapted ShadowUi for Android View plugins).
    // Material 2 and materialIconsExtended (36 MB) are excluded to keep the bundle lean.
    implementation(compose.desktop.currentOs) {
        exclude(group = "org.jetbrains.compose.material", module = "material")
    }
    implementation(compose.runtime)
    implementation(compose.ui)
    implementation(compose.foundation)
    implementation(compose.material3)
    implementation(compose.animation)

    pitestRuntime("org.pitest:pitest-command-line:1.30.2")
    pitestRuntime("org.pitest:pitest-junit5-plugin:1.2.3")
}

application {
    mainClass.set("sidecar.SidecarMainKt")
}

tasks.register<JavaExec>("pitest") {
    group = "verification"
    description = "Run PITest mutation testing on cs-sidecar and CloudflareSolver/BrowserFetch."
    dependsOn("testClasses", ":plugin-runtime:classes")
    mainClass.set("org.pitest.mutationtest.commandline.MutationCoverageReport")

    val sidecarMain = sourceSets["main"].output.classesDirs
    val runtimeProject = project(":plugin-runtime")
    val runtimeMain = runtimeProject.extensions.getByType<SourceSetContainer>()["main"].output.classesDirs
    val defaultTargets = listOf(
        "sidecar.*",
        "com.lagradost.cloudstream3.*",
        "com.lagradost.runtime.loader.stubs.CloudflareSolver*",
        "com.lagradost.runtime.loader.stubs.BrowserFetch*",
    ).joinToString(",")
    val targets = (findProperty("pitestTargets") as String?)?.takeIf { it.isNotBlank() } ?: defaultTargets
    val threads = Runtime.getRuntime().availableProcessors().coerceIn(1, 6).toString()

    classpath = pitestRuntime + sidecarMain + runtimeMain + sourceSets["test"].runtimeClasspath
    doFirst {
        val mutablePaths = (sidecarMain.files + runtimeMain.files)
            .filter { it.exists() }
            .joinToString(",") { it.absolutePath }
        args(
            "--reportDir", layout.buildDirectory.dir("reports/pitest").get().asFile.absolutePath,
            "--targetClasses", targets,
            "--targetTests", "sidecar.*,stubs.*",
            "--sourceDirs", listOf(
                "${projectDir}/src/main/kotlin",
                "${runtimeProject.projectDir}/src/main/kotlin",
            ).joinToString(","),
            "--mutableCodePaths", mutablePaths,
            "--avoidCallsTo", "kotlin.jvm.internal.Intrinsics,kotlin.io.CloseableKt,com.lagradost.common.logging.AppLogger,java.util.logging,org.slf4j",
            "--threads", threads,
            "--timeoutConst", "6000",
            "--outputFormats", "HTML,XML",
            "--timestampedReports", "false",
            "--failWhenNoMutations", "false",
        )
    }
}
