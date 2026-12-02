import com.android.build.api.dsl.ApplicationExtension
import org.gradle.kotlin.dsl.configure

plugins {
    alias(libs.plugins.android.application)
}

val isSigning = project.hasProperty("webrogueKeystore") || project.hasProperty("webrogueStorePassword") || project.hasProperty("webrogueKeyPassword") || project.hasProperty("webrogueKeyAlias")

configure<ApplicationExtension> {
    namespace = "dev.webrogue.runner"
    compileSdk = 36

    buildFeatures {
        resValues = true
    }

    // The dependency metadata block that AGP writes into the APK signing block
    // is encrypted with a Google Play key and therefore cannot be reproduced by
    // an external packer. Disable it so the template's release APK is fully
    // reproducible.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    signingConfigs {
        if(isSigning) {
            create("singing") {
                storeFile = project.file(project.property("webrogueKeystore") as String)
                storePassword = project.property("webrogueStorePassword") as String
                keyAlias = project.property("webrogueKeyAlias") as String
                keyPassword = project.property("webrogueKeyPassword") as String
            }
        }
    }

    defaultConfig {
        resValue(
            "string",
            "app_name",
            project.property("webrogueApplicationName") as String
        )
        applicationId = project.property("webrogueApplicationId") as String
        minSdk = 24
        targetSdk = 36
        versionCode = (project.property("webrogueVersionCode") as String).toInt()
        versionName = project.property("webrogueVersionName") as String
        if(isSigning) {
            signingConfig = signingConfigs.getByName("singing")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            // VCS metadata describes the checkout, not the WRAPP, so it cannot
            // be derived from the build inputs.
            vcsInfo {
                include = false
            }
        }
        debug {
            isDebuggable = true
            applicationIdSuffix = ".dev"
            vcsInfo {
                include = false
            }
        }
    }


    androidResources {
        noCompress.add("swrapp")
    }
}
