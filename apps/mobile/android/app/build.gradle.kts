plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "local.bmp.bmp_mobile"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // TODO: Specify your own unique Application ID (https://developer.android.com/studio/build/application-id.html).
        applicationId = "local.bmp.bmp_mobile"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        // AudioPlaybackCaptureConfiguration — the only way to capture another
        // app's media audio — is API 29. `flutter.minSdkVersion` is lower, so this
        // is pinned deliberately rather than inherited.
        minSdk = 29
        targetSdk = flutter.targetSdkVersion
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    buildTypes {
        release {
            // TODO: Add your own signing config for the release build.
            // Signing with the debug keys for now, so `flutter run --release` works.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

// === Rust engine ===
//
// `packages/bmp_bridge` loads the bridge by its stem — `libbmp_bridge.so` — which on
// Android means "whatever is in jniLibs for this ABI". Building it here keeps
// `flutter build apk` a single command, the same job windows/CMakeLists.txt does for
// the hub.
//
// This uses plain `cargo build --target <triple>` rather than cargo-ndk, because that
// is the path that was actually verified: rustc needs the NDK clang as both compiler
// and linker, and libopus has to be cross-built first. Put this in the environment
// (or in ~/.gradle/gradle.properties as systemProp.* / a wrapper script) before
// building:
//
//   NDK=$ANDROID_HOME/ndk/28.2.13676358; TC=$NDK/toolchains/llvm/prebuilt/linux-x86_64
//   export PATH=$TC/bin:$PATH
//   export CC_aarch64_linux_android=$TC/bin/aarch64-linux-android29-clang
//   export CXX_aarch64_linux_android=$TC/bin/aarch64-linux-android29-clang++
//   export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$TC/bin/aarch64-linux-android29-clang
//   # libopus: audiopus_sys runs CMake on bundled sources, which silently produces
//   # host objects for a cross build. Build it once with the NDK toolchain file and
//   # hand the result to the crate instead:
//   #   cmake -S ~/.cargo/registry/src/*/audiopus_sys-*/opus -B /tmp/opus \
//   #     -DCMAKE_TOOLCHAIN_FILE=$NDK/build/cmake/android.toolchain.cmake \
//   #     -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-29 -DBUILD_SHARED_LIBS=OFF \
//   #     -DCMAKE_INSTALL_PREFIX=/tmp/opus-install && cmake --build /tmp/opus --target install
//   export OPUS_NO_PKG=1 OPUS_STATIC=1 LIBOPUS_LIB_DIR=/tmp/opus-install
//
// BMP_CARGO_NDK=0 skips the whole task and uses whatever .so is already in jniLibs.
val bmpRepoRoot = file("../../../..").canonicalFile
val bmpBridgeManifest = bmpRepoRoot.resolve("rust/bmp-bridge/Cargo.toml")
val bmpJniLibs = file("src/main/jniLibs")
val bmpTargetDir = bmpRepoRoot.resolve("target")
// ABI -> Rust target. arm64-v8a covers every phone that can run API 29+ in practice;
// add "armeabi-v7a" to "armv7-linux-androideabi" / "x86_64" to "x86_64-linux-android"
// for 32-bit devices and the emulator.
val bmpAbis = mapOf("arm64-v8a" to "aarch64-linux-android")
val bmpCargoNdk = providers.environmentVariable("BMP_CARGO_NDK").orElse("1")

val buildBmpBridge = tasks.register("buildBmpBridge") {
    group = "build"
    description = "Cross-compile rust/bmp-bridge into jniLibs with cargo + the Android NDK"

    doLast {
        if (bmpCargoNdk.get() == "0") {
            logger.lifecycle("bmp: BMP_CARGO_NDK=0 — using the libbmp_bridge.so already in jniLibs")
            return@doLast
        }

        fun run(vararg cmd: String): Int {
            logger.lifecycle("bmp: $ " + cmd.joinToString(" "))
            val proc = ProcessBuilder(cmd.toList())
                .directory(bmpRepoRoot)
                .redirectErrorStream(true)
                .start()
            proc.inputStream.bufferedReader().forEachLine { logger.lifecycle("    $it") }
            return proc.waitFor()
        }

        if (run("cargo", "--version") != 0) {
            logger.warn(
                "bmp: cargo is not on PATH. The APK will build with whatever is in\n" +
                    "     $bmpJniLibs, and the sender shows a startup error instead of streaming."
            )
            return@doLast
        }

        for ((abi, triple) in bmpAbis) {
            // --no-default-features drops the engine's `device` feature, and with it
            // cpal's Android backend (oboe). oboe is C++ against the c++_shared STL,
            // the APK carries no C++ runtime, and HubService plays through AudioTrack --
            // so building it in makes libbmp_bridge.so fail to dlopen on the phone.
            if (run("cargo", "build", "--release", "--no-default-features", "--target", triple,
                    "--manifest-path", bmpBridgeManifest.absolutePath,
                    "--target-dir", bmpTargetDir.absolutePath, "-p", "bmp-bridge") != 0) {
                logger.warn("bmp: cargo build for $triple failed — see above. Skipping jniLibs/$abi.")
                continue
            }
            val so = bmpTargetDir.resolve("$triple/release/libbmp_bridge.so")
            if (!so.exists()) {
                logger.warn("bmp: expected $so after a successful build; not found, skipping.")
                continue
            }
            val dst = bmpJniLibs.resolve(abi)
            dst.mkdirs()
            so.copyTo(dst.resolve("libbmp_bridge.so"), overwrite = true)
            logger.lifecycle("bmp: installed ${so.length()} bytes of libbmp_bridge.so into $dst")
        }
    }
}

tasks.named("preBuild") {
    dependsOn(buildBmpBridge)
}
