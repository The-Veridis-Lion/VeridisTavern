import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (!propFile.isFile) throw GradleException("Use pnpm run android:build to generate tauri.properties")
    propFile.inputStream().use { load(it) }
}

// Only the explicit offline-signing build may leave release APKs unsigned.
val offlineSigning = providers.environmentVariable("VERIDIS_ANDROID_OFFLINE_SIGNING").orNull == "1"
val keystore = Properties().apply {
    val props = rootProject.file("keystore.properties")
    if (!offlineSigning && props.isFile) props.inputStream().use { load(it) }
}
val releaseStore = keystore.getProperty("storeFile")?.let { file(it) }
val releaseAlias = keystore.getProperty("keyAlias")
val releasePassword = keystore.getProperty("password")
val hasReleaseKey = releaseStore?.isFile == true && !releaseAlias.isNullOrBlank() &&
    !releasePassword.isNullOrBlank() && !releaseAlias.equals("androiddebugkey", ignoreCase = true)

// Keep Gradle sync and debug builds independent of release credentials.
if (!offlineSigning && !hasReleaseKey) {
    tasks.configureEach {
        if (name.startsWith("pre") && name.endsWith("ReleaseBuild")) {
            doFirst {
                throw GradleException(
                    "Release builds require gen/android/keystore.properties with a non-debug " +
                        "keyAlias, password and existing storeFile. For offline signing run " +
                        "scripts/platforms/android-build.sh unsigned-arm64."
                )
            }
        }
    }
}

android {
    compileSdk = 36
    // Tauri/Wry derive generated Kotlin and JNI names from tauri.android.conf.json.
    // Only applicationId identifies the installed app, sandbox and FileProvider.
    namespace = "com.tauritavern.client"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.veridistavern.client"
        minSdk = 26
        targetSdk = 36
        // Tauri derives a monotonically increasing code from the shared semver.
        versionCode = tauriProperties.getProperty("tauri.android.versionCode")?.toIntOrNull()
            ?: throw GradleException("Missing Android version code in tauri.properties")
        versionName = tauriProperties.getProperty("tauri.android.versionName")
            ?: throw GradleException("Missing Android version name in tauri.properties")
    }
    signingConfigs {
        if (hasReleaseKey) create("release") {
            keyAlias = releaseAlias
            keyPassword = releasePassword
            storeFile = releaseStore
            storePassword = releasePassword
            // Some OEM installers read the v1 (JAR) certificate even though Android 7+ ignores it.
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            if (hasReleaseKey) signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                *fileTree(".") {
                    include("**/*.pro")
                    exclude("build/**")
                }
                    .plus(getDefaultProguardFile("proguard-android-optimize.txt"))
                    .toList().toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

androidComponents {
    onVariants(selector().withBuildType("release")) { variant ->
        // Compress native libraries in sideloaded release APKs.
        variant.packaging.jniLibs.useLegacyPackaging.set(true)
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

tasks.withType<KotlinCompile>().configureEach {
    exclude("**/com/tauritavern/client/generated/RustWebChromeClient.kt")
    exclude("**/com/tauritavern/client/generated/RustWebViewClient.kt")
}

dependencies {
    implementation("androidx.core:core:1.18.0-rc01")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
}

apply(from = file("tauri.build.gradle.kts"))
