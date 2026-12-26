package io.github.isolson.corrosion.tv.e2e

import io.github.isolson.corrosion.tv.data.CorrosionJson
import kotlinx.serialization.Serializable
import org.junit.Assume.assumeTrue
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

@Serializable
data class HarnessInfo(
    val baseURL: String,
    val apiKey: String,
    val cookie: String,
    val adminId: String,
    val adminName: String,
    val kidId: String,
    val kidName: String,
    val requestsLog: String,
) {
    /** Keep the API key and session cookie out of test output. */
    override fun toString() = "HarnessInfo(baseURL=$baseURL)"
}

/**
 * Runs `clients/e2e/harness.py` against the compiled `target/debug/corrosion`: one JSON line on
 * stdout, then the server lives until stdin closes. Skips (Assume) without the binary or python3.
 */
class Harness private constructor(private val process: Process, val info: HarnessInfo) {
    fun close() {
        runCatching { process.outputStream.close() }
        if (!process.waitFor(10, TimeUnit.SECONDS)) process.destroyForcibly()
    }

    companion object {
        private fun repoRoot(): File? {
            var dir: File? = File("").absoluteFile
            while (dir != null) {
                if (File(dir, "clients/e2e/harness.py").isFile) return dir
                dir = dir.parentFile
            }
            return null
        }

        private fun hasPython(): Boolean = runCatching {
            ProcessBuilder("python3", "--version").redirectErrorStream(true).start().let {
                it.inputStream.readBytes()
                it.waitFor(10, TimeUnit.SECONDS) && it.exitValue() == 0
            }
        }.getOrDefault(false)

        fun start(): Harness {
            val root = repoRoot()
            assumeTrue("clients/e2e/harness.py not found", root != null)
            val bin = File(root, "target/debug/corrosion")
            assumeTrue("no server binary at target/debug/corrosion; run cargo build", bin.canExecute())
            assumeTrue("python3 not available", hasPython())
            val log = File.createTempFile("corrosion-harness", ".log").apply { deleteOnExit() }
            val p = ProcessBuilder("python3", "-I", File(root, "clients/e2e/harness.py").path, "--bin", bin.path)
                .redirectError(log)
                .start()
            val reader = Executors.newSingleThreadExecutor()
            val line = try {
                reader.submit<String?> { p.inputStream.bufferedReader().readLine() }.get(600, TimeUnit.SECONDS)
            } catch (e: Exception) {
                p.destroyForcibly()
                throw IllegalStateException("harness did not start: ${log.readText().takeLast(2000)}", e)
            } finally {
                reader.shutdown()
            }
            check(line != null) { "harness exited: ${log.readText().takeLast(2000)}" }
            return Harness(p, CorrosionJson.decodeFromString(HarnessInfo.serializer(), line))
        }
    }
}
