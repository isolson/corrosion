package io.github.isolson.corrosion.tv.domain

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/** Direct-play profile for `POST /Items/{id}/PlaybackInfo`. No transcoding profiles. */
object DeviceProfile {
    val CONTAINERS = listOf("mp4", "m4v", "mov", "mkv", "webm", "ts")
    val VIDEO = listOf("h264", "hevc", "vp9", "av1")
    val AUDIO = listOf("aac", "ac3", "eac3", "mp3", "opus", "vorbis", "flac", "dts")

    /** MIME type per codec, for `MediaCodecList` narrowing at runtime. */
    val MIME = mapOf(
        "h264" to "video/avc", "hevc" to "video/hevc", "vp9" to "video/x-vnd.on2.vp9", "av1" to "video/av01",
        "aac" to "audio/mp4a-latm", "ac3" to "audio/ac3", "eac3" to "audio/eac3", "mp3" to "audio/mpeg",
        "opus" to "audio/opus", "vorbis" to "audio/vorbis", "flac" to "audio/flac", "dts" to "audio/vnd.dts",
    )

    /** [supports] narrows codecs; the default keeps the full contract list. */
    fun build(supports: (codec: String) -> Boolean = { true }): JsonObject = buildJsonObject {
        putJsonObject("DeviceProfile") {
            put("Name", "Corrosion Android TV")
            put(
                "DirectPlayProfiles",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("Type", "Video")
                            put("Container", CONTAINERS.joinToString(","))
                            put("VideoCodec", VIDEO.filter(supports).joinToString(","))
                            put("AudioCodec", AUDIO.filter(supports).joinToString(","))
                        },
                    )
                },
            )
            put("TranscodingProfiles", buildJsonArray {})
        }
    }
}
