package io.github.isolson.corrosion.tv.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text
import io.github.isolson.corrosion.tv.BuildConfig
import io.github.isolson.corrosion.tv.data.Session

@Composable
fun SettingsScreen(nav: Nav, session: Session) {
    var autoplay by remember { mutableStateOf(nav.graph.autoplayNext) }
    var askStillWatching by remember { mutableStateOf(nav.graph.askStillWatching) }
    Column(
        Modifier.fillMaxSize().padding(start = Tokens.SafeX, end = 16.dp, top = if (touchLayout) 20.dp else 90.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text("Settings", style = Tokens.DetailTitle, color = Tokens.Text)
        Fact("Server", session.server)
        Fact("Signed in as", session.userName + if (session.isAdmin) " · Administrator" else "")
        Fact("Version", BuildConfig.VERSION_NAME)
        Fact("Device", nav.graph.client.device)
        Row(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier.padding(top = 10.dp).horizontalScroll(rememberScrollState()),
        ) {
            Pill("Autoplay next episode: " + if (autoplay) "On" else "Off", Icons.Filled.SkipNext, {
                autoplay = !autoplay
                nav.graph.autoplayNext = autoplay
            })
            Pill("Ask if I'm still watching: " + if (askStillWatching) "On" else "Off", Icons.Filled.Bedtime, {
                askStillWatching = !askStillWatching
                nav.graph.askStillWatching = askStillWatching
            })
            Pill("Sign out", Icons.AutoMirrored.Filled.Logout, { nav.signOut() })
        }
    }
}

@Composable
private fun Fact(label: String, value: String) {
    Row {
        Text(label, style = Tokens.Body, color = Tokens.Text3, modifier = Modifier.width(120.dp))
        Text(value, style = Tokens.Body, color = Tokens.Text)
    }
}
