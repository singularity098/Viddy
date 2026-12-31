package io.github.singularity098.viddy.ui

import android.os.Environment
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.FileKind
import io.github.singularity098.viddy.core.FileRow
import io.github.singularity098.viddy.core.Folder
import io.github.singularity098.viddy.core.Level
import io.github.singularity098.viddy.core.SettingsState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private fun FileKind.icon() = when (this) {
    FileKind.FOLDER -> ViddyIcons.Folder
    FileKind.VIDEO -> ViddyIcons.Film
    FileKind.SOUND -> ViddyIcons.Note
    FileKind.SUBTITLE -> ViddyIcons.Subs
    FileKind.OTHER -> ViddyIcons.File
}

/** The folders of the device: a tap opens a folder or plays a file, a long press offers more. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
@Composable
fun BrowserScreen(
    store: Store,
    settings: SettingsState?,
    playing: String?,
    storageChanged: Int,
    onClose: () -> Unit,
    onAddress: () -> Unit,
    onOpenFile: () -> Unit,
    onExport: () -> Unit,
    onShare: (String) -> Unit,
    onNetworkShare: (ShareRequest) -> Unit,
) {
    val home = settings?.videoDirs?.firstOrNull { it.home }?.path ?: return
    // A folder of the phone: a share would be woken unasked.
    val local = settings.videoDirs.firstOrNull { it.home && !it.remote }?.path
        ?: settings.videoDirs.firstOrNull { !it.remote }?.path
        ?: Environment.getExternalStorageDirectory().path
    // Where it was the last time: beside what plays, else home.
    var path by rememberSaveable { mutableStateOf(playing?.substringBeforeLast('/') ?: local) }
    // Folders opened since: Back goes through them, then closes the browser.
    var trail by rememberSaveable { mutableStateOf(emptyList<String>()) }
    // (Brought back after the system ended Viddy: not to a share by itself.)
    remember {
        (store.engine?.asleep(path) == true).also {
            if (it) {
                path = local
                trail = emptyList()
            }
        }
    }
    var folder by remember { mutableStateOf<Folder?>(null) }
    // A network share that is slow to answer.
    var waiting by remember { mutableStateOf(false) }
    // Narrows what is listed.
    var text by rememberSaveable { mutableStateOf("") }
    // What the search is for, and what it has found.
    var words by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf<List<FileRow>?>(null) }
    var searching by remember { mutableStateOf(false) }
    var again by remember { mutableIntStateOf(0) }
    var refreshing by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    val focus = LocalFocusManager.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()

    // (Straight to the engine, past the queue of calls: a big folder is slow.)
    suspend fun <T> read(f: io.github.singularity098.viddy.core.Engine.() -> T): T? =
        withContext(Dispatchers.IO) { runCatching { store.engine?.f() }.getOrNull() }
    // (Signed in or out somewhere: what couldn't be read may be now.)
    LaunchedEffect(path, settings.showAll, storageChanged, again, settings.servers) {
        val other = folder?.path != path
        val slow = launch {
            delay(300)
            waiting = true
        }
        val anew = refreshing
        folder = try {
            read { list(path, anew) }
        } finally {
            slow.cancel()
            waiting = false
        }
        refreshing = false
        if (other) {
            text = ""
            val at = folder?.files?.indexOfFirst { it.path == playing } ?: -1
            list.scrollToItem((at - 2).coerceAtLeast(0))
        }
    }
    // As it is typed: shortly after typing stops.
    LaunchedEffect(path, words) {
        found = null
        searching = words.isNotBlank()
        if (!searching) return@LaunchedEffect
        delay(300)
        found = read { search(path, words.trim()) }.orEmpty()
        searching = false
    }
    fun go(to: String) {
        // (A search can find the folder shown: that only ends the search.)
        if (to == path) {
            text = ""
            words = ""
            focus.clearFocus()
            return
        }
        trail = trail + path
        path = to
        words = ""
        focus.clearFocus()
    }
    val opened by store.shareOpened.collectAsStateWithLifecycle()
    LaunchedEffect(opened) {
        val share = opened ?: return@LaunchedEffect
        store.shareOpened.value = null
        go(share)
        again++
    }
    BackHandler {
        when {
            text.isNotEmpty() || words.isNotEmpty() -> {
                text = ""
                words = ""
            }
            trail.isNotEmpty() -> {
                words = ""
                path = trail.last()
                trail = trail.dropLast(1)
            }
            else -> onClose()
        }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface).statusBarsPadding()) {
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { folder?.parent?.let(::go) }, enabled = folder?.parent != null) {
                Icon(ViddyIcons.Up, "The folder above")
            }
            IconButton(onClick = { go(home) }, enabled = path != home) { Icon(ViddyIcons.Home, "Home") }
            Text(
                folder?.name.orEmpty(),
                Modifier.weight(1f),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            IconButton(onClick = { onNetworkShare(ShareRequest()) }) { Icon(ViddyIcons.Network, "Add a network share") }
            IconButton(onClick = onOpenFile) { Icon(ViddyIcons.Open, "Open a file from anywhere") }
            IconButton(onClick = onAddress) { Icon(ViddyIcons.Globe, "Open an address") }
        }
        if (settings.videoDirs.size > 1) {
            // Local folders, then network shares on a line of their own.
            settings.videoDirs.partition { !it.remote }.toList().filter { it.isNotEmpty() }.forEach { dirs ->
                FlowRow(
                    Modifier.fillMaxWidth().padding(horizontal = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    dirs.forEach { d ->
                        FilterChip(
                            path == d.path || path.startsWith(d.path + "/"), { go(d.path) }, { Text(d.label) },
                            leadingIcon = if (d.remote) {
                                { Icon(ViddyIcons.Network, "On a network share", Modifier.size(18.dp)) }
                            } else null,
                        )
                    }
                }
            }
        }
        PathBar(path, folder?.takeIf { it.path == path }?.levels, ::go, { read { complete(it) }.orEmpty() }) { typed ->
            scope.launch {
                val to = read { typed(typed, path) } ?: return@launch
                if (to.file) {
                    store.send { open(to.path) }
                    onClose()
                } else {
                    go(to.path)
                }
            }
        }
        // The video folder a search looks through (none: below this one).
        val place = settings.videoDirs
            .filter { path == it.path || path.startsWith(it.path.trimEnd('/') + "/") }
            .maxByOrNull { it.path.length }
        SearchBox(text, "Filter", ViddyIcons.Filter) { text = it }
        SearchBox(words, "Search ${place?.label ?: "below this folder"}", ViddyIcons.Search) { words = it }
        if (waiting && !refreshing) LinearProgressIndicator(Modifier.fillMaxWidth())
        // (Not the last folder's files while a share is asked for this one's.)
        val folder = folder?.takeIf { it.path == path }
        val rows = (if (words.isBlank()) folder?.files else found).orEmpty()
            .filter { text.isBlank() || it.name.contains(text.trim(), ignoreCase = true) }
        PullToRefreshBox(
            refreshing,
            {
                refreshing = true
                again++
            },
            Modifier.weight(1f).navigationBarsPadding(),
        ) {
            LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 16.dp)) {
                if (searching) {
                    item { Box(Modifier.fillMaxWidth().padding(24.dp), Alignment.Center) { CircularProgressIndicator() } }
                } else if (rows.isEmpty() && folder != null) {
                    item {
                        val error = folder?.error.orEmpty()
                        EmptyMessage(
                            if (folder?.remote == true) ViddyIcons.Network else ViddyIcons.Folder,
                            when {
                                folder?.signIn == true -> "This share asks who you are"
                                error.isNotEmpty() -> "This folder can't be read"
                                words.isNotBlank() || text.isNotBlank() -> "Nothing found"
                                else -> "No videos here"
                            },
                            error,
                            action = if (folder?.signIn == true) {
                                {
                                    FilledTonalButton(onClick = { onNetworkShare(ShareRequest(path, folder.user, error)) }) {
                                        Text("Sign in…")
                                    }
                                }
                            } else null,
                        )
                    }
                }
                itemsIndexed(rows, key = { _, r -> r.path }) { _, r ->
                    var menu by remember { mutableStateOf(false) }
                    val isPlaying = r.path == playing
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .background(if (isPlaying) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surface)
                            .combinedClickable(
                                onLongClick = {
                                    if (r.kind != FileKind.FOLDER) {
                                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                        menu = true
                                    }
                                },
                            ) {
                                if (r.kind == FileKind.FOLDER) {
                                    go(r.path)
                                } else {
                                    store.send { open(r.path) }
                                    onClose()
                                }
                            }
                            .padding(horizontal = 16.dp, vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        if (r.kind == FileKind.FOLDER) PaintedIcon(r.kind.icon())
                        else Icon(r.kind.icon(), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Column(Modifier.weight(1f)) {
                            Text(r.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            if (r.detail.isNotEmpty()) {
                                Text(r.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                        DropdownMenu(menu, { menu = false }) {
                            DropdownMenuItem({ Text("Play") }, leadingIcon = { Icon(ViddyIcons.Play, null) }, onClick = {
                                menu = false
                                store.send { open(r.path) }
                                onClose()
                            })
                            if (r.kind == FileKind.VIDEO || r.kind == FileKind.SOUND) {
                                DropdownMenuItem({ Text("Export…") }, leadingIcon = { Icon(ViddyIcons.Export, null) }, onClick = {
                                    menu = false
                                    store.send { open(r.path) }
                                    onExport()
                                })
                            }
                            // (Other apps can't read it where it is.)
                            if (folder?.remote != true) DropdownMenuItem({ Text("Share") }, leadingIcon = { Icon(ViddyIcons.Share, null) }, onClick = {
                                menu = false
                                onShare(r.path)
                            })
                        }
                    }
                }
            }
        }
    }
}

/** A one-line box to filter or search by, with a button that empties it. */
@Composable
private fun SearchBox(value: String, hint: String, icon: ImageVector, onChange: (String) -> Unit) {
    val focus = LocalFocusManager.current
    OutlinedTextField(
        value,
        onChange,
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp),
        singleLine = true,
        placeholder = { Text(hint, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingIcon = { Icon(icon, null) },
        trailingIcon = if (value.isNotEmpty()) {
            { IconButton(onClick = { onChange("") }) { Icon(ViddyIcons.Close, "Clear") } }
        } else null,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
    )
}

/**
 * The folder's path: a tap on one of its levels goes there; one beside them,
 * or on the pencil, has it typed as text.
 */
@Composable
private fun PathBar(
    path: String,
    levels: List<Level>?,
    onGo: (String) -> Unit,
    // How what is typed can be finished; a folder ends in "/".
    complete: suspend (String) -> List<String>,
    onTyped: (String) -> Unit,
) {
    // What is being typed (none: the levels are shown).
    var edited by remember(path) { mutableStateOf<TextFieldValue?>(null) }
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    fun edit() {
        // (At its end, so that what is typed next is a folder in it.)
        val start = path.trimEnd('/') + "/"
        edited = TextFieldValue(start, TextRange(start.length))
    }
    fun done() {
        edited = null
        manager.clearFocus()
    }
    val margins = Modifier.fillMaxWidth().padding(horizontal = 12.dp)
    val value = edited
    if (value != null) {
        BackHandler { done() }
        LaunchedEffect(Unit) { focus.requestFocus() }
        var suggestions by remember { mutableStateOf(emptyList<String>()) }
        LaunchedEffect(value.text) {
            // (Not before anything is changed, nor at every letter.)
            suggestions = if (value.text == path) {
                emptyList()
            } else {
                delay(150)
                complete(value.text)
            }
        }
        OutlinedTextField(
            value,
            { edited = it },
            margins.focusRequester(focus),
            singleLine = true,
            trailingIcon = { IconButton(onClick = ::done) { Icon(ViddyIcons.Close, "Leave the path as it was") } },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
            keyboardActions = KeyboardActions(onGo = {
                done()
                onTyped(value.text)
            }),
        )
        suggestions.forEach { s ->
            Text(
                s,
                margins
                    .clickable {
                        if (s.endsWith("/")) {
                            edited = TextFieldValue(s, TextRange(s.length))
                        } else {
                            done()
                            onTyped(s)
                        }
                    }
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                style = MaterialTheme.typography.bodyMedium,
                // (Not cut off: its end is what tells them apart.)
            )
        }
        return
    }
    val scroll = rememberScrollState()
    // The deepest levels stay in view.
    LaunchedEffect(levels, scroll.maxValue) { scroll.scrollTo(scroll.maxValue) }
    Surface(
        onClick = ::edit,
        modifier = margins,
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceVariant,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(
                Modifier.weight(1f).horizontalScroll(scroll).padding(start = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                levels.orEmpty().forEachIndexed { i, level ->
                    if (i > 0) Text("/", color = MaterialTheme.colorScheme.outline)
                    Text(
                        level.label,
                        Modifier.clickable { onGo(level.path) }.padding(horizontal = 8.dp, vertical = 10.dp),
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (i == levels.orEmpty().lastIndex) {
                            MaterialTheme.colorScheme.onSurface
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = 1,
                    )
                }
            }
            IconButton(onClick = ::edit) { Icon(ViddyIcons.Pencil, "Edit the path", Modifier.size(20.dp)) }
        }
    }
}
