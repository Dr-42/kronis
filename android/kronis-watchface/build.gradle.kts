plugins {
    id("com.android.application")
}

android {
    namespace = "dev.kronis.watchface"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.kronis.watchface"
        minSdk = 33
        targetSdk = 34
        versionCode = 3
        versionName = "0.3.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
}
