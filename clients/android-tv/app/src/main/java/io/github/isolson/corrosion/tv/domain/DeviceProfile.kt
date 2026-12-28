package io.github.isolson.corrosion.tv.domain

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject

/**
 * PlaybackInfo request profile for `POST /Items/{id}/PlaybackInfo`.
 * Includes `DirectPlayProfiles` for Corrosion and Jellyfin direct play, plus HLS `TranscodingProfiles`
 * and external WebVTT `SubtitleProfiles` for Jellyfin servers (Corrosion ignores those two lists).
 */
object DeviceProfile {
    val CONTAINERS = listOf("mp4", "m4v", "mov", "mkv", "webm", "ts")
    val VIDEO = listOf("h264", "hevc", "vp9", "av1")
    val AUDIO = listOf("aac", "ac3", "eac3", "mp3", "opus", "vorbis", "flac", "dts")
    private val HLS_VIDEO = listOf("h264", "hevc")
    private val HLS_AUDIO = listOf("aac", "ac3", "eac3", "mp3")
    const val MAX_STREAMING_BITRATE = 120_000_000

    /** MIME type per codec, for `MediaCodecList` narrowing at runtime. */
    val MIME = mapOf(
        "h264" to "video/avc", "hevc" to "video/hevc", "vp9" to "video/x-vnd.on2.vp9", "av1" to "video/av01",
        "aac" to "audio/mp4a-latm", "ac3" to "audio/ac3", "eac3" to "audio/eac3", "mp3" to "audio/mpeg",
        "opus" to "audio/opus", "vorbis" to "audio/vorbis", "flac" to "audio/flac", "dts" to "audio/vnd.dts",
    )

    /** Surround codecs that commonly play by HDMI passthrough without a local decoder. */
    val PASSTHROUGH_AUDIO = setOf("ac3", "eac3", "dts")

    /**
     * True when [codec] has a matching lowercase MIME in [decoderMimes], or is a surround codec
     * supported via [supportsPassthrough]. Lets callers scan `MediaCodecList` once instead of per codec.
     */
    fun isCodecSupported(
        codec: String,
        decoderMimes: Set<String>,
        supportsPassthrough: (codec: String) -> Boolean = { false },
    ): Boolean {
        val mime = MIME[codec] ?: return false
        if (mime in decoderMimes) return true
        return codec in PASSTHROUGH_AUDIO && supportsPassthrough(codec)
    }

    /** [supports] narrows codecs; [forLive] disables direct play/stream so Jellyfin delivers HLS. */
    fun build(forLive: Boolean = false, supports: (codec: String) -> Boolean = { true }): JsonObject {
        val hlsVideo = HLS_VIDEO.filter(supports).ifEmpty { listOf("h264") }.joinToString(",")
        val hlsAudio = HLS_AUDIO.filter(supports).ifEmpty { listOf("aac") }.joinToString(",")
        return buildJsonObject {
            put("AutoOpenLiveStream", true)
            put("EnableDirectPlay", !forLive)
            put("EnableDirectStream", !forLive)
            put("EnableTranscoding", true)
            put("AllowVideoStreamCopy", true)
            put("AllowAudioStreamCopy", true)
            put("MaxStreamingBitrate", MAX_STREAMING_BITRATE)
            putJsonObject("DeviceProfile") {
                put("Name", "Corrosion Android TV")
                put("MaxStreamingBitrate", MAX_STREAMING_BITRATE)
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
                put(
                    "TranscodingProfiles",
                    buildJsonArray {
                        add(
                            buildJsonObject {
                                put("Type", "Video")
                                put("Protocol", "hls")
                                put("Container", "ts")
                                put("VideoCodec", hlsVideo)
                                put("AudioCodec", hlsAudio)
                                put("Context", "Streaming")
                                put("BreakOnNonKeyFrames", true)
                            },
                        )
                    },
                )
                put(
                    "SubtitleProfiles",
                    buildJsonArray {
                        add(
                            buildJsonObject {
                                put("Format", "vtt")
                                put("Method", "External")
                            },
                        )
                    },
                )
            }
        }
    }
}
