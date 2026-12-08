# Keep kotlinx.serialization serializers & Wire Protocol DTOs for R8 release builds
-keepattributes *Annotation*,InnerClasses
-dontnote kotlinx.serialization.**

-keepclassmembers class kotlinx.serialization.json.** { *; }
-keep,includedescriptorclasses class com.warpstation.proto.**$$serializer { *; }
-keepclassmembers class com.warpstation.proto.** {
    *** Companion;
}
-keep,includedescriptorclasses class com.warpstation.app.data.**$$serializer { *; }
-keepclassmembers class com.warpstation.app.data.** {
    *** Companion;
}
