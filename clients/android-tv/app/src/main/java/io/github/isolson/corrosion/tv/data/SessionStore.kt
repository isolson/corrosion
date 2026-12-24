package io.github.isolson.corrosion.tv.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.Serializable
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@Serializable
data class Session(
    val server: String,
    val userId: String,
    val userName: String,
    val token: String,
    val isAdmin: Boolean = false,
    val liveTv: Boolean = false,
    val liveOnly: Boolean = false,
) {
    /** Never print the token. */
    override fun toString() = "Session(server=$server, user=$userName, admin=$isAdmin, liveTv=$liveTv)"
}

/** Seals bytes at rest. Android uses the Keystore; JVM tests use a fake. */
interface SecretCipher {
    fun encrypt(plain: ByteArray): ByteArray
    fun decrypt(sealed: ByteArray): ByteArray
}

/** AES-256-GCM with a non-exportable Android Keystore key. Output: 12-byte IV + ciphertext. */
class KeystoreCipher(private val alias: String = "corrosion.session") : SecretCipher {
    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    override fun encrypt(plain: ByteArray): ByteArray {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        return c.iv + c.doFinal(plain)
    }

    override fun decrypt(sealed: ByteArray): ByteArray {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, 12))
        return c.doFinal(sealed, 12, sealed.size - 12)
    }
}

/** One encrypted session file in `noBackupFilesDir`. Never synced, never backed up. */
class SessionStore(dir: File, private val cipher: SecretCipher) {
    private val file = File(dir, "session.bin")

    fun load(): Session? {
        if (!file.exists()) return null
        return runCatching {
            CorrosionJson.decodeFromString(Session.serializer(), cipher.decrypt(file.readBytes()).decodeToString())
        }.getOrElse {
            // Key lost (restore, OS reset): ask for Quick Connect again.
            clear()
            null
        }
    }

    fun save(session: Session) {
        val tmp = File(file.parentFile, "session.tmp")
        tmp.writeBytes(cipher.encrypt(CorrosionJson.encodeToString(Session.serializer(), session).encodeToByteArray()))
        Files.move(tmp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
    }

    fun clear() {
        file.delete()
    }
}

/** Stable per-device id. Not secret, not backed up (a restore is a new device). */
fun deviceId(dir: File): String {
    val f = File(dir, "device_id")
    if (f.exists()) f.readText().trim().takeIf { it.isNotEmpty() }?.let { return it }
    return java.util.UUID.randomUUID().toString().replace("-", "").also { f.writeText(it) }
}
