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

# Keep enum entries used by kotlinx.serialization & SharedPreferences persistence
-keepclassmembers enum com.warpstation.app.data.** {
    <fields>;
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
-keepclassmembers enum com.warpstation.proto.tls.** {
    <fields>;
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
-keepclassmembers enum com.warpstation.input.** {
    <fields>;
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
-keepclassmembers enum com.warpstation.media.** {
    <fields>;
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
