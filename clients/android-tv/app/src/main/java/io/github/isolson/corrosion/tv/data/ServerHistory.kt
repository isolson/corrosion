package io.github.isolson.corrosion.tv.data

import android.content.SharedPreferences

/** Recent servers and the last user name per server. Non-secret; eligible for Auto Backup. */
class ServerHistory(private val prefs: SharedPreferences) {
    fun servers(): List<String> =
        prefs.getString(KEY, "").orEmpty().split('\n').filter { it.isNotBlank() }

    fun lastUser(server: String): String? = prefs.getString("user:$server", null)

    fun remember(server: String, userName: String?) {
        val list = (listOf(server) + servers().filter { it != server }).take(5)
        prefs.edit().apply {
            putString(KEY, list.joinToString("\n"))
            if (userName != null) putString("user:$server", userName)
        }.apply()
    }

    companion object {
        const val FILE = "server_history"
        private const val KEY = "servers"
    }
}
