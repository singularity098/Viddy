package io.github.singularity098.viddy.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.ExportOptions
import io.github.singularity098.viddy.core.ExportPick
import kotlinx.coroutines.launch

/** A card over the player: a heading, what scrolls, and buttons under it. */
@Composable
private fun Card(
    icon: ImageVector,
    heading: String,
    onClose: () -> Unit,
    buttons: @Composable () -> Unit,
    content: @Composable () -> Unit,
) {
    Dialog(onDismissRequest = onClose, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(
            Modifier.imePadding().padding(16.dp).widthIn(max = 560.dp).fillMaxWidth(),
            shape = RoundedCornerShape(22.dp),
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(Modifier.padding(16.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    PaintedIcon(icon)
                    Text(heading, Modifier.weight(1f).padding(start = 12.dp), style = MaterialTheme.typography.titleLarge)
                    IconButton(onClick = onClose) { Icon(ViddyIcons.Close, "Close") }
                }
                Column(
                    Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) { content() }
                buttons()
            }
        }
    }
}

@Composable
private fun SwitchLine(label: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().clickable { onChange(!on) }, verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label)
            if (detail.isNotEmpty()) Dim(detail)
        }
        Switch(on, onChange)
    }
}

@Composable
private fun Dim(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun FolderLine(folder: String, onPick: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Folder", Modifier.widthIn(min = 92.dp))
        OutlinedButton(onClick = onPick, Modifier.weight(1f)) {
            Text(folder.substringAfterLast('/').ifEmpty { folder }, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Looks an address up, then streams or saves what is there. */
@Composable
fun AddressDialog(store: Store, host: Host, shared: String?, onClose: () -> Unit, onStarted: () -> Unit) {
    val state by store.address.collectAsStateWithLifecycle()
    val helpers by store.helpers.collectAsStateWithLifecycle()
    val a = state ?: return
    val focus = LocalFocusManager.current
    var url by rememberSaveable { mutableStateOf("") }
    var video by rememberSaveable(a.title) { mutableIntStateOf(a.firstVideo) }
    var sound by rememberSaveable(a.title) { mutableIntStateOf(a.firstSound.coerceAtLeast(0)) }
    var container by rememberSaveable { mutableIntStateOf(0) }
    var subtitles by rememberSaveable { mutableStateOf(true) }
    fun look(address: String, from: Boolean = false) {
        url = address
        focus.clearFocus()
        val cookies = host.cookies
        store.send {
            if (from) addressFromOutside()
            lookUp(address, cookies)
        }
    }
    LaunchedEffect(shared, helpers) { if (shared != null && helpers && shared != url) look(shared, from = true) }
    val formats = a.found && a.entries.isEmpty()
    val within = a.videos.getOrNull(video)?.withSound == true
    val pickedSound = if (within || a.sounds.isEmpty()) -1 else sound
    fun close() {
        store.send { forgetAddress() }
        onClose()
    }
    Card(ViddyIcons.Globe, "Open an address", ::close, buttons = {
        if (formats) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                OutlinedButton(onClick = {
                    store.send { saveAddress(video, pickedSound, container.toUInt(), subtitles) }
                    close()
                }) { Text("Save to disk") }
                Button(onClick = {
                    store.send { streamAddress(video, pickedSound, subtitles) }
                    onStarted()
                    close()
                }) { Text("Stream") }
            }
        } else {
            Button(
                onClick = { look(url) },
                Modifier.fillMaxWidth(),
                enabled = url.isNotBlank() && !a.busy && helpers,
            ) { Text(if (helpers) "Look it up" else "Unpacking yt-dlp, the first time…") }
        }
    }) {
        OutlinedTextField(
            url, { url = it },
            Modifier.fillMaxWidth(),
            singleLine = true,
            placeholder = { Text("https://…") },
            trailingIcon = if (url.isNotEmpty()) {
                { IconButton(onClick = { url = "" }) { Icon(ViddyIcons.Close, "Clear") } }
            } else null,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = { if (helpers && url.isNotBlank()) look(url) }),
        )
        SwitchLine(
            "Use cookies from a file",
            if (host.cookies.isNotEmpty()) host.cookies.substringAfterLast('/')
            else "A cookies.txt, for videos you have to be logged in for. Only for this address.",
            host.cookies.isNotEmpty(),
        ) { on -> if (on) host.pickFile("cookies") else host.cookies = "" }
        when {
            a.busy -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                CircularProgressIndicator(Modifier.size(24.dp), color = LocalLook.current.paintB)
                Text("Looking what is there…")
            }
            a.error.isNotEmpty() -> Text(a.error, color = MaterialTheme.colorScheme.error)
            !a.found && a.recent.isNotEmpty() -> {
                Dim("Recent")
                a.recent.forEach { r ->
                    Text(
                        r,
                        Modifier.fillMaxWidth().clickable(enabled = helpers) { look(r) }.padding(vertical = 8.dp),
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        if (a.found) {
            Text(a.title, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Dim(a.detail)
            a.entries.forEach { e ->
                Text(
                    e.title,
                    Modifier.fillMaxWidth().clickable { look(e.url) }.padding(vertical = 10.dp),
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (formats) {
            val m = Modifier
            DropdownLine("Video", a.videos.map { it.label }, video, m, placeholder = "Only sound here") { video = it }
            DropdownLine(
                "Sound", a.sounds, pickedSound, m, enabled = !within,
                placeholder = if (within) "Part of the video" else "None",
            ) { sound = it }
            DropdownLine("Save as", a.containers, container, m) { container = it }
            FolderLine(a.folder) { host.pickFolder("download") }
            if (a.hasSubtitles) {
                SwitchLine("Subtitles", "Offered while streaming, and put in the file when saving.", subtitles) { subtitles = it }
            }
        }
    }
}

/** What is open, written to a new file. */
@Composable
fun ExportDialog(store: Store, host: Host, onClose: () -> Unit) {
    var options by remember { mutableStateOf<ExportOptions?>(null) }
    var pick by remember { mutableStateOf<ExportPick?>(null) }
    var problem by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val helpers by store.helpers.collectAsStateWithLifecycle()
    val now by store.now.collectAsStateWithLifecycle()
    val estimate by store.estimate.collectAsStateWithLifecycle()
    // (Opened from the browser, the video may still be loading.)
    LaunchedEffect(now?.title, now?.buffering) {
        val o = store.ask { exportOptions() }
        options = o
        pick = o?.pick
    }
    LaunchedEffect(host.exportFolder, pick == null) {
        val f = host.exportFolder ?: return@LaunchedEffect
        pick = pick?.copy(folder = f) ?: return@LaunchedEffect
        host.exportFolder = null
    }
    LaunchedEffect(pick) { problem = pick?.let { p -> store.ask { exportProblem(p) } }.orEmpty() }
    // The size, for every choice that changes it (FFmpeg works it out).
    val sized = pick?.copy(name = "", folder = "")
    LaunchedEffect(sized, helpers) { if (helpers) sized?.let { p -> store.send { estimateExport(p) } } }
    DisposableEffect(Unit) { onDispose { store.send { forgetEstimate() } } }
    val o = options ?: return
    val p = pick ?: return
    val container = p.container.toInt()
    val picture = p.encode && !o.soundOnly[container]
    Card(ViddyIcons.Export, "Export", onClose, buttons = {
        if (problem.isNotEmpty()) Text(problem, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            TextButton(onClick = onClose) { Text("Cancel") }
            Button(
                enabled = problem.isEmpty() && p.name.isNotBlank() && helpers,
                onClick = { scope.launch { if (store.ask { startExport(p) } == true) onClose() } },
            ) { Text(if (helpers) "Export" else "Unpacking FFmpeg…") }
        }
    }) {
        val m = Modifier
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(p.encode, { pick = p.copy(encode = true) }, { Text("Re-encode") })
            FilterChip(!p.encode, { pick = p.copy(encode = false) }, { Text("Container only") })
        }
        Dim(
            if (p.encode) "Makes a new video as it looks and sounds now."
            else "Everything is copied as it is: quick, and nothing is lost. For making an MKV into an MP4 others can play, say."
        )
        DropdownLine("Container", o.containers, container, m) { pick = p.copy(container = it.toUInt()) }
        if (picture) {
            DropdownLine("Codec", o.codecs, p.codec.toInt(), m) { pick = p.copy(codec = it.toUInt()) }
            DropdownLine("Quality", o.qualities, p.quality.toInt(), m) { pick = p.copy(quality = it.toUInt()) }
            DropdownLine("Size", o.heights, p.height.toInt(), m) { pick = p.copy(height = it.toUInt()) }
            SwitchLine("Encode in hardware", "Much quicker; a little larger for the same quality.", p.hardware) {
                pick = p.copy(hardware = it)
            }
        }
        if (o.range.isNotEmpty()) SwitchLine("Only from A to B", o.range, p.range) { pick = p.copy(range = it) }
        if (p.encode) {
            SwitchLine(
                "With the enhancements",
                if (p.enhance) o.withEnhancements else o.withoutEnhancements,
                p.enhance,
            ) { pick = p.copy(enhance = it) }
        }
        if (estimate.isNotEmpty()) {
            Column {
                Text("Size of the file")
                Text(estimate, color = LocalLook.current.accent, style = MaterialTheme.typography.bodySmall)
            }
        }
        OutlinedTextField(
            p.name, { pick = p.copy(name = it) },
            Modifier.fillMaxWidth(),
            singleLine = true,
            label = { Text("File") },
            suffix = { Text("." + o.extensions[container]) },
        )
        FolderLine(p.folder) { host.pickFolder("export") }
    }
}
