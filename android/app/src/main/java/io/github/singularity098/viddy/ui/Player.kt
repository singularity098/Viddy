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
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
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
 * The video, with what plays it below; or, [full], over it: there a tap
 * brings the controls and they go again by themselves.
 */
@Composable
fun PlayerScreen(
    store: Store,
    now: NowState?,
    jobs: List<JobRow>,
    full: Boolean,
    modifier: Modifier,
    onBrowser: () -> Unit,
    onSettings: () -> Unit,
    onAddress: () -> Unit,
    onExport: () -> Unit,
    onFullscreen: () -> Unit,
    onSubtitleFile: () -> Unit,
    onShare: (String) -> Unit,
) {
    val open = now != null && now.state != PlayState.CLOSED
    val playing = now?.state == PlayState.PLAYING
    var sheet by rememberSaveable { mutableStateOf<Sheet?>(null) }
    var controls by remember { mutableStateOf(true) }
    // Counts touches of the controls: each keeps them a while longer.
    var touched by remember { mutableIntStateOf(0) }
    LaunchedEffect(full, controls, touched, playing, sheet) {
        if (full && controls && playing && sheet == null) {
            delay(3500)
            controls = false
        }
    }
    LaunchedEffect(full) { controls = true }
    val broken by store.broken.collectAsStateWithLifecycle()
    val isFull by rememberUpdatedState(full)

    val top = @Composable { title: Boolean ->
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBrowser) { Icon(ViddyIcons.Folder, "File browser") }
            Column(Modifier.weight(1f)) {
                if (title && open) TitleLines(now)
            }
            IconButton(onClick = onAddress) { Icon(ViddyIcons.Globe, "Open an address") }
            if (open) IconButton(onClick = { store.send { stop() } }) { Icon(ViddyIcons.Close, "Close the video") }
            IconButton(onClick = onSettings) { Icon(ViddyIcons.Gear, "Settings") }
        }
    }
    val below = @Composable {
        Controls(
            store, now, full,
            onTouched = { touched++ },
            onSheet = { sheet = it },
            onExport = onExport,
            onFullscreen = onFullscreen,
        )
    }

    Column(modifier) {
        if (!full) Box(Modifier.statusBarsPadding()) { top(false) }
        Box(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .background(if (open) Color.Black else Color.Transparent)
                .pointerInput(Unit) {
                    detectTapGestures(
                        onDoubleTap = { at ->
                            val third = size.width / 3
                            when {
                                at.x < third -> store.send { seekBy(-10.0) }
                                at.x > 2 * third -> store.send { seekBy(10.0) }
                                else -> onFullscreen()
                            }
                        },
                        onTap = { if (isFull) controls = !controls else store.send { playPause() } },
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            VideoSurface(store)
            when {
                broken != null -> Cover {
                    EmptyMessage(ViddyIcons.Info, "Viddy can't play", broken.orEmpty())
                }
                !open -> Cover {
                    EmptyMessage(ViddyIcons.Film, "Nothing is open", "Choose a video from your folders, or give the address of one online.") {
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Button(onClick = onBrowser) { Text("Your videos") }
                            OutlinedButton(onClick = onAddress) { Text("An address") }
                        }
                    }
                }
                now?.hasVideo == false && !now.buffering -> Cover {
                    PaintedIcon(ViddyIcons.Note, Modifier.size(96.dp))
                }
            }
            if (now?.buffering == true) CircularProgressIndicator(color = LocalLook.current.paintB)
            androidx.compose.animation.AnimatedVisibility(full && controls, enter = fadeIn(), exit = fadeOut()) {
                Column(
                    Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                0f to Color.Black.copy(alpha = 0.7f), 0.3f to Color.Transparent,
                                0.45f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.85f),
                            )
                        )
                        .windowInsetsPadding(WindowInsets.displayCutout),
                    verticalArrangement = Arrangement.SpaceBetween,
                ) {
                    top(true)
                    below()
                }
            }
        }
        if (!full) {
            Column(Modifier.navigationBarsPadding()) {
                Jobs(store, jobs, onShare)
                if (open) below()
            }
        }
    }

    when (sheet) {
        Sheet.Subtitles -> SubtitlesSheet(store, now, onFile = onSubtitleFile, onClose = { sheet = null })
        Sheet.Enhance -> EnhanceSheet(store, onClose = { sheet = null })
        Sheet.Speed -> SpeedSheet(store, now, onClose = { sheet = null })
        null -> {}
    }
}

/** Over the (black) surface. */
@Composable
private fun Cover(content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().background(ViddyBackground), contentAlignment = Alignment.Center) { content() }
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
    onTouched: () -> Unit,
    onSheet: (Sheet) -> Unit,
    onExport: () -> Unit,
    onFullscreen: () -> Unit,
) {
    val look = LocalLook.current
    val dim = if (full) look.text else MaterialTheme.colorScheme.onSurfaceVariant
    fun act(f: io.github.singularity098.viddy.core.Engine.() -> Unit) {
        onTouched()
        store.send(f)
    }
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = if (full) 0.dp else 10.dp, bottom = 8.dp)) {
        if (!full) TitleLines(now)
        Timeline(store, now, onTouched)

        val transport = @Composable {
            Row(
                (if (full) Modifier.widthIn(max = 400.dp) else Modifier).fillMaxWidth(),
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
                    if (full) 54.dp else 64.dp,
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
                if (full) Modifier else Modifier.fillMaxWidth().padding(top = 6.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Tool(ViddyIcons.Subs, "Subtitles and sound", (now?.subtitle ?: -1) >= 0, dim) { onSheet(Sheet.Subtitles) }
                Tool(ViddyIcons.Enhance, "Enhancements", now?.enhanced == true, dim) { onSheet(Sheet.Enhance) }
                Tool(ViddyIcons.Speed, "Speed and pitch", now?.speed != 1.0 || now.pitch != 0, dim) { onSheet(Sheet.Speed) }
                Tool(ViddyIcons.Export, "Export", false, dim, onExport)
                if (now?.hasVideo == true) {
                    Tool(if (full) ViddyIcons.FullscreenExit else ViddyIcons.Fullscreen, "Fullscreen", false, dim, onFullscreen)
                }
            }
        }
        if (full) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f, fill = false)) { transport() }
                tools()
            }
        } else {
            transport()
            tools()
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
private fun Timeline(store: Store, now: NowState?, onTouched: () -> Unit) {
    val look = LocalLook.current
    var dragging by remember { mutableStateOf<Float?>(null) }
    val length = now?.duration ?: 0.0
    val at = dragging ?: if (length > 0) (now!!.position / length).toFloat().coerceIn(0f, 1f) else 0f
    val marks = listOfNotNull(now?.a, now?.b).filter { length > 0 }.map { (it / length).toFloat() }
    Slider(
        value = at,
        onValueChange = {
            dragging = it
            onTouched()
            store.send { seekRoughly(it * length) }
        },
        onValueChangeFinished = {
            dragging?.let { f -> store.send { seek(f * length) } }
            dragging = null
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
