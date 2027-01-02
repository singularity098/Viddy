package io.github.singularity098.viddy.ui

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsIgnoringVisibility
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Pictures
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.JobRow
import io.github.singularity098.viddy.core.LookState
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.PlayState
import io.github.singularity098.viddy.core.clock
import kotlin.math.floor
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Which sheet is up. */
private enum class Sheet { Subtitles, Enhance, Motion, Shaders, ThreeD, Speed, More }

/** The buttons beside play, and play itself where there is little height. */
private val SMALL = 42.dp
private val PLAY_LOW = 54.dp
private val THUMB_WIDTH = 4.dp

/** What a finger can take hold of, half of it above the line. */
private val TIMELINE = 48.dp

/**
 * The video, over the whole window, black around it. A tap brings the
 * controls, which the picture shows through, and they go again by themselves
 * while it plays; for music, or with nothing open, they stay (what needs
 * something open is greyed out till there is).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PlayerScreen(
    store: Store,
    now: NowState?,
    look: LookState?,
    jobs: List<JobRow>,
    /** A video on a screen on its side. */
    full: Boolean,
    /** In the small window over other apps: nothing but the picture. */
    small: Boolean,
    /** Turning the screen would suit the video. */
    canTurn: Boolean,
    modifier: Modifier,
    onBrowser: () -> Unit,
    onSettings: () -> Unit,
    onAddress: () -> Unit,
    onExport: () -> Unit,
    onTurn: () -> Unit,
    onSubtitleFile: () -> Unit,
    onChooseShaders: () -> Unit,
    onChoosePresets: () -> Unit,
    onShare: (String) -> Unit,
    /** Told whether the controls show. */
    onControls: (Boolean) -> Unit,
) {
    val open = now != null && now.state != PlayState.CLOSED
    val playing = now?.state == PlayState.PLAYING
    val music = open && now?.hasVideo == false && !now.buffering
    val watching = open && !music
    var sheet by rememberSaveable { mutableStateOf<Sheet?>(null) }
    val effects = rememberSaveable(saver = EffectsPlace.Saver) { EffectsPlace() }
    val shaders = rememberSaveable(saver = ShadersPlace.Saver) { ShadersPlace() }
    // The information over the video.
    var info by rememberSaveable { mutableStateOf(false) }
    var surface by remember { mutableStateOf<SurfaceView?>(null) }
    val scope = rememberCoroutineScope()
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
    val controls = !small && (!watching || wanted)
    LaunchedEffect(controls) { onControls(controls) }
    // A mouse's pointer leaves a playing video once it has rested a second.
    var mouseMoves by remember { mutableIntStateOf(0) }
    var pointerHidden by remember { mutableStateOf(false) }
    LaunchedEffect(mouseMoves, playing, watching, controls) {
        pointerHidden = false
        if (playing && watching && !controls) {
            delay(1000)
            pointerHidden = true
        }
    }
    val broken by store.broken.collectAsStateWithLifecycle()
    val isWatching by rememberUpdatedState(watching)
    val movable by rememberUpdatedState(look?.movable == true)
    val black = if (open) Modifier.background(Color.Black) else Modifier
    // (Over the picture, grey would be hard to see.)
    val dim = if (watching) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant
    // (Between the buttons, a tap is no tap on the video.)
    val bar = (if (watching) Modifier.background(Color.Black.copy(alpha = 0.3f)) else black).pointerInput(Unit) { detectTapGestures { touched++ } }

    BoxWithConstraints(
        modifier
            .then(black)
            .pointerHoverIcon(
                if (pointerHidden) PointerIcon(android.view.PointerIcon.TYPE_NULL) else PointerIcon.Default,
                overrideDescendants = pointerHidden,
            )
            .pointerInput(Unit) {
                // (Looked at only: the gestures below still get everything.)
                awaitPointerEventScope {
                    while (true) {
                        val e = awaitPointerEvent(PointerEventPass.Initial)
                        if (e.changes.any { it.type == PointerType.Mouse }) mouseMoves++
                    }
                }
            }
            .pointerInput(Unit) {
                detectTapGestures(
                    onDoubleTap = { at ->
                        val third = size.width / 3
                        when {
                            at.x < third -> store.send { seekBy(-10.0) }
                            at.x > 2 * third -> store.send { seekBy(10.0) }
                            else -> store.send { playPause() }
                        }
                    },
                    onTap = { if (isWatching) wanted = !wanted else store.send { playPause() } },
                )
            }
            .pointerInput(Unit) { lookAround(store, { isWatching }, { movable }) }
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
        VideoSurface(store) { surface = it }
        if (!watching) Box(Modifier.fillMaxSize().background(if (open) Color.Black else ViddyBackground))
        Column(Modifier.fillMaxSize()) {
            // (Where the system's bars go, also while they are hidden: the
            // buttons don't jump.)
            val above = topInsets(full)
            val beneath = WindowInsets.navigationBarsIgnoringVisibility.union(WindowInsets.displayCutout)
            AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
                Row(
                    bar
                        .windowInsetsPadding(above.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                        .fillMaxWidth()
                        .padding(horizontal = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = onBrowser) { Icon(ViddyIcons.Panel, "File browser") }
                    Column(Modifier.weight(1f)) { if (low && open) TitleLines(now, dim) }
                    if (open) IconButton(onClick = { store.send { stop() } }) { Icon(ViddyIcons.Close, "Close the video") }
                    if (open) IconButton(onClick = { sheet = Sheet.More }) { Icon(ViddyIcons.More, "More: information, chapters") }
                    IconButton(onClick = onSettings) { Icon(ViddyIcons.Gear, "Settings") }
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                when {
                    broken != null -> EmptyMessage(ViddyIcons.Info, "Viddy can't play", broken.orEmpty())
                    !open -> EmptyMessage(ViddyIcons.Film, "Nothing is open", "Choose a video from your folders, or give the address of one online.", tight = low) {
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Button(onClick = onBrowser) { Text("Your videos") }
                            OutlinedButton(onClick = onAddress) { Text("An address") }
                        }
                    }
                    // How near one is, and the way back.
                    controls && look?.movable == true -> FilledTonalButton(
                        onClick = {
                            touched++
                            store.send { resetView() }
                        },
                        Modifier.align(Alignment.TopEnd).padding(12.dp),
                    ) { Text("${look.text}  ·  " + if (look.inside) "straight ahead" else "show all") }
                    music -> PaintedIcon(ViddyIcons.Note, Modifier.size(96.dp))
                }
                if (info && open && !small) {
                    // (Clear of a camera, also while the controls are away.)
                    val clear = if (controls) WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal) else above
                    InfoPanel(store, Modifier.align(Alignment.TopStart).windowInsetsPadding(clear)) { info = false }
                }
            }
            AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
                // (As far from both sides, also with a camera at one of them:
                // the middle of the controls is the middle of the screen.)
                val density = LocalDensity.current
                val direction = LocalLayoutDirection.current
                val side = with(density) { maxOf(beneath.getLeft(this, direction), beneath.getRight(this, direction)).toDp() }
                Column {
                    Timeline(store, now, dim, bar, side, onTouched = { touched++ }, onDragging = { dragging = it })
                    Column(bar.windowInsetsPadding(beneath.only(WindowInsetsSides.Bottom)).padding(horizontal = side)) {
                        Jobs(store, jobs, onShare)
                        Controls(
                            store, now, full, canTurn, dim,
                            threeD = look?.on == true,
                            title = open && !low,
                            oneRow = oneRow,
                            onTouched = { touched++ },
                            onSheet = { sheet = it },
                            onTurn = onTurn,
                        )
                    }
                }
            }
        }
        if (now?.buffering == true) CircularProgressIndicator(color = LocalLook.current.paintB)
    }

    if (!small) when (sheet) {
        Sheet.Subtitles -> SubtitlesSheet(store, now, onFile = onSubtitleFile, onClose = { sheet = null })
        Sheet.Enhance -> EnhanceSheet(store, now, effects, onClose = { sheet = null })
        Sheet.Motion -> MotionSheet(store, onClose = { sheet = null })
        Sheet.Shaders -> ShadersSheet(
            store, shaders,
            onChooseShaders = onChooseShaders, onChoosePresets = onChoosePresets,
            onClose = { sheet = null },
        )
        Sheet.ThreeD -> ThreeDSheet(store, onClose = { sheet = null })
        Sheet.Speed -> SpeedSheet(store, now, onClose = { sheet = null })
        Sheet.More -> MoreSheet(
            store, now,
            onExport = {
                sheet = null
                onExport()
            },
            onInfo = {
                info = !info
                sheet = null
            },
            onPicture = {
                sheet = null
                scope.launch {
                    val what = store.ask { pictureToSave() }
                    val from = surface
                    if (what != null && from != null) Pictures.save(from, what, store::toast)
                }
            },
            onClose = { sheet = null },
        )
        null -> {}
    }
}

/**
 * Two fingers go nearer to the picture, or further away, wherever they are;
 * once nearer (or inside a VR video) one finger moves it about.
 */
private suspend fun PointerInputScope.lookAround(store: Store, watching: () -> Boolean, movable: () -> Boolean) = awaitEachGesture {
    awaitFirstDown()
    var moving = false
    var way = Offset.Zero
    do {
        val e = awaitPointerEvent()
        // (The timeline or a panel has it.)
        if (!watching() || e.changes.any { it.isConsumed }) break
        val fingers = e.changes.count { it.pressed && it.previousPressed }
        val (w, h) = size.width.toDouble() to size.height.toDouble()
        var by = e.calculatePan()
        if (fingers >= 2) {
            moving = true
            val nearer = e.calculateZoom().toDouble()
            val at = e.calculateCentroid(useCurrent = false)
            // (In one: drawn in between, the picture would tremble.)
            store.send { pinchView(nearer, at.x - w / 2, at.y - h / 2, by.x.toDouble(), by.y.toDouble(), w, h) }
        } else if (fingers == 1 && (moving || movable())) {
            way += by
            if (!moving && way.getDistance() > viewConfiguration.touchSlop) {
                moving = true
                // (From where it began to count: no jump.)
                by = way * (1 - viewConfiguration.touchSlop / way.getDistance())
            }
            if (moving) store.send { dragView(by.x.toDouble(), by.y.toDouble(), w, h) }
        }
        // (So it is no tap, and pulls no panel.)
        if (moving) e.changes.forEach { it.consume() }
    } while (e.changes.any { it.pressed })
}

/** Where mpv draws. */
@Composable
private fun VideoSurface(store: Store, onMade: (SurfaceView) -> Unit) {
    AndroidView(
        factory = { context ->
            SurfaceView(context).apply {
                onMade(this)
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
private fun TitleLines(now: NowState?, dim: Color) {
    Text(
        now?.title.orEmpty(),
        Modifier.basicMarquee(initialDelayMillis = 2500),
        style = MaterialTheme.typography.titleMedium,
        maxLines = 1,
    )
    Text(
        now?.info.orEmpty(),
        style = MaterialTheme.typography.bodySmall,
        color = dim,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
    if (!now?.workedOut.isNullOrEmpty()) {
        Text(
            now?.workedOut.orEmpty(),
            style = MaterialTheme.typography.bodySmall,
            color = LocalLook.current.accent,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * Kept free above the buttons at the top, also while the system's bars are
 * hidden: the same for the player and the panels over it, so that a panel's
 * button lies where the one that opened it does.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun topInsets(full: Boolean): WindowInsets =
    if (full) WindowInsets.displayCutout else WindowInsets.statusBarsIgnoringVisibility.union(WindowInsets.displayCutout)

@Composable
private fun Controls(
    store: Store,
    now: NowState?,
    full: Boolean,
    canTurn: Boolean,
    /** Of the quieter buttons and texts. */
    dim: Color,
    /** Watched as 3D. */
    threeD: Boolean,
    /** What plays is named here (else above). */
    title: Boolean,
    /** Wide enough for every button beside the others. */
    oneRow: Boolean,
    onTouched: () -> Unit,
    onSheet: (Sheet) -> Unit,
    onTurn: () -> Unit,
) {
    val open = now != null && now.state != PlayState.CLOSED
    fun act(f: io.github.singularity098.viddy.core.Engine.() -> Unit) {
        onTouched()
        store.send(f)
    }
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 8.dp)) {
        if (title) {
            TitleLines(now, dim)
            Spacer(Modifier.height(8.dp))
        }

        val transport = @Composable { modifier: Modifier ->
            Row(
                modifier,
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Small(ViddyIcons.Previous, "The video before", open) { act { previous() } }
                Small(ViddyIcons.FramePrev, "One frame back", open) { act { stepFrame(true) } }
                PaintedCircle(
                    if (oneRow) PLAY_LOW else 64.dp,
                    onClick = { act { playPause() } },
                    onClickLabel = if (now?.state == PlayState.PLAYING) "Pause" else "Play",
                ) {
                    Crossfade(now?.state == PlayState.PLAYING, label = "play") { on ->
                        Icon(if (on) ViddyIcons.Pause else ViddyIcons.Play, null, Modifier.size(28.dp), tint = Color.Black)
                    }
                }
                Small(ViddyIcons.FrameNext, "One frame on", open) { act { stepFrame(false) } }
                Small(ViddyIcons.Next, "The next video", open) { act { next() } }
            }
        }
        // What is chosen for the video, and what makes it better: under the
        // transport, or to its left and right.
        val enhance by store.enhance.collectAsStateWithLifecycle()
        val choices = @Composable { size: Dp ->
            Tool(ViddyIcons.SubsSound, "Subtitles & sound", (now?.subtitle ?: -1) >= 0, dim, size) { onSheet(Sheet.Subtitles) }
            Tool(ViddyIcons.Glasses, "3D & VR", threeD, dim, size) { onSheet(Sheet.ThreeD) }
            Tool(ViddyIcons.Speed, "Speed & pitch", now != null && (now.speed != 1.0 || now.pitch != 0), dim, size) { onSheet(Sheet.Speed) }
            RepeatTool(now, dim, size, onTouched, onPress = { act { pressRepeat() } }) { i -> act { pickRepeat(i.toUInt()) } }
        }
        val better = @Composable { size: Dp ->
            val motion = enhance?.motionOn == true
            Tool(ViddyIcons.Motion, "Motion interpolation", motion, dim, size, isSwitch = true) { onSheet(Sheet.Motion) }
            val shaders = enhance?.shadersOn == true
            Tool(ViddyIcons.Upscale, "Shaders & upscaling", shaders, dim, size, isSwitch = true) { onSheet(Sheet.Shaders) }
            Tool(ViddyIcons.Adjust, "Effects", enhance?.effectsOn == true, dim, size) { onSheet(Sheet.Enhance) }
            if (canTurn) {
                Tool(ViddyIcons.Rotate, "Turn the screen", false, dim, size, onClick = onTurn)
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            // (Four tools at most to a side; on a small phone they move
            // closer together, and below the transport if that won't do.)
            val beside = (maxWidth - SMALL * 4 - PLAY_LOW) / 8
            if (oneRow && beside >= 36.dp) {
                val size = beside.coerceAtMost(48.dp)
                // Each side as wide as the other: play is in the middle.
                Row(Modifier.align(Alignment.CenterStart)) { choices(size) }
                transport(Modifier.align(Alignment.Center).width((maxWidth - size * 8).coerceAtMost(320.dp)))
                Row(Modifier.align(Alignment.CenterEnd)) { better(size) }
            } else {
                // (Eight tools in a row: smaller where the phone is narrow.)
                val each = (maxWidth / 8).coerceAtMost(48.dp)
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    val row = Modifier.widthIn(max = 400.dp).fillMaxWidth()
                    transport(row)
                    Row(row.padding(top = 6.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                        choices(each)
                        better(each)
                    }
                }
            }
        }
    }
}

@Composable
private fun Small(icon: ImageVector, label: String, enabled: Boolean, onClick: () -> Unit) {
    IconButton(onClick = onClick, Modifier.size(SMALL), enabled = enabled) { Icon(icon, label, Modifier.size(26.dp)) }
}

@Composable
private fun Tool(
    icon: ImageVector,
    label: String,
    on: Boolean,
    dim: Color,
    size: Dp,
    /** Screen readers say whether it is on. */
    isSwitch: Boolean = false,
    onClick: () -> Unit,
) {
    val look = LocalLook.current
    val state = if (on) "On" else "Off"
    IconButton(onClick = onClick, Modifier.size(size).semantics { if (isSwitch) stateDescription = state }) {
        Icon(icon, label, tint = if (on) look.accent else dim)
    }
}

/**
 * Both ways to repeat in one button: the whole video, or from A to B. Held
 * down, it has a menu to choose which.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun RepeatTool(now: NowState?, dim: Color, size: Dp, onTouched: () -> Unit, onPress: () -> Unit, onPick: (Int) -> Unit) {
    val look = LocalLook.current
    var menu by remember { mutableStateOf(false) }
    val part = now?.repeatPart == true
    val whole = now?.repeat == true
    val set = now?.a != null
    val both = now?.b != null
    // (The controls stay for as long as the menu is up.)
    if (menu) LaunchedEffect(Unit) {
        while (true) {
            onTouched()
            delay(1000)
        }
    }
    Box(
        Modifier
            .size(size)
            .clip(CircleShape)
            .combinedClickable(
                role = Role.Button,
                onLongClickLabel = "Choose what repeats",
                onLongClick = { menu = true },
                onClick = onPress,
            )
            .semantics {
                stateDescription = when {
                    both -> "From A to B"
                    set -> "A is set: set B"
                    part -> "From A to B: set A"
                    whole -> "The whole video"
                    else -> "Off"
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (part) ViddyIcons.Ab else ViddyIcons.Repeat, "Repeat",
            tint = if (whole || both) look.accent else if (set) look.paintB else dim,
        )
        // (A corner that tells of the menu.)
        Box(Modifier.align(Alignment.BottomEnd).padding(7.dp).size(4.dp).background(dim, CircleShape))
        DropdownMenu(menu, { menu = false }) {
            listOf("Repeat off" to (!whole && !part), "Repeat the video" to whole, "Repeat from A to B" to part).forEachIndexed { i, (name, on) ->
                DropdownMenuItem(
                    text = { Text(name) },
                    trailingIcon = if (on) { { Icon(ViddyIcons.Check, null) } } else null,
                    onClick = {
                        menu = false
                        onPick(i)
                    },
                )
            }
        }
    }
}

/**
 * The position, with A and B marked: a line along the top edge of the controls,
 * from one side of the screen to the other, the times below its ends. A finger
 * may also land a little above it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Timeline(
    store: Store,
    now: NowState?,
    dim: Color,
    /** What the controls are on. */
    bar: Modifier,
    /** Kept free at both sides, for a camera. */
    side: Dp,
    onTouched: () -> Unit,
    onDragging: (Boolean) -> Unit,
) {
    val look = LocalLook.current
    var dragging by remember { mutableStateOf<Float?>(null) }
    val length = now?.duration ?: 0.0
    val at = dragging ?: if (length > 0) (now!!.position / length).toFloat().coerceIn(0f, 1f) else 0f
    val marks = listOfNotNull(now?.a, now?.b).filter { length > 0 }.map { (it / length).toFloat() }
    val enabled = now?.seekable == true
    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    val gliding = glidingPosition(now)
    Box(Modifier.fillMaxWidth().height(TIMELINE), contentAlignment = Alignment.Center) {
        // (The controls begin at the line, half way down.)
        Box(Modifier.align(Alignment.BottomCenter).then(bar).fillMaxWidth().height(TIMELINE / 2))
        Row(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = side + 16.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            val style = MaterialTheme.typography.labelMedium
            Text(dragging?.let { clock(it * length) } ?: now?.elapsed ?: "0:00", style = style, color = dim)
            Text(now?.total ?: "0:00", style = style, color = dim)
        }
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
            enabled = enabled,
            interactionSource = touches,
            // Drawn below instead: Material puts its thumb on whole pixels, and
            // lays the slider out anew each time it moves.
            thumb = { Spacer(Modifier.size(THUMB_WIDTH, 44.dp)) },
            track = { Spacer(Modifier.fillMaxWidth().height(16.dp)) },
            modifier = Modifier
                .fillMaxWidth()
                // (A drag from the very start or end is not the system's "back".)
                .systemGestureExclusion()
                .semantics { contentDescription = "Position" }
                .drawBehind {
                    // (Read here, a new place only draws this again.)
                    val along = dragging ?: if (length > 0) (gliding.value / length).toFloat().coerceIn(0f, 1f) else 0f
                    // (The slider counts from half its thumb to half its thumb.)
                    val inset = THUMB_WIDTH.toPx() / 2
                    fun place(f: Float) = inset + f * (size.width - 2 * inset)
                    val x = place(along)
                    val high = 6.dp.toPx()
                    val top = (size.height - high) / 2
                    drawRect(Color.White.copy(alpha = if (enabled) 0.18f else 0.06f), Offset(0f, top), Size(size.width, high))
                    drawRect(if (enabled) look.paintB else Color.White.copy(alpha = 0.2f), Offset(0f, top), Size(x, high))
                    marks.forEach { m ->
                        val half = 9.dp.toPx()
                        drawLine(look.accent, Offset(place(m), size.height / 2 - half), Offset(place(m), size.height / 2 + half), 3.dp.toPx())
                    }
                    if (enabled) {
                        // (At the edges of the screen all of it stays in view.)
                        val r = (if (pressed || dragging != null) 10.dp else 7.dp).toPx()
                        drawCircle(look.accent, r, Offset(x.coerceIn(r, maxOf(r, size.width - r)), size.height / 2))
                    }
                },
        )
    }
}

/**
 * The position in seconds at every frame of the display. The engine tells it
 * ten times a second; in between it runs on as fast as the video plays.
 */
@Composable
private fun glidingPosition(now: NowState?): State<Double> {
    val glide = remember { Glide(now?.position ?: 0.0) }
    val shown = remember { mutableDoubleStateOf(glide.at) }
    val latest by rememberUpdatedState(now)
    val moving = now?.state == PlayState.PLAYING && !now.buffering
    // At rest it wakes only to go to a new place.
    LaunchedEffect(moving, if (moving) null else now?.position) {
        glide.wake()
        do {
            withFrameNanos { t ->
                val n = latest
                glide.frame(t, n?.position ?: 0.0, if (moving) n?.speed ?: 1.0 else 0.0)
                // In steps too small to see: a long video, which hardly
                // moves, isn't drawn anew for nothing.
                val step = (n?.duration ?: 0.0) / 20_000
                shown.doubleValue = if (step > 0) floor(glide.at / step) * step else glide.at
            }
        } while (moving || !glide.arrived)
    }
    return shown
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
