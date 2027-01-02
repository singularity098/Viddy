package io.github.singularity098.viddy.ui

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.PlayState
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** How the phone is held (Unknown while the system is not to turn the screen). */
enum class Pose { Unknown, Upright, Lying }

/** Which way round the screen is to be. */
enum class Screen { Free, Wide, Tall }

/** What the UI needs of the activity. */
interface Host {
    fun moveToBack()

    /** "video", "download", "export" (this one), "exports" (all from now on) or "shaders". */
    fun pickFolder(which: String)

    /** "subtitle" or "cookies". */
    fun pickFile(which: String)
    fun share(path: String)
    fun immersive(on: Boolean)
    fun keepScreenOn(on: Boolean)
    fun screen(to: Screen)

    /** Refreshes the screen in step with [fps] frames a second; 0: as fast as it can. */
    fun matchRate(fps: Double)
    val pose: Pose

    /** In the small window over other apps: only the picture shows. */
    val small: Boolean

    /** Counts up when the files become readable. */
    val storageChanged: Int

    /** The folder picked for the export, until the dialog takes it. */
    var exportFolder: String?

    /** The cookies.txt picked for the next address only, or "". */
    var cookies: String
}

/** The panels pulled out over the player. */
enum class Panel { Browser, Settings }

private fun Panel?.pullTarget(): Float = when (this) {
    Panel.Browser -> 1f
    Panel.Settings -> -1f
    null -> 0f
}

@Composable
fun ViddyRoot(store: Store, host: Host) {
    val settings by store.settings.collectAsStateWithLifecycle()
    ViddyTheme(lookNamed(settings?.theme)) {
        val now by store.now.collectAsStateWithLifecycle()
        val look by store.look.collectAsStateWithLifecycle()
        val jobs by store.jobs.collectAsStateWithLifecycle()
        val shared by store.shared.collectAsStateWithLifecycle()
        var panel by rememberSaveable { mutableStateOf<Panel?>(null) }
        // Which way round a wide video has the screen (Free: none asked for),
        // and whether the button is what asked.
        var turn by rememberSaveable { mutableStateOf(Screen.Free) }
        var pressed by rememberSaveable { mutableStateOf(false) }
        var address by rememberSaveable { mutableStateOf(false) }
        var export by rememberSaveable { mutableStateOf(false) }
        // A network share to add, or to sign in to.
        var share by remember { mutableStateOf<ShareRequest?>(null) }
        val scope = rememberCoroutineScope()
        val pull = remember { PanelPull(panel.pullTarget(), scope) }
        // Opened or closed by a button or Back: slid there.
        LaunchedEffect(panel) {
            val to = panel.pullTarget()
            if (pull.value != to) pull.settle(to)
        }
        val arrivals by store.arrivals.collectAsStateWithLifecycle()
        LaunchedEffect(arrivals) { if (arrivals > 0) panel = null }
        LaunchedEffect(shared) { if (shared != null) address = true }
        // Ctrl+F: the browser's search box takes it from there.
        LaunchedEffect(Find.wanted) { if (Find.wanted) panel = Panel.Browser }
        val open = now != null && now?.state != PlayState.CLOSED
        // A video wider than it is high. (While the next one loads, as the
        // one before it: the screen doesn't turn back and forth.)
        var wide by rememberSaveable { mutableStateOf(false) }
        LaunchedEffect(open, now?.hasVideo, now?.buffering, now?.aspect) {
            val n = now
            val aspect = n?.aspect ?: 0.0
            when {
                !open -> wide = false
                n?.hasVideo == true && aspect > 0 -> wide = aspect > 1.0
                n?.hasVideo == false && !n.buffering -> wide = false
            }
        }
        LaunchedEffect(open) {
            if (!open) {
                turn = Screen.Free
                pressed = false
            }
        }
        // Opened, a wide video turns the phone's screen on its side: once, so
        // that one can turn it back. (Not one opened to export it.)
        LaunchedEffect(now?.opened, now?.hasVideo, now?.aspect, host.small) {
            val n = now ?: return@LaunchedEffect
            if (host.small || !n.hasVideo || n.aspect <= 0 || n.opened == store.laidOut) return@LaunchedEffect
            store.laidOut = n.opened
            if (n.aspect > 1.0 && !export) {
                turn = Screen.Wide
                pressed = false
            }
        }
        // Laid on its side, the phone turns a wide video's screen with it; held
        // upright again, back. (Unless Android's own turning is switched off:
        // the pose isn't known then, and only the button does it.) Only as it is
        // turned: a button pressed with the phone upright counts until then.
        var held by remember { mutableStateOf(Pose.Unknown) }
        val small = host.small
        LaunchedEffect(host.pose, wide, small) {
            if (small) return@LaunchedEffect
            if (host.pose == Pose.Lying && wide) {
                turn = Screen.Wide
                if (held != Pose.Lying) pressed = false
            }
            if (host.pose == Pose.Upright && held == Pose.Lying) {
                turn = Screen.Free
                pressed = false
            }
            held = host.pose
        }
        val phone = LocalConfiguration.current.smallestScreenWidthDp < 600
        // (Unasked, a phone is held upright, a tablet any way round.)
        LaunchedEffect(wide, turn, phone, small) {
            if (small) return@LaunchedEffect
            host.screen(if (!wide) Screen.Free else if (turn == Screen.Free && phone) Screen.Tall else turn)
        }
        // How the screen is now: what is shown follows this, not what was asked.
        val sideways = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
        LaunchedEffect(open, now?.state, now?.hasVideo) {
            host.keepScreenOn(now?.state == PlayState.PLAYING && now?.hasVideo == true)
        }

        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                .background(ViddyBackground),
        ) {
            // A video on a screen on its side: none of the system's bars.
            val full = open && sideways && (now?.hasVideo == true || now?.buffering == true)
            var controls by remember { mutableStateOf(true) }
            // (The panels and the dialogs show the bars of the system; not the
            // panels over a screen on its side, where nothing is to move for them.)
            val bare = open && !address && !export && (full || panel == null && !controls)
            LaunchedEffect(bare) { host.immersive(bare) }
            // Watched with nothing over it, the screen goes as fast as the
            // video. (Not one that a finger moves about: that is to be smooth.)
            val still = bare && !small && !controls && panel == null && pull.value == 0f &&
                now?.hasVideo == true && !address && !export && share == null && look?.movable != true
            val rate = if (still && settings?.matchRate == true) now?.fps ?: 0.0 else 0.0
            LaunchedEffect(rate) {
                // (Lowered once the controls have faded; raised at once.)
                if (rate > 0) delay(600)
                host.matchRate(rate)
            }
            BackHandler(enabled = panel == null) {
                // Back undoes the button's turn; not one the phone is held in.
                if (pressed && turn == Screen.Wide && wide && host.pose != Pose.Lying) {
                    turn = Screen.Free
                    pressed = false
                } else {
                    host.moveToBack()
                }
            }

            // The panels come nearly across a phone, a strip of the player
            // left beside them to tap or drag them away by.
            // (Beside a camera they are that much wider.)
            val insets = topInsets(full)
            val beside = with(LocalDensity.current) {
                val direction = LocalLayoutDirection.current
                maxOf(insets.getLeft(this, direction), insets.getRight(this, direction)).toDp()
            }
            val panelWidth = minOf(maxWidth - 36.dp, 460.dp + beside)
            val widthPx = with(LocalDensity.current) { panelWidth.toPx() }
            fun letGo(velocity: Float) {
                val to = pull.target(velocity)
                val next = if (to > 0f) Panel.Browser else if (to < 0f) Panel.Settings else null
                if (next != panel) panel = next
                pull.settle(to, velocity, widthPx)
            }
            val dragOpen = { pull.value.let { if (it > 0.5f) 1f else if (it < -0.5f) -1f else 0f } }

            PlayerScreen(
                store, now, look, jobs, full, small,
                canTurn = wide && (phone || !sideways || turn == Screen.Wide),
                Modifier
                    .fillMaxSize()
                    .pullPanels(
                        pull, widthPx, { 0f }, { widthPx },
                        enabled = !small && (panel != null || look?.movable != true),
                        done = ::letGo,
                    ),
                onBrowser = { panel = Panel.Browser },
                onSettings = { panel = Panel.Settings },
                onAddress = { address = true },
                onExport = { export = true },
                onTurn = {
                    turn = if (sideways) Screen.Tall else Screen.Wide
                    pressed = true
                },
                onControls = { controls = it },
                onSubtitleFile = { host.pickFile("subtitle") },
                onChooseShaders = { host.pickFolder("shaders") },
                onChoosePresets = { host.pickFolder("presets") },
                onShare = host::share,
            )

            if (small) return@BoxWithConstraints
            val shown = pull.value
            if (abs(shown) > 0.001f) {
                // The player darkens as a panel comes over it; a tap or a
                // drag on what's left of it puts the panel away.
                Box(
                    Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = 0.5f * abs(shown)))
                        .pullPanels(pull, panel to widthPx, dragOpen, { widthPx }, done = ::letGo)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                        ) { panel = null },
                )
            }
            if (shown > 0.001f || panel == Panel.Browser) {
                SidePanel(
                    left = true, width = panelWidth,
                    offsetPx = -(1f - shown.coerceAtLeast(0f)) * widthPx,
                    drag = Modifier.pullPanels(pull, panel to widthPx, dragOpen, { widthPx }, done = ::letGo),
                ) {
                    BrowserScreen(
                        store, settings, now?.path, host.storageChanged, insets,
                        onClose = { panel = null },
                        onAddress = { address = true },
                        onExport = {
                            panel = null
                            export = true
                        },
                        onShare = host::share,
                        onNetworkShare = { share = it },
                    )
                }
            }
            if (shown < -0.001f || panel == Panel.Settings) {
                SidePanel(
                    left = false, width = panelWidth,
                    offsetPx = (1f + shown.coerceAtMost(0f)) * widthPx,
                    drag = Modifier.pullPanels(pull, panel to widthPx, dragOpen, { widthPx }, done = ::letGo),
                ) {
                    SettingsScreen(
                        store, settings, insets,
                        onClose = { panel = null },
                        onPickFolder = host::pickFolder,
                        onNetworkShare = { share = ShareRequest() },
                    )
                }
            }
        }

        if (address && !small) {
            AddressDialog(
                store, host, shared,
                onClose = {
                    address = false
                    store.shared.value = null
                    // For one address only, as the desktop's switch.
                    host.cookies = ""
                },
                onStarted = { panel = null },
            )
        }
        share?.takeIf { !small }?.let { r ->
            ShareDialog(
                r,
                onOpen = { address, user, password ->
                    store.openShare(address, user, password, add = r.address.isEmpty()).also {
                        if (it == null) panel = Panel.Browser
                    }
                },
                onClose = { share = null },
            )
        }
        if (export && !small) ExportDialog(store, host, onClose = { export = false })
    }
}

/** A panel at the left or right edge, `offsetPx` slid out of view (0
 * fully out), its inner corners rounded. */
@Composable
private fun BoxScope.SidePanel(
    left: Boolean,
    width: Dp,
    offsetPx: Float,
    drag: Modifier,
    content: @Composable () -> Unit,
) {
    val shape = if (left) {
        RoundedCornerShape(topEnd = 16.dp, bottomEnd = 16.dp)
    } else {
        RoundedCornerShape(topStart = 16.dp, bottomStart = 16.dp)
    }
    Box(
        Modifier
            .align(if (left) Alignment.CenterStart else Alignment.CenterEnd)
            .offset { IntOffset(offsetPx.roundToInt(), 0) }
            .width(width)
            .fillMaxHeight()
            .shadow(12.dp, shape)
            .clip(shape)
            .then(drag),
    ) { content() }
}
