package io.github.isolson.corrosion.tv.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.foundation.Image
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.AppGraph
import io.github.isolson.corrosion.tv.R
import io.github.isolson.corrosion.tv.data.ApiException
import io.github.isolson.corrosion.tv.data.QuickConnectException
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.isCleartextRisk
import io.github.isolson.corrosion.tv.data.normalizeServer
import androidx.compose.ui.focus.focusRequester
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class SignInUi(
    val server: String = "",
    val recent: List<String> = emptyList(),
    val code: String? = null,
    val usePassword: Boolean = false,
    val username: String = "",
    val password: String = "",
    val busy: Boolean = false,
    val error: String? = null,
    val session: Session? = null,
)

/** 401 is a bad password; 429 is the server's rate limit; anything else is reachability. */
fun passwordError(e: Exception): String = when ((e as? ApiException)?.code) {
    401 -> "Wrong user name or app password."
    429 -> "Too many attempts. Try again in a minute."
    else -> "Couldn't reach the server."
}

class SignInViewModel(private val graph: AppGraph) : ViewModel() {
    val ui = MutableStateFlow(SignInUi(recent = graph.history.servers()))
    private var flow: Job? = null

    init {
        ui.value.recent.firstOrNull()?.let { pickServer(it) }
    }

    fun setServer(s: String) = ui.update { it.copy(server = s, error = null) }
    fun setUsername(s: String) = ui.update { it.copy(username = s) }
    fun setPassword(s: String) = ui.update { it.copy(password = s) }
    fun pickServer(s: String) {
        ui.update { it.copy(server = s, username = graph.history.lastUser(s) ?: it.username) }
        if (!ui.value.usePassword) startQuickConnect()
    }

    fun togglePassword() {
        flow?.cancel()
        ui.update { it.copy(usePassword = !it.usePassword, code = null, error = null, busy = false) }
        if (!ui.value.usePassword && ui.value.server.isNotBlank()) startQuickConnect()
    }

    /** Initiate, show the code, poll every 2 s, exchange. An expired code (404) starts over. */
    fun startQuickConnect() {
        val server = ui.value.server.trim()
        if (server.isEmpty()) return
        flow?.cancel()
        flow = viewModelScope.launch {
            while (true) {
                ui.update { it.copy(code = null, error = null, busy = true) }
                try {
                    val qc = graph.auth.initiate(server)
                    ui.update { it.copy(code = qc.code, busy = false) }
                    graph.auth.awaitApproval(server, qc.secret)
                    ui.update { it.copy(busy = true) }
                    val s = graph.auth.exchange(server, qc.secret)
                    ui.update { it.copy(session = s) }
                    return@launch
                } catch (e: CancellationException) {
                    throw e
                } catch (e: ApiException) {
                    if (e.code == 404 && ui.value.code != null) continue // code expired
                    ui.update { it.copy(error = "The server said no (${e.code}). Check the address.", busy = false, code = null) }
                    return@launch
                } catch (e: QuickConnectException) {
                    ui.update { it.copy(error = e.message, busy = false) }
                    return@launch
                } catch (e: Exception) {
                    ui.update { it.copy(error = "Can't reach the server. Check the address.", busy = false, code = null) }
                    return@launch
                }
            }
        }
    }

    fun signInWithPassword() {
        val u = ui.value
        if (u.server.isBlank() || u.username.isBlank() || u.password.isBlank()) return
        flow?.cancel()
        flow = viewModelScope.launch {
            ui.update { it.copy(busy = true, error = null) }
            try {
                val s = graph.auth.signInWithPassword(u.server.trim(), u.username.trim(), u.password.trim())
                ui.update { it.copy(session = s, password = "") }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                ui.update { it.copy(busy = false, error = passwordError(e)) }
            }
        }
    }
}

@Composable
fun SignInScreen(graph: AppGraph, onSignedIn: (Session) -> Unit) {
    val vm: SignInViewModel = viewModel(key = "signin") { SignInViewModel(graph) }
    val ui by vm.ui.collectAsState()
    LaunchedEffect(ui.session) { ui.session?.let(onSignedIn) }

    val compact = LocalConfiguration.current.screenWidthDp < 720
    val formContent: @Composable (Modifier) -> Unit = { colMod ->
        Column(colMod, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Image(painterResource(R.drawable.corrosion_mark), null, Modifier.size(56.dp))
            Text("Corrosion", style = Tokens.DetailTitle, color = Tokens.Text)
            Text("Sign in to your home cinema", style = Tokens.Body, color = Tokens.Text2)
            Spacer(Modifier.height(8.dp))
            val start = initialFocus()
            GlassField(
                ui.server, vm::setServer, "Server, e.g. tv.example.com",
                modifier = if (ui.server.isBlank()) Modifier.focusRequester(start) else Modifier,
                keyboard = KeyboardType.Uri,
                onDone = { if (ui.usePassword) Unit else vm.startQuickConnect() },
            )
            if (isCleartextRisk(ui.server)) {
                Text("This server uses http://. Your sign-in can be read on the internet. Use https://.", style = Tokens.Caption, color = Tokens.Text2)
            }
            if (ui.recent.isNotEmpty()) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ui.recent.take(3).forEach { s -> Pill(s.removePrefix("https://").removePrefix("http://"), Icons.Outlined.Dns, { vm.pickServer(s) }) }
                }
            }
            if (ui.usePassword) {
                GlassField(ui.username, vm::setUsername, "User name")
                GlassField(ui.password, vm::setPassword, "App password", password = true, onDone = vm::signInWithPassword)
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Pill(if (ui.busy) "Signing in…" else "Sign in", Icons.Filled.Key, vm::signInWithPassword, primary = true)
                    Pill("Use a code instead", Icons.Filled.Tv, vm::togglePassword)
                }
            } else {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Pill(
                        if (ui.code == null) "Get a code" else "New code", Icons.Filled.Tv, vm::startQuickConnect,
                        if (ui.server.isNotBlank()) Modifier.focusRequester(start) else Modifier, primary = true,
                    )
                    Pill("Use an app password", Icons.Filled.Key, vm::togglePassword)
                }
            }
            ui.error?.let { Text(it, style = Tokens.Body, color = Tokens.Text) }
        }
    }
    val codeContent: @Composable (Modifier) -> Unit = { colMod ->
        Column(colMod, verticalArrangement = Arrangement.spacedBy(14.dp)) {
            val code = ui.code
            if (code != null) {
                val base = normalizeServer(ui.server)
                Text("Quick Connect", style = Tokens.Meta, color = Tokens.Text3)
                Text(code, style = Tokens.Code, color = Tokens.Text)
                Text(base.substringAfter("://"), style = Tokens.Label.copy(fontWeight = FontWeight.SemiBold), color = Tokens.Text2)
                Text(
                    "On your phone, open $base/#/connect and enter this code.",
                    style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.widthIn(max = 380.dp),
                )
                Text("Waiting for approval…", style = Tokens.Caption, color = Tokens.Text3)
            } else if (ui.busy) {
                Text("Asking the server for a code…", style = Tokens.Body, color = Tokens.Text2)
            } else {
                Text("Enter your server, then get a code.", style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.align(Alignment.Start))
            }
        }
    }

    if (compact) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 24.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            formContent(Modifier.fillMaxWidth().widthIn(max = 420.dp))
            if (!ui.usePassword) {
                codeContent(Modifier.fillMaxWidth().widthIn(max = 420.dp))
            }
        }
    } else {
        Row(Modifier.fillMaxSize().padding(horizontal = Tokens.SafeX * 1.5f, vertical = Tokens.SafeY * 2), horizontalArrangement = Arrangement.spacedBy(56.dp)) {
            formContent(Modifier.width(380.dp))
            if (!ui.usePassword) {
                codeContent(Modifier.padding(top = 70.dp))
            }
        }
    }
}
