# Corrosion Android TV R8 / ProGuard rules
# Keep kotlinx.serialization generated serializers and DTO companion factories.
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt

-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class io.github.isolson.corrosion.tv.data.**$$serializer { *; }
-keepclassmembers class io.github.isolson.corrosion.tv.data.** {
    *** Companion;
}
-keepclasseswithmembers class io.github.isolson.corrosion.tv.data.** {
    kotlinx.serialization.KSerializer serializer(...);
}

# OkHttp optional platform providers not present on Android
-dontwarn org.bouncycastle.**
-dontwarn org.conscrypt.**
-dontwarn org.openjsse.**
-dontwarn okhttp3.internal.platform.**
