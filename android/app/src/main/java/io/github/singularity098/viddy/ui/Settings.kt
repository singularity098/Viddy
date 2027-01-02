package io.github.singularity098.viddy.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Helpers
import io.github.singularity098.viddy.Store
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.github.singularity098.viddy.core.SettingsState


@Composable
fun SettingsScreen(
    store: Store,
    state: SettingsState?,
    /** As the player's. */
    insets: WindowInsets,
    onClose: () -> Unit,
    onPickFolder: (String) -> Unit,
    onNetworkShare: () -> Unit,
) {
    BackHandler(onBack = onClose)
    var about by remember { mutableStateOf(false) }
    if (about && state != null) AboutDialog(state.configPath, onDismiss = { about = false })
    val context = LocalContext.current.applicationContext
    val scope = rememberCoroutineScope()
    val helpers by store.helpers.collectAsStateWithLifecycle()
    var ytdlp by remember { mutableStateOf<String?>(null) }
    var updating by remember { mutableStateOf(false) }
    LaunchedEffect(helpers) {
        if (helpers) ytdlp = withContext(Dispatchers.IO) { runCatching { store.engine?.ytdlpVersion() }.getOrNull() }
    }
    Column(
        Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.surface)
            .windowInsetsPadding(insets.only(WindowInsetsSides.Top + WindowInsetsSides.End)),
    ) {
        // (The gear lies where the player's does, which opened this.)
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Settings", Modifier.weight(1f).padding(start = 12.dp), style = MaterialTheme.typography.titleMedium)
            IconButton(onClick = onClose) { Icon(ViddyIcons.Gear, "Close the settings", tint = MaterialTheme.colorScheme.primary) }
        }
        val s = state ?: return@Column
        LazyColumn(Modifier.weight(1f).navigationBarsPadding(), contentPadding = PaddingValues(bottom = 32.dp)) {
            item { SectionTitle("Video folders") }
            item { Hint("Folders the file browser switches between, in this order. The one picked is where it starts.") }
            s.videoDirs.forEachIndexed { i, d ->
                item(key = "dir:$i:${d.path}") {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clickable(role = Role.RadioButton) { store.send { setHomeDir(i.toUInt()) } }
                            .padding(start = 4.dp, end = 4.dp, bottom = 6.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(selected = d.home, onClick = { store.send { setHomeDir(i.toUInt()) } })
                            if (d.remote) {
                                Icon(ViddyIcons.Network, "On a network share", Modifier.padding(end = 8.dp).size(18.dp))
                            }
                            Text(d.label, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (s.videoDirs.size > 1) {
                                IconButton(onClick = { store.send { moveVideoDir(i.toUInt(), -1) } }, enabled = i > 0) {
                                    Icon(ViddyIcons.ChevronUp, "Move ${d.label} up")
                                }
                                IconButton(
                                    onClick = { store.send { moveVideoDir(i.toUInt(), 1) } },
                                    enabled = i < s.videoDirs.size - 1,
                                ) { Icon(ViddyIcons.ChevronDown, "Move ${d.label} down") }
                                IconButton(onClick = { store.send { removeVideoDir(i.toUInt()) } }) {
                                    Icon(ViddyIcons.Trash, "Remove ${d.label}")
                                }
                            }
                        }
                        Text(
                            d.path,
                            Modifier.padding(horizontal = 12.dp),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            item {
                FilledTonalButton(onClick = { onPickFolder("video") }, Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text("Add a folder…")
                }
            }
            item {
                FilledTonalButton(onClick = onNetworkShare, Modifier.padding(horizontal = 16.dp)) {
                    Text("Add a network share…")
                }
            }
            if (s.servers.isNotEmpty()) {
                item { Hint("Passwords kept for network shares, encrypted. The bin forgets one.") }
                s.servers.forEach { d ->
                    item(key = "server:${d.server}") {
                        Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                            Icon(ViddyIcons.Network, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(
                                if (d.user.isEmpty()) d.server else "${d.user} on ${d.server}",
                                Modifier.weight(1f).padding(horizontal = 12.dp),
                                maxLines = 1, overflow = TextOverflow.Ellipsis,
                            )
                            IconButton(onClick = { store.send { signOut(d.server) } }) {
                                Icon(ViddyIcons.Trash, "Forget the password for ${d.server}")
                            }
                        }
                    }
                }
            }

            item { SectionTitle("Playback") }
            item {
                SwitchRow("Close at the end", "Viddy closes when a video has played to its end.", s.closeAtEnd) {
                    store.send { setFlag("close-at-end", it) }
                }
            }
            if (s.closeAtEnd) item {
                SwitchRow("Only if opened from outside", "Closes after a video another app opened, not one picked in Viddy.", s.closeOnlyOutside) {
                    store.send { setFlag("close-only-outside", it) }
                }
            }
            item {
                SwitchRow("Play on in the background", "A video's sound goes on with the screen off, or where Android shows no small window for it. Music always does.", s.background) {
                    store.send { setFlag("background", it) }
                }
            }
            item {
                SwitchRow("Match the screen to the video", "With the controls hidden, the screen refreshes in step with the video, where it has such a rate. Some screens blink as they change.", s.matchRate) {
                    store.send { setFlag("match-rate", it) }
                }
            }
            item {
                DropdownLine("Sound in", s.audioLanguages, s.audioLanguage.toInt(), Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) { i ->
                    store.send { setAudioLanguage(i.toUInt()) }
                }
            }
            item {
                DropdownLine("Subtitles in", s.subtitleLanguages, s.subtitleLanguage.toInt(), Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) { i ->
                    store.send { setSubtitleLanguage(i.toUInt()) }
                }
            }
            item {
                DropdownLine("ReplayGain", s.replaygains, s.replaygain.toInt(), Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) { i ->
                    store.send { setReplaygain(i.toUInt()) }
                }
            }
            item { Hint("ReplayGain plays everything equally loud, where a file has the tags for it: mostly music, few videos.") }
            item {
                SwitchRow("Decode in hardware", "Where it can. Turn it off if a video shows garbled.", s.hardware) {
                    store.send { setFlag("hardware", it) }
                }
            }

            item { SectionTitle("Online videos") }
            item {
                ButtonRow("Downloads", s.downloadDir, "Choose…") { onPickFolder("download") }
            }
            item {
                val detail = when {
                    updating -> "Updating…"
                    !helpers -> "Being unpacked, the first time…"
                    else -> ytdlp?.let { "Version $it" } ?: "It does not run on this device"
                }
                ButtonRow("yt-dlp", "$detail. Sites change often: update it when one stops working.", "Update", helpers && !updating) {
                    updating = true
                    scope.launch {
                        val v = withContext(Dispatchers.IO) { store.engine?.let { Helpers.update(context, it) } }
                        updating = false
                        if (v != null) ytdlp = v
                        store.toast(if (v != null) "yt-dlp is now version $v" else "yt-dlp could not be updated", v == null)
                    }
                }
            }

            item { SectionTitle("Exports") }
            item {
                ButtonRow("Export to", s.exportDir ?: "Beside the video", "Choose…") { onPickFolder("exports") }
            }
            if (s.exportDir != null) item {
                TextButton(onClick = { store.send { setExportDir(null) } }, Modifier.padding(horizontal = 8.dp)) {
                    Text("Export beside the video again")
                }
            }

            item { SectionTitle("Shaders") }
            item {
                ButtonRow("mpv shaders", s.shaderFolder ?: "Shaders made for mpv, not included", "Choose…") { onPickFolder("shaders") }
            }
            if (s.shaderFolder != null) item {
                TextButton(onClick = { store.send { setShaderFolder(null) } }, Modifier.padding(horizontal = 8.dp)) {
                    Text("Use no mpv shaders folder")
                }
            }
            item {
                ButtonRow("RetroArch shaders", s.presetFolder ?: "RetroArch's slang shaders, not included", "Choose…") { onPickFolder("presets") }
            }
            if (s.presetFolder != null) item {
                TextButton(onClick = { store.send { setPresetFolder(null) } }, Modifier.padding(horizontal = 8.dp)) {
                    Text("Use no RetroArch folder")
                }
            }

            item { SectionTitle("File browser") }
            item {
                SwitchRow("Show every file", "Not only folders, video and music.", s.showAll) {
                    store.send { setFlag("show-all", it) }
                }
            }

            item { SectionTitle("Display") }
            item { ThemePicker(s.theme) { name -> store.send { setTheme(name) } } }

            item {
                OutlinedButton(onClick = { about = true }, Modifier.padding(horizontal = 16.dp, vertical = 16.dp)) {
                    Text("About Viddy")
                }
            }
        }
    }
}

@Composable
private fun ButtonRow(title: String, detail: String, button: String, enabled: Boolean = true, onClick: () -> Unit) {
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(title) },
        supportingContent = { Text(detail) },
        trailingContent = { OutlinedButton(onClick = onClick, enabled = enabled) { Text(button) } },
    )
}

@Composable
private fun Hint(text: String) {
    Text(
        text,
        Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun SwitchRow(title: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) {
    ListItem(
        modifier = Modifier.clickable(role = Role.Switch) { onChange(!on) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(title) },
        supportingContent = if (detail.isNotEmpty()) {
            { Text(detail) }
        } else null,
        trailingContent = { Switch(checked = on, onCheckedChange = onChange) },
    )
}

/** The looks, as swatches of their paint. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ThemePicker(current: String, onPick: (String) -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        Text("Theme", style = MaterialTheme.typography.bodyLarge)
        FlowRow(
            Modifier
                .fillMaxWidth()
                .padding(top = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Looks.forEach { look ->
                val picked = look.name == current
                Column(
                    Modifier
                        .width(64.dp)
                        .clip(MaterialTheme.shapes.small)
                        .clickable(role = Role.RadioButton) { onPick(look.name) }
                        .semantics {
                            selected = picked
                            contentDescription = look.name
                        }
                        .padding(vertical = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Box(
                        Modifier
                            .size(44.dp)
                            .clip(CircleShape)
                            .background(look.paint())
                            .border(
                                if (picked) 3.dp else 1.dp,
                                if (picked) Color.White else Color.White.copy(alpha = 0.15f),
                                CircleShape,
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (picked) Icon(ViddyIcons.Check, null, Modifier.size(20.dp), tint = Color.Black)
                    }
                    Text(
                        look.name,
                        Modifier.padding(top = 4.dp),
                        style = MaterialTheme.typography.labelSmall,
                        color = if (picked) look.accent else MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
