# Keep kotlinx.serialization serializers
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.annnekkk.smartdoor.data.**$$serializer { *; }
-keepclassmembers class com.annnekkk.smartdoor.data.** {
    *** Companion;
}
-keepclasseswithmembers class com.annnekkk.smartdoor.data.** {
    kotlinx.serialization.KSerializer serializer(...);
}
