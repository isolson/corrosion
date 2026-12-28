package io.github.isolson.corrosion.tv.ui

import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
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
import io.github.isolson.corrosion.tv.data.ServerProbe
import io.github.isolson.corrosion.tv.data.Session
import io.github.isolson.corrosion.tv.data.isCleartextRisk
import io.github.isolson.corrosion.tv.data.normalizeServer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class SignInBusy { Probe, Passkey, QuickConnect, Password }

data class SignInUi(
    val server: String = "",
    val probedServer: String? = null,
    val recent: List<String> = emptyList(),
    val probe: ServerProbe? = null,
    val code: String? = null,
    val usePassword: Boolean = false,
    val username: String = "",
    val password: String = "",
    val busyAction: SignInBusy? = null,
    val error: String? = null,
    val session: Session? = null,
) {
    val busy: Boolean get() = busyAction != null
    val isJellyfin: Boolean get() = probe?.isCorrosion == false
    val activeServer: String get() = probedServer ?: server.trim()
}

/** 401 is a bad password; 429 is the server's rate limit; anything else is reachability. */
fun passwordError(e: Exception, jellyfin: Boolean = false): String = when ((e as? ApiException)?.code) {
    401 -> if (jellyfin) "Wrong user name or password." else "Wrong user name or app password."
    429 -> "Too many attempts. Try again in a minute."
    else -> "Couldn't reach the server."
}

class SignInViewModel(private val graph: AppGraph) : ViewModel() {
    val ui = MutableStateFlow(SignInUi(recent = graph.history.servers()))
    private var flow: Job? = null

    init {
        ui.value.recent.firstOrNull()?.let { s ->
            ui.update { it.copy(server = s, username = graph.history.lastUser(s) ?: "") }
        }
    }

    fun setServer(s: String) {
        flow?.cancel()
        ui.update {
            it.copy(
                server = s,
                probedServer = null,
                probe = null,
                code = null,
                busyAction = null,
                error = null,
            )
        }
    }
    fun setUsername(s: String) = ui.update { it.copy(username = s) }
    fun setPassword(s: String) = ui.update { it.copy(password = s) }

    fun pickServer(s: String) {
        ui.update {
            it.copy(
                server = s,
                probedServer = null,
                probe = null,
                username = graph.history.lastUser(s) ?: it.username,
                error = null,
            )
        }
        probeServer()
    }

    /** Step 1 → Step 2: probe `/System/Info/Public` and `/QuickConnect/Enabled`. */
    fun probeServer() {
        val server = ui.value.server.trim()
        if (server.isEmpty()) return
        flow?.cancel()
        flow = viewModelScope.launch {
            ui.update { it.copy(busyAction = SignInBusy.Probe, error = null, code = null) }
            try {
                val p = graph.auth.probe(server)
                val normalized = normalizeServer(server)
                val defaultPassword = !p.isCorrosion
                ui.update {
                    if (it.server.trim() != server) return@update it
                    it.copy(
                        probe = p,
                        probedServer = normalized,
                        usePassword = defaultPassword,
                        username = it.username.ifEmpty { graph.history.lastUser(normalized).orEmpty() },
                        busyAction = null,
                        error = null,
                    )
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: ApiException) {
                ui.update {
                    if (it.server.trim() != server) return@update it
                    it.copy(busyAction = null, error = "The server said no (${e.code}). Check the address.")
                }
            } catch (_: Exception) {
                ui.update {
                    if (it.server.trim() != server) return@update it
                    it.copy(busyAction = null, error = "Can't reach the server. Check the address.")
                }
            }
        }
    }

    /** Step 2 → Step 1. */
    fun changeServer() {
        flow?.cancel()
        ui.update {
            it.copy(
                probe = null,
                probedServer = null,
                code = null,
                usePassword = false,
                password = "",
                busyAction = null,
                error = null,
            )
        }
    }

    fun togglePassword() {
        flow?.cancel()
        val nextPassword = !ui.value.usePassword
        ui.update { it.copy(usePassword = nextPassword, code = null, error = null, busyAction = null) }
        if (!nextPassword && ui.value.activeServer.isNotBlank() && ui.value.probe?.quickConnectEnabled == true) {
            startQuickConnect()
        }
    }

    /** Native passkey sign-in via AndroidX CredentialManager (phones and foldables). */
    fun signInWithPasskey(context: Context, username: String? = null) {
        val server = ui.value.activeServer
        if (server.isEmpty()) return
        if (!normalizeServer(server).startsWith("https://")) {
            ui.update { it.copy(error = "Passkeys need an https:// server address. Connect with a code instead.") }
            return
        }
        flow?.cancel()
        flow = viewModelScope.launch {
            ui.update { it.copy(busyAction = SignInBusy.Passkey, error = null, code = null) }
            try {
                val cleanUser = username?.trim()?.ifEmpty { null }
                val start = graph.auth.passkeyLoginStart(server, cleanUser)
                val pkJson = start.publicKeyJson
                if (pkJson == null) {
                    ui.update { it.copy(busyAction = null, error = "The server sent an invalid passkey challenge.") }
                    return@launch
                }
                when (val outcome = requestAndroidPasskey(context, pkJson)) {
                    is PasskeyOutcome.Assertion -> {
                        val s = graph.auth.signInWithPasskey(server, start.flow, outcome.credential)
                        ui.update { it.copy(session = s, busyAction = null) }
                    }
                    PasskeyOutcome.Canceled -> ui.update { it.copy(busyAction = null) }
                    is PasskeyOutcome.Error -> ui.update { it.copy(busyAction = null, error = outcome.message) }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: ApiException) {
                ui.update { it.copy(busyAction = null, error = "The server said no (${e.code}).") }
            } catch (_: Exception) {
                ui.update { it.copy(busyAction = null, error = "Couldn't sign in with a passkey.") }
            }
        }
    }

    /** Initiate, show the code, poll every 2 s, exchange. An expired code (404) starts over. */
    fun startQuickConnect() {
        val server = ui.value.activeServer
        if (server.isEmpty()) return
        flow?.cancel()
        flow = viewModelScope.launch {
            while (true) {
                ui.update { it.copy(code = null, error = null, busyAction = SignInBusy.QuickConnect) }
                try {
                    val qc = graph.auth.initiate(server)
                    ui.update { it.copy(code = qc.code, busyAction = null) }
                    graph.auth.awaitApproval(server, qc.secret)
                    ui.update { it.copy(busyAction = SignInBusy.QuickConnect) }
                    val s = graph.auth.exchange(server, qc.secret)
                    ui.update { it.copy(session = s, busyAction = null) }
                    return@launch
                } catch (e: CancellationException) {
                    throw e
                } catch (e: ApiException) {
                    if (e.code == 404 && ui.value.code != null) continue // code expired
                    val msg = if ((e.code == 401 || e.code == 403) && ui.value.isJellyfin) {
                        "Quick Connect isn't enabled on this server. Sign in with your password instead."
                    } else {
                        "The server said no (${e.code}). Check the address."
                    }
                    ui.update { it.copy(error = msg, busyAction = null, code = null) }
                    return@launch
                } catch (e: QuickConnectException) {
                    ui.update { it.copy(error = e.message, busyAction = null) }
                    return@launch
                } catch (_: Exception) {
                    ui.update { it.copy(error = "Can't reach the server. Check the address.", busyAction = null, code = null) }
                    return@launch
                }
            }
        }
    }

    fun signInWithPassword() {
        val u = ui.value
        val server = u.activeServer
        val trimmedUser = u.username.trim()
        if (server.isBlank() || trimmedUser.isEmpty()) return
        if (!u.isJellyfin && u.password.isBlank()) return
        flow?.cancel()
        flow = viewModelScope.launch {
            ui.update { it.copy(busyAction = SignInBusy.Password, error = null) }
            try {
                val pw = if (u.isJellyfin) u.password else u.password.trim()
                val s = graph.auth.signInWithPassword(server, trimmedUser, pw)
                ui.update { it.copy(session = s, password = "", busyAction = null) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                ui.update { it.copy(busyAction = null, error = passwordError(e, jellyfin = u.isJellyfin)) }
            }
        }
    }
}

@Composable
fun SignInScreen(graph: AppGraph, onSignedIn: (Session) -> Unit) {
    val vm: SignInViewModel = viewModel(key = "signin") { SignInViewModel(graph) }
    val ui by vm.ui.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val isTv = remember(context) {
        val mgr = context.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
        mgr?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
    }
    LaunchedEffect(ui.session) { ui.session?.let(onSignedIn) }

    val compact = LocalConfiguration.current.screenWidthDp < 720
    val probe = ui.probe
    val formContent: @Composable (Modifier) -> Unit = { colMod ->
        Column(colMod, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Image(painterResource(R.drawable.corrosion_mark), null, Modifier.size(56.dp))
            Text(probe?.serverName ?: "Corrosion", style = Tokens.DetailTitle, color = Tokens.Text)
            Text(
                if (probe != null) ui.activeServer.substringAfter("://") else "Sign in to your home cinema",
                style = Tokens.Body,
                color = Tokens.Text2,
            )
            Spacer(Modifier.height(8.dp))
            val focusKey = Triple(probe != null, ui.usePassword, probe?.quickConnectEnabled)
            val start = remember(focusKey) { FocusRequester() }
            LaunchedEffect(focusKey) {
                withFrameNanos { }
                runCatching { start.requestFocus() }
            }
            if (probe == null) {
                // Step 1: enter server URL and probe Corrosion vs. Jellyfin.
                GlassField(
                    ui.server, vm::setServer, "Server, e.g. tv.example.com",
                    modifier = if (ui.server.isBlank()) Modifier.focusRequester(start) else Modifier,
                    keyboard = KeyboardType.Uri,
                    onDone = vm::probeServer,
                )
                if (isCleartextRisk(ui.server)) {
                    Text("This server uses http://. Your sign-in can be read on the internet. Use https://.", style = Tokens.Caption, color = Tokens.Text2)
                }
                if (ui.recent.isNotEmpty()) {
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        ui.recent.take(3).forEach { s ->
                            Pill(s.removePrefix("https://").removePrefix("http://"), Icons.Outlined.Dns, { vm.pickServer(s) })
                        }
                    }
                }
                Pill(
                    if (ui.busy) "Connecting…" else "Continue",
                    Icons.AutoMirrored.Filled.ArrowForward,
                    vm::probeServer,
                    if (ui.server.isNotBlank()) Modifier.focusRequester(start) else Modifier,
                    primary = true,
                )
            } else if (ui.usePassword) {
                // Step 2 (password form): primary on Jellyfin, optional app password on Corrosion.
                GlassField(
                    ui.username, vm::setUsername, "User name",
                    modifier = Modifier.focusRequester(start),
                    autofillHint = FieldAutofill.Username,
                )
                GlassField(
                    ui.password, vm::setPassword,
                    if (ui.isJellyfin) "Password" else "App password",
                    password = true,
                    autofillHint = FieldAutofill.Password,
                    onDone = vm::signInWithPassword,
                )
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Pill(if (ui.busyAction == SignInBusy.Password) "Signing in…" else "Sign in", Icons.Filled.Key, vm::signInWithPassword, primary = true)
                    if (probe.isCorrosion && probe.nativePasskeyAndroid && !isTv && ui.username.isNotBlank()) {
                        Pill(
                            if (ui.busyAction == SignInBusy.Passkey) "Signing in…" else "Use passkey for user",
                            Icons.Filled.Key,
                            { vm.signInWithPasskey(context, ui.username) },
                        )
                    }
                    if (probe.quickConnectEnabled) {
                        Pill("Use a code instead", Icons.Filled.Tv, vm::togglePassword)
                    }
                    Pill("Change server", Icons.AutoMirrored.Filled.ArrowBack, vm::changeServer)
                }
            } else {
                // Step 2 (Corrosion passkey / Quick Connect, or Jellyfin Quick Connect).
                val showNativePasskey = probe.isCorrosion && probe.nativePasskeyAndroid && !isTv
                val focusPasswordToggle = !showNativePasskey && !probe.quickConnectEnabled
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    if (showNativePasskey) {
                        Pill(
                            if (ui.busyAction == SignInBusy.Passkey) "Signing in…" else "Sign in with Passkey",
                            Icons.Filled.Key,
                            { vm.signInWithPasskey(context) },
                            Modifier.focusRequester(start),
                            primary = true,
                        )
                    }
                    if (probe.quickConnectEnabled) {
                        Pill(
                            if (ui.code == null) "Get a code" else "New code",
                            Icons.Filled.Tv,
                            vm::startQuickConnect,
                            if (!showNativePasskey) Modifier.focusRequester(start) else Modifier,
                            primary = !showNativePasskey,
                        )
                    }
                    Pill(
                        if (ui.isJellyfin) "Use a password" else "Use an app password",
                        Icons.Filled.Key,
                        vm::togglePassword,
                        if (focusPasswordToggle) Modifier.focusRequester(start) else Modifier,
                        primary = focusPasswordToggle,
                    )
                    Pill("Change server", Icons.AutoMirrored.Filled.ArrowBack, vm::changeServer)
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
                    if (ui.isJellyfin) "On another device, open Jellyfin → Quick Connect and enter this code."
                    else "On your phone, open $base/#/connect and enter this code.",
                    style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.widthIn(max = 380.dp),
                )
                Text("Waiting for approval…", style = Tokens.Caption, color = Tokens.Text3)
            } else if (ui.busyAction == SignInBusy.QuickConnect && probe != null) {
                Text("Asking the server for a code…", style = Tokens.Body, color = Tokens.Text2)
            } else if (ui.busyAction == SignInBusy.Passkey && probe != null) {
                Text("Waiting for passkey…", style = Tokens.Body, color = Tokens.Text2)
            } else if (probe != null) {
                Text("Choose how to sign in.", style = Tokens.Body, color = Tokens.Text2, modifier = Modifier.align(Alignment.Start))
            }
        }
    }

    if (compact) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 24.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            formContent(Modifier.fillMaxWidth().widthIn(max = 420.dp))
            if (probe != null && !ui.usePassword) {
                codeContent(Modifier.fillMaxWidth().widthIn(max = 420.dp))
            }
        }
    } else {
        Row(Modifier.fillMaxSize().padding(horizontal = Tokens.SafeX * 1.5f, vertical = Tokens.SafeY * 2), horizontalArrangement = Arrangement.spacedBy(56.dp)) {
            formContent(Modifier.width(380.dp))
            if (probe != null && !ui.usePassword) {
                codeContent(Modifier.padding(top = 70.dp))
            }
        }
    }
}
