package io.github.singularity098.viddy.ui

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsIgnoringVisibility
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.JobRow
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.PlayState
import io.github.singularity098.viddy.core.clock
import kotlinx.coroutines.delay

/** Which sheet is up. */
private enum class Sheet { Subtitles, Enhance, Speed }

/**
 * The video, over the whole window, black around it. A tap brings the
 * controls, black too, and they go again by themselves while it plays; for
 * music, or with nothing open, they stay.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PlayerScreen(
    store: Store,
    now: NowState?,
    jobs: List<JobRow>,
    /** On its side, for a wide video. */
    full: Boolean,
    /** There is something to go fullscreen for. */
    canTurn: Boolean,
    modifier: Modifier,
    onBrowser: () -> Unit,
    onSettings: () -> Unit,
    onAddress: () -> Unit,
    onExport: () -> Unit,
    onFullscreen: () -> Unit,
    onSubtitleFile: () -> Unit,
    onShare: (String) -> Unit,
    /** Told whether the controls show. */
    onControls: (Boolean) -> Unit,
) {
    val open = now != null && now.state != PlayState.CLOSED
    val playing = now?.state == PlayState.PLAYING
    val music = open && now?.hasVideo == false && !now.buffering
    val watching = open && !music
    var sheet by rememberSaveable { mutableStateOf<Sheet?>(null) }
    var wanted by remember { mutableStateOf(false) }
    // Counts touches of the controls: each keeps them a while longer.
    var touched by remember { mutableIntStateOf(0) }
    var dragging by remember { mutableStateOf(false) }
    // A video starts without them; paused, they are there.
    LaunchedEffect(now?.path, now?.title) { wanted = false }
    LaunchedEffect(now?.state) { if (now?.state == PlayState.PAUSED) wanted = true }
    LaunchedEffect(wanted, touched, playing, sheet, dragging) {
        if (wanted && playing && sheet == null && !dragging) {
            delay(3500)
            wanted = false
        }
    }
    val controls = !watching || wanted
    LaunchedEffect(controls) { onControls(controls) }
    val broken by store.broken.collectAsStateWithLifecycle()
    val isWatching by rememberUpdatedState(watching)
    val turns by rememberUpdatedState(canTurn)
    val black = if (open) Modifier.background(Color.Black) else Modifier
    // (Between the buttons, a tap is no tap on the video.)
    val bar = black.pointerInput(Unit) { detectTapGestures { touched++ } }

    BoxWithConstraints(
        modifier
            .then(black)
            .pointerInput(Unit) {
                detectTapGestures(
                    onDoubleTap = { at ->
                        val third = size.width / 3
                        when {
                            at.x < third -> store.send { seekBy(-10.0) }
                            at.x > 2 * third -> store.send { seekBy(10.0) }
                            turns -> onFullscreen()
                        }
                    },
                    onTap = { if (isWatching) wanted = !wanted else store.send { playPause() } },
                )
            }
            .semantics {
                if (watching) onClick(if (wanted) "Hide the controls" else "Show the controls") {
                    wanted = !wanted
                    true
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        // A phone on its side: little height, much width.
        val low = maxHeight < 500.dp
        val oneRow = maxWidth >= 600.dp
        // Always of the window's size: as the controls come and go, the
        // picture stays where it is.
        VideoSurface(store)
        if (!watching) Box(Modifier.fillMaxSize().background(if (open) Color.Black else ViddyBackground))
        Column(Modifier.fillMaxSize()) {
            // (Where the system's bars go, also while they are hidden: the
            // buttons don't jump.)
            val above = if (full) WindowInsets.displayCutout else WindowInsets.statusBarsIgnoringVisibility.union(WindowInsets.displayCutout)
            val beneath = WindowInsets.navigationBarsIgnoringVisibility.union(WindowInsets.displayCutout)
            AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
                Row(
                    bar
                        .windowInsetsPadding(above.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                        .fillMaxWidth()
                        .padding(horizontal = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = onBrowser) { Icon(ViddyIcons.Folder, "File browser") }
                    Column(Modifier.weight(1f)) { if (low && open) TitleLines(now) }
                    if (open) IconButton(onClick = { store.send { stop() } }) { Icon(ViddyIcons.Close, "Close the video") }
                    IconButton(onClick = onSettings) { Icon(ViddyIcons.Gear, "Settings") }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                when {
                    broken != null -> EmptyMessage(ViddyIcons.Info, "Viddy can't play", broken.orEmpty())
                    !open -> EmptyMessage(ViddyIcons.Film, "Nothing is open", "Choose a video from your folders, or give the address of one online.") {
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Button(onClick = onBrowser) { Text("Your videos") }
                            OutlinedButton(onClick = onAddress) { Text("An address") }
                        }
                    }
                    music -> PaintedIcon(ViddyIcons.Note, Modifier.size(96.dp))
                }
            }
            AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
                Column(bar.windowInsetsPadding(beneath.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))) {
                    Jobs(store, jobs, onShare)
                    if (open) Controls(
                        store, now, full, canTurn,
                        title = !low,
                        oneRow = oneRow,
                        onTouched = { touched++ },
                        onDragging = { dragging = it },
                        onSheet = { sheet = it },
                        onExport = onExport,
                        onFullscreen = onFullscreen,
                    )
                }
            }
        }
        if (now?.buffering == true) CircularProgressIndicator(color = LocalLook.current.paintB)
    }

    when (sheet) {
        Sheet.Subtitles -> SubtitlesSheet(store, now, onFile = onSubtitleFile, onClose = { sheet = null })
        Sheet.Enhance -> EnhanceSheet(store, onClose = { sheet = null })
        Sheet.Speed -> SpeedSheet(store, now, onClose = { sheet = null })
        null -> {}
    }
}

/** Where mpv draws. */
@Composable
private fun VideoSurface(store: Store) {
    AndroidView(
        factory = { context ->
            SurfaceView(context).apply {
                holder.addCallback(object : SurfaceHolder.Callback {
                    override fun surfaceCreated(h: SurfaceHolder) = store.surface(h.surface)
                    override fun surfaceChanged(h: SurfaceHolder, format: Int, w: Int, height: Int) =
                        store.surfaceSize(w, height)
                    override fun surfaceDestroyed(h: SurfaceHolder) = store.surface(null)
                })
            }
        },
        // Clipped: the hole it makes for the picture would swallow what is
        // drawn above it too.
        modifier = Modifier.fillMaxSize().clipToBounds(),
    )
}

@Composable
private fun TitleLines(now: NowState?) {
    Text(
        now?.title.orEmpty(),
        Modifier.basicMarquee(initialDelayMillis = 2500),
        style = MaterialTheme.typography.titleMedium,
        maxLines = 1,
    )
    Text(
        now?.info.orEmpty(),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun Controls(
    store: Store,
    now: NowState?,
    full: Boolean,
    canTurn: Boolean,
    /** What plays is named here (else above). */
    title: Boolean,
    /** Wide enough for every button beside the others. */
    oneRow: Boolean,
    onTouched: () -> Unit,
    onDragging: (Boolean) -> Unit,
    onSheet: (Sheet) -> Unit,
    onExport: () -> Unit,
    onFullscreen: () -> Unit,
) {
    val look = LocalLook.current
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    fun act(f: io.github.singularity098.viddy.core.Engine.() -> Unit) {
        onTouched()
        store.send(f)
    }
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = if (title) 10.dp else 0.dp, bottom = 8.dp)) {
        if (title) TitleLines(now)
        Timeline(store, now, onTouched, onDragging)

        val transport = @Composable {
            Row(
                Modifier.widthIn(max = 400.dp).fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val ab = if (now?.b != null) "A to B repeats" else if (now?.a != null) "A is set: set B" else "Repeat from A to B"
                IconButton(onClick = { act { cycleAb() } }, Modifier.size(42.dp).semantics { stateDescription = ab }) {
                    Icon(
                        ViddyIcons.Ab, ab,
                        tint = if (now?.b != null) look.accent else if (now?.a != null) look.paintB else dim,
                    )
                }
                Small(ViddyIcons.Previous, "The video before") { act { previous() } }
                Small(ViddyIcons.FramePrev, "One frame back") { act { stepFrame(true) } }
                PaintedCircle(
                    if (oneRow) 54.dp else 64.dp,
                    onClick = { act { playPause() } },
                    onClickLabel = if (now?.state == PlayState.PLAYING) "Pause" else "Play",
                ) {
                    Crossfade(now?.state == PlayState.PLAYING, label = "play") { on ->
                        Icon(if (on) ViddyIcons.Pause else ViddyIcons.Play, null, Modifier.size(28.dp), tint = Color.Black)
                    }
                }
                Small(ViddyIcons.FrameNext, "One frame on") { act { stepFrame(false) } }
                Small(ViddyIcons.Next, "The next video") { act { next() } }
                IconButton(onClick = { act { toggleRepeat() } }, Modifier.size(42.dp)) {
                    Icon(ViddyIcons.Repeat, "Repeat the video", tint = if (now?.repeat == true) look.accent else dim)
                }
            }
        }
        val tools = @Composable {
            Row(
                if (oneRow) Modifier else Modifier.widthIn(max = 400.dp).fillMaxWidth().padding(top = 6.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Tool(ViddyIcons.Subs, "Subtitles and sound", (now?.subtitle ?: -1) >= 0, dim) { onSheet(Sheet.Subtitles) }
                Tool(ViddyIcons.Enhance, "Enhancements", now?.enhanced == true, dim) { onSheet(Sheet.Enhance) }
                Tool(ViddyIcons.Speed, "Speed and pitch", now?.speed != 1.0 || now.pitch != 0, dim) { onSheet(Sheet.Speed) }
                Tool(ViddyIcons.Export, "Export", false, dim, onExport)
                if (canTurn) {
                    Tool(if (full) ViddyIcons.FullscreenExit else ViddyIcons.Fullscreen, if (full) "Leave fullscreen" else "Fullscreen", false, dim, onFullscreen)
                }
            }
        }
        if (oneRow) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f, fill = false)) { transport() }
                tools()
            }
        } else {
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                transport()
                tools()
            }
        }
    }
}

@Composable
private fun Small(icon: ImageVector, label: String, onClick: () -> Unit) {
    IconButton(onClick = onClick, Modifier.size(42.dp)) { Icon(icon, label, Modifier.size(26.dp)) }
}

@Composable
private fun Tool(icon: ImageVector, label: String, on: Boolean, dim: Color, onClick: () -> Unit) {
    IconButton(onClick = onClick) { Icon(icon, label, tint = if (on) LocalLook.current.accent else dim) }
}

/** The position, with A and B marked. */
@Composable
private fun Timeline(store: Store, now: NowState?, onTouched: () -> Unit, onDragging: (Boolean) -> Unit) {
    val look = LocalLook.current
    var dragging by remember { mutableStateOf<Float?>(null) }
    val length = now?.duration ?: 0.0
    val at = dragging ?: if (length > 0) (now!!.position / length).toFloat().coerceIn(0f, 1f) else 0f
    val marks = listOfNotNull(now?.a, now?.b).filter { length > 0 }.map { (it / length).toFloat() }
    Slider(
        value = at,
        onValueChange = {
            dragging = it
            onDragging(true)
            onTouched()
            store.send { seekRoughly(it * length) }
        },
        onValueChangeFinished = {
            dragging?.let { f -> store.send { seek(f * length) } }
            dragging = null
            onDragging(false)
        },
        enabled = now?.seekable == true,
        colors = SliderDefaults.colors(
            thumbColor = look.accent,
            activeTrackColor = look.paintB,
            inactiveTrackColor = Color.White.copy(alpha = 0.18f),
            disabledInactiveTrackColor = Color.White.copy(alpha = 0.06f),
            disabledActiveTrackColor = Color.White.copy(alpha = 0.2f),
            disabledThumbColor = Color.White.copy(alpha = 0.25f),
        ),
        modifier = Modifier
            .fillMaxWidth()
            .semantics { contentDescription = "Position" }
            .drawWithContent {
                drawContent()
                // (The track is inset by half the thumb.)
                val inset = 2.dp.toPx()
                marks.forEach { m ->
                    val x = inset + m * (size.width - 2 * inset)
                    drawLine(look.accent, Offset(x, size.height * 0.2f), Offset(x, size.height * 0.8f), 3.dp.toPx())
                }
            },
    )
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        val style = MaterialTheme.typography.labelMedium
        val dim = MaterialTheme.colorScheme.onSurfaceVariant
        Text(dragging?.let { clock(it * length) } ?: now?.elapsed ?: "0:00", style = style, color = dim)
        Text(now?.total ?: "0:00", style = style, color = dim)
    }
}

/** What is being saved or exported, and what has been. */
@Composable
private fun Jobs(store: Store, jobs: List<JobRow>, onShare: (String) -> Unit) {
    val look = LocalLook.current
    jobs.forEach { j ->
        AnimatedVisibility(true) {
            Surface(
                Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                shape = RoundedCornerShape(14.dp),
                color = MaterialTheme.colorScheme.surfaceContainer,
            ) {
                Row(Modifier.padding(start = 14.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(j.title, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            j.text,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (j.failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = if (j.failed) 4 else 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (j.running) {
                            val m = Modifier.fillMaxWidth().padding(top = 6.dp)
                            if (j.fraction > 0f) {
                                LinearProgressIndicator({ j.fraction }, m, color = look.paintB)
                            } else {
                                LinearProgressIndicator(m, color = look.paintB)
                            }
                        }
                    }
                    if (!j.running && !j.failed) {
                        IconButton(onClick = { store.send { jobFile(j.id)?.let { open(it) } } }) { Icon(ViddyIcons.Play, "Play it") }
                        IconButton(onClick = { store.send { jobFile(j.id)?.let(onShare) } }) { Icon(ViddyIcons.Share, "Share it") }
                    }
                    IconButton(onClick = { store.send { closeJob(j.id) } }) {
                        Icon(ViddyIcons.Close, if (j.running) "Cancel" else "Put away")
                    }
                }
            }
        }
    }
}
