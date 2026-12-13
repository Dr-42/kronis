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
        versionCode = 2
        versionName = "0.2.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
}
