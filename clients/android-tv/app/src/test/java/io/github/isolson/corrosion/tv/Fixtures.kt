package io.github.isolson.corrosion.tv

import io.github.isolson.corrosion.tv.data.Auth
import io.github.isolson.corrosion.tv.data.ClientInfo
import io.github.isolson.corrosion.tv.data.CorrosionApi
import io.github.isolson.corrosion.tv.data.SecretCipher
import io.github.isolson.corrosion.tv.data.SessionStore
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import java.io.File
import java.nio.file.Files

/** XOR "cipher" so the JVM test needs no Android Keystore. Ciphertext must differ from plaintext. */
class FakeCipher : SecretCipher {
    override fun encrypt(plain: ByteArray) = ByteArray(plain.size) { (plain[it].toInt() xor 0x5a).toByte() }
    override fun decrypt(sealed: ByteArray) = encrypt(sealed)
}

val CLIENT = ClientInfo(device = "Test TV", deviceId = "dev123", version = "0.1.0")

fun tempDir(): File = Files.createTempDirectory("corrosion").toFile()

fun json(body: String, code: Int = 200) =
    MockResponse().setResponseCode(code).setHeader("Content-Type", "application/json").setBody(body)

fun MockWebServer.base() = url("/").toString().trimEnd('/')

fun MockWebServer.api(token: String? = "tok") = CorrosionApi(base(), CLIENT, { token })

fun auth(store: SessionStore) = Auth(store, { server, token -> CorrosionApi(server, CLIENT, { token }) }, pollMs = 1)

const val AUTH_RESULT = """{"AccessToken":"tok-abc","ServerId":"srv",
  "User":{"Id":"u1","Name":"Alex","Policy":{"IsAdministrator":true,"EnableLiveTvAccess":true}},
  "SessionInfo":{"Id":"s1"}}"""
