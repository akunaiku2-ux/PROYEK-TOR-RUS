# UniFFI + JNA native bindings — do not obfuscate or strip!
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { *; }
-keep class uniffi.** { *; }
-keepclassmembers class uniffi.** { *; }
-keep class id.alirin.torrent.core.** { *; }
-dontwarn java.awt.**
-dontwarn javax.naming.**

# Keep Kotlinx Serialization DTOs
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keep,includedescriptorclasses class id.alirin.torrent.**$$serializer { *; }
-keepclassmembers class id.alirin.torrent.** {
    *** Companion;
}
-keepclasseswithmembers class id.alirin.torrent.** {
    kotlinx.serialization.KSerializer serializer(...);
}
