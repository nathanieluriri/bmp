package local.bmp.bmp_mobile

import java.nio.ByteBuffer

/// Direct line between the audio threads and Rust. Audio never passes through
/// Dart, so a busy UI cannot hold it up. Implemented in `bmp-bridge/src/native.rs`.
object Native {
    init {
        System.loadLibrary("bmp_bridge")
    }

    /// Hand over captured s16 stereo from a direct buffer. Returns a media command
    /// the hub wants carried out, 0 for none, -1 when nothing is sending.
    @JvmStatic
    external fun push(pcm: ByteBuffer, samples: Int): Int

    /// Fill a direct buffer with float stereo from the hub. False when no hub runs.
    @JvmStatic
    external fun render(pcm: ByteBuffer, samples: Int): Boolean

    @JvmStatic
    external fun raisePriority()

    @JvmStatic
    external fun mediaPlaying(playing: Boolean)

    @JvmStatic
    external fun pauseSource(on: Boolean)

    @JvmStatic
    external fun endSource()

    @JvmStatic
    external fun holdAll(on: Boolean)

    @JvmStatic
    external fun endHub()
}
