package io.github.singularity098.viddy.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.EnhanceState
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.OptionRow
import io.github.singularity098.viddy.core.ShaderGroup
import kotlin.math.abs
import kotlinx.coroutines.launch

/**
 * A sheet from below, low enough to leave the picture in sight, which is
 * not darkened: what is set here is judged by eye.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LowSheet(
    onClose: () -> Unit,
    fixed: Boolean = false,
    /** What the system's back does first, if anything; says whether it did. */
    onBack: (() -> Boolean)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val height = LocalConfiguration.current.let { if (it.screenHeightDp > it.screenWidthDp) it.screenHeightDp * 0.55f else it.screenHeightDp * 0.8f }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = sheet,
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow.copy(alpha = 0.96f),
        scrimColor = Color.Transparent,
        properties = ModalBottomSheetProperties(shouldDismissOnBackPress = onBack == null),
    ) {
        if (onBack != null) BackHandler {
            if (!onBack()) scope.launch { sheet.hide() }.invokeOnCompletion { onClose() }
        }
        // (Fixed: as tall with little in it as with much.)
        val tall = if (fixed) Modifier.height(height.dp) else Modifier.heightIn(max = height.dp)
        Column(Modifier.fillMaxWidth().then(tall).navigationBarsPadding(), content = content)
    }
}

@Composable
private fun Title(text: String, onBack: (() -> Unit)? = null, trailing: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(start = if (onBack == null) 20.dp else 8.dp, end = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) IconButton(onClick = onBack) { Icon(ViddyIcons.ChevronLeft, "Back") }
        Text(text, Modifier.weight(1f).padding(vertical = 8.dp), style = MaterialTheme.typography.titleLarge)
        trailing()
    }
}

/** One of several, with a word on it. */
@Composable
fun Choice(label: String, detail: String, selected: Boolean, enabled: Boolean = true, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .graphicsLayer(alpha = if (enabled) 1f else 0.45f)
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = onClick, enabled = enabled)
        Column(Modifier.weight(1f).padding(end = 8.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (detail.isNotEmpty()) {
                Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** A filter that can be on beside others. */
@Composable
private fun LookLine(label: String, detail: String, on: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(on, role = Role.Checkbox) { onClick() }
            .padding(horizontal = 12.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(on, onCheckedChange = null, Modifier.padding(12.dp))
        Column(Modifier.weight(1f).padding(end = 8.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** A kind of shaders: a mark that something in it is at work, its name, what is on, and the way in. */
@Composable
private fun GroupLine(g: ShaderGroup, onClick: () -> Unit) {
    val look = LocalLook.current
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { stateDescription = if (g.on) "On" else "Off" }
            .heightIn(min = 52.dp)
            .padding(horizontal = 20.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(22.dp).then(if (g.on) Modifier.background(look.accent, CircleShape) else Modifier.border(1.5.dp, dim, CircleShape)),
            contentAlignment = Alignment.Center,
        ) { if (g.on) Icon(ViddyIcons.Check, null, Modifier.size(16.dp), tint = Color.Black) }
        Text(g.label, style = MaterialTheme.typography.bodyLarge, maxLines = 1)
        Text(
            g.detail, Modifier.weight(1f), textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall, color = if (g.on) look.accent else dim,
        )
        Icon(ViddyIcons.ChevronRight, null, Modifier.size(20.dp), tint = dim)
    }
}

// --------------------------------------------------------------- subtitles

/** Every subtitle found (in the file, beside it, online), and the sound tracks. */
@Composable
fun SubtitlesSheet(store: Store, now: NowState?, onFile: () -> Unit, onClose: () -> Unit) {
    var subtitles by remember { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(now?.title, now?.subtitle, now?.buffering) { subtitles = store.ask { subtitles() }.orEmpty() }
    LowSheet(onClose) {
        Title("Subtitles & Sound") { TextButton(onClick = onFile) { Text("From a file…") } }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Choice("Off", "", now?.subtitle == -1) { store.send { pickSubtitle(-1) } }
            subtitles.forEachIndexed { i, s -> Choice(s, "", now?.subtitle == i) { store.send { pickSubtitle(i) } } }
            if ((now?.subtitle ?: -1) >= 0) {
                StepLine("Size", now!!.subSize) { d -> store.send { stepSubSize(d) } }
                StepLine("Delay", now.subDelay) { d -> store.send { stepSubDelay(d) } }
            }
            SectionTitle("Sound")
            val sounds = now?.sounds.orEmpty()
            if (sounds.isEmpty()) Note("This video has no sound.")
            sounds.forEachIndexed { i, s -> Choice(s, "", now?.sound == i) { store.send { pickSound(i.toUInt()) } } }
            if (sounds.isNotEmpty()) StepLine("Delay", now!!.soundDelay) { d -> store.send { stepSoundDelay(d) } }
        }
    }
}

@Composable
private fun StepLine(label: String, value: String, onStep: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Stepper(value, onStep, label)
    }
}

@Composable
fun Note(text: String, side: Dp = 20.dp) {
    Text(
        text,
        Modifier.padding(horizontal = side, vertical = 6.dp),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

// ------------------------------------------------------- RetroArch's presets

/** Their folders, gone through or searched. */
@Composable
private fun Presets(store: Store, e: EnhanceState, onChoose: () -> Unit) {
    if (e.presetFolderSet) {
        // (Its own, so that typing does not wait for the engine.)
        var words by rememberSaveable { mutableStateOf(e.presetsSearch) }
        OutlinedTextField(
            words,
            { v ->
                words = v
                store.send { searchPresets(v) }
            },
            Modifier.fillMaxWidth().padding(horizontal = 20.dp),
            placeholder = { Text("Search all of them") },
            singleLine = true,
            trailingIcon = {
                if (words.isNotEmpty()) TextButton(onClick = {
                    words = ""
                    store.send { searchPresets("") }
                }) { Text("✕") }
            },
        )
    }
    if (e.presetsAt.isNotEmpty() && e.presetsSearch.isEmpty()) {
        PresetLine("‹  ${e.presetsAt}", "", false) { store.send { presetsUp() } }
    }
    e.presets.forEachIndexed { i, p ->
        PresetLine(p.name, if (p.folder) "›" else if (p.on) "✓" else "", p.on) { store.send { pickPreset(i.toUInt()) } }
    }
    if (e.presetNote.isNotEmpty()) Note(e.presetNote)
    OutlinedButton(onClick = onChoose, Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) {
        Text(if (e.presetFolderSet) "Change folder…" else "Choose folder…")
    }
}

@Composable
private fun PresetLine(name: String, mark: String, on: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .heightIn(min = 48.dp)
            .semantics { if (on) stateDescription = "On" }
            .padding(horizontal = 20.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, Modifier.weight(1f))
        Text(mark, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

// ------------------------------------------------------------ enhancements

/** Which tab of the effects is open, and how far down: kept while they are away. */
class EffectsPlace(tab: Int = 0, var at: Int = 0) {
    var tab by mutableStateOf(tab)

    companion object {
        val Saver = listSaver<EffectsPlace, Int>(
            save = { listOf(it.tab, it.at) },
            restore = { EffectsPlace(it[0], it[1]) },
        )
    }
}

/** Which kind of shaders is gone into (0: their list), and how far down: kept while they are away. */
class ShadersPlace(page: Int = 0, var at: Int = 0) {
    var page by mutableIntStateOf(page)

    companion object {
        val Saver = listSaver<ShadersPlace, Int>(
            save = { listOf(it.page, it.at) },
            restore = { ShadersPlace(it[0], it[1]) },
        )
    }
}

/** How the picture is made better: the models at the top, then the sliders. */
@Composable
fun EnhanceSheet(
    store: Store,
    now: NowState?,
    place: EffectsPlace,
    onClose: () -> Unit,
) {
    val state by store.enhance.collectAsStateWithLifecycle()
    val e = state ?: return
    val tab = place.tab
    LowSheet(onClose, fixed = true) {
        Title("Effects") {
            Switch(
                e.enabled, { v -> store.send { setEnhanced(v) } },
                Modifier.semantics { contentDescription = "All enhancements" },
            )
        }
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 20.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            EffectTabs.forEachIndexed { i, name ->
                FilterChip(
                    tab == i,
                    {
                        if (tab != i) place.at = 0
                        place.tab = i
                    },
                    { Text(name) },
                )
            }
        }
        // (Each tab starts at its own top, but is found again where it was left.)
        val scroll = remember(tab) { ScrollState(place.at) }
        LaunchedEffect(scroll) { snapshotFlow { scroll.value }.collect { place.at = it } }
        Column(
            Modifier
                .weight(1f)
                .scrollbar(scroll, MaterialTheme.colorScheme.onSurfaceVariant)
                .verticalScroll(scroll)
                .graphicsLayer(alpha = if (e.enabled) 1f else 0.5f)
                .padding(vertical = 8.dp),
        ) {
            OutlinedButton(
                onClick = { store.send { resetEffects() } },
                Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
            ) { Text("Reset the effects") }
            val sliders = @Composable {
                e.sliders.forEachIndexed { i, s ->
                    // (With auto crop it is not the sliders that cut.)
                    if (s.tab.toInt() == tab && !s.band && !(tab == SHAPE && e.autoCrop)) {
                        SliderLine(store, i, s)
                    }
                }
                if (e.sliders.any { it.band && it.tab.toInt() == tab }) Equalizer(store, e)
            }
            when (tab) {
                REPAIR -> {
                    sliders()
                    if (now?.hasVideo == true) {
                        SectionTitle("Deinterlacing")
                        Note("Takes the combs out of moving things in older TV and DVD video. Auto does so where the video says it needs it.")
                        Chips(Deinterlacing, now.deinterlace.toInt()) { i -> store.send { setDeinterlace(i.toUInt()) } }
                    }
                    SwitchLine("Inverse telecine", "Gives film shown at 30 frames a second its 24 back", e.ivtc) { v -> store.send { setIvtc(v) } }
                }
                SHAPE -> {
                    sliders()
                    if (now?.hasVideo == true) {
                        SwitchLine("Fill the screen", "No bars: the edges of the picture are cut off", now.filled) { v ->
                            store.send { setFilled(v) }
                        }
                    }
                    SectionTitle("Rotate")
                    Chips(listOf("0°", "90°", "180°", "270°"), e.rotation.toInt()) { i -> store.send { setRotation(i.toUInt()) } }
                    SectionTitle("Flip")
                    Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(e.flipH, { store.send { setFlip(!e.flipH, e.flipV) } }, { Text("Left–right") })
                        FilterChip(e.flipV, { store.send { setFlip(e.flipH, !e.flipV) } }, { Text("Top–bottom") })
                    }
                    DropdownLine("Aspect ratio", e.aspects, e.aspect.toInt()) { i -> store.send { setAspect(i.toUInt()) } }
                    SwitchLine("Auto crop", if (e.autoCrop) e.cropNote else "Finds black bars and cuts them off", e.autoCrop) { v ->
                        store.send { setAutoCrop(v) }
                    }
                }
                HDR -> {
                    SwitchLine("Scene by scene", "Measures how bright each scene is, where the phone can", e.peakDetect) { v ->
                        store.send { setPeakDetect(v) }
                    }
                    sliders()
                    DropdownLine(
                        "Tone mapping", e.toneCurves.map { it.label }, e.toneCurve.toInt(),
                        notes = e.toneCurves.map { it.detail },
                    ) { i -> store.send { setToneCurve(i.toUInt()) } }
                    e.toneCurves.getOrNull(e.toneCurve.toInt())?.let { Note(it.detail) }
                    Note(e.hdrNote)
                }
                else -> sliders()
            }
        }
    }
}

@Composable
private fun Chips(names: List<String>, selected: Int, onPick: (Int) -> Unit) {
    Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        names.forEachIndexed { i, name -> FilterChip(selected == i, { onPick(i) }, { Text(name) }) }
    }
}

@Composable
private fun SliderLine(store: Store, i: Int, s: io.github.singularity098.viddy.core.Slider) {
    val look = LocalLook.current
    val changed = abs(s.value - s.rest) > 0.001f
    // The finger's place, until the engine has caught up.
    var moving by remember { mutableStateOf<Float?>(null) }
    Column(Modifier.padding(horizontal = 20.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(s.label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
            Text(s.text, color = if (changed) look.accent else MaterialTheme.colorScheme.onSurfaceVariant)
            IconButton(onClick = { store.send { resetSlider(i.toUInt()) } }, enabled = changed) {
                Icon(ViddyIcons.Refresh, "Reset ${s.label}", Modifier.graphicsLayer(alpha = if (changed) 1f else 0.25f, scaleX = 0.75f, scaleY = 0.75f))
            }
        }
        Slider(
            value = moving ?: s.value,
            onValueChange = { v ->
                moving = v
                store.send { setSlider(i.toUInt(), v) }
            },
            onValueChangeFinished = { moving = null },
            colors = SliderDefaults.colors(
                thumbColor = look.accent, activeTrackColor = look.paintB, inactiveTrackColor = Color.White.copy(alpha = 0.1f),
            ),
            modifier = Modifier.semantics { contentDescription = s.label },
        )
    }
}

/** The equalizer: its switch, and its bands side by side, low to high. */
@Composable
private fun Equalizer(store: Store, e: io.github.singularity098.viddy.core.EnhanceState) {
    Row(Modifier.fillMaxWidth().padding(end = 20.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) { SectionTitle("Equalizer") }
        TextButton(onClick = { store.send { flattenEq() } }, Modifier.semantics { contentDescription = "Flatten the equalizer" }) { Text("Flat") }
        Switch(e.eqOn, { v -> store.send { setEqOn(v) } }, Modifier.semantics { contentDescription = "Equalizer" })
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp).graphicsLayer(alpha = if (e.eqOn) 1f else 0.45f)) {
        e.sliders.forEachIndexed { i, s ->
            if (s.band) EqBar(store, i, s, Modifier.weight(1f))
        }
    }
    Note("Double tap a bar to set it back to 0.")
}

/** One band: the value, a bar from its rest up or down, and the frequency. */
@Composable
private fun EqBar(store: Store, i: Int, s: io.github.singularity098.viddy.core.Slider, modifier: Modifier) {
    val look = LocalLook.current
    val changed = abs(s.value - s.rest) > 0.001f
    // The finger's place, until the engine has caught up.
    var moving by remember { mutableStateOf<Float?>(null) }
    val rest by rememberUpdatedState(s.rest)
    val words = MaterialTheme.typography.labelSmall
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    val thumb = look.accent
    val paint = look.paintB
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        // (The "dB" does not fit: every bar has it.)
        Text(s.text.removeSuffix(" dB"), style = words, color = if (changed) look.accent else dim, maxLines = 1)
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(140.dp)
                .padding(vertical = 8.dp)
                .semantics {
                    contentDescription = s.label
                    stateDescription = s.text
                    progressBarRangeInfo = ProgressBarRangeInfo(s.value, 0f..1f, 23)
                    setProgress { v ->
                        store.send { setSlider(i.toUInt(), v) }
                        true
                    }
                }
                .pointerInput(i) {
                    fun at(y: Float) {
                        var v = (1f - y / size.height).coerceIn(0f, 1f)
                        if (abs(v - rest) < 0.03f) v = rest
                        moving = v
                        store.send { setSlider(i.toUInt(), v) }
                    }
                    detectVerticalDragGestures(
                        onDragStart = { at(it.y) },
                        onDragEnd = { moving = null },
                        onDragCancel = { moving = null },
                    ) { change, _ ->
                        change.consume()
                        at(change.position.y)
                    }
                }
                .pointerInput(i) {
                    detectTapGestures(
                        onDoubleTap = { store.send { resetSlider(i.toUInt()) } },
                        onTap = {
                            val v = (1f - it.y / size.height).coerceIn(0f, 1f)
                            store.send { setSlider(i.toUInt(), v) }
                        },
                    )
                },
        ) {
            val v = moving ?: s.value
            val x = size.width / 2
            val y = { at: Float -> size.height * (1f - at) }
            val wide = 8.dp.toPx()
            drawLine(Color.White.copy(alpha = 0.1f), Offset(x, 0f), Offset(x, size.height), wide, StrokeCap.Round)
            if (abs(v - s.rest) > 0.001f) drawLine(paint, Offset(x, y(s.rest)), Offset(x, y(v)), wide)
            drawLine(thumb, Offset(x - 10.dp.toPx(), y(v)), Offset(x + 10.dp.toPx(), y(v)), 6.dp.toPx(), StrokeCap.Round)
        }
        Text(s.label.removeSuffix(" Hz").replace(" kHz", "k"), style = words, color = dim, maxLines = 1)
    }
}

/** The motion interpolation: its ways, and what goes with the one that is on. */
@Composable
fun MotionSheet(store: Store, onClose: () -> Unit) {
    val state by store.enhance.collectAsStateWithLifecycle()
    val e = state ?: return
    LowSheet(onClose) {
        Title("Motion Interpolation")
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            e.interpolations.forEachIndexed { i, m ->
                Choice(m.label, m.detail, e.interpolation.toInt() == i, m.enabled) { store.send { pickInterpolation(i.toUInt()) } }
            }
            if (e.interpolation.toInt() > 0) {
                SectionTitle("Frames for each one")
                Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf(2u, 3u, 4u).forEach { n ->
                        FilterChip(e.factor == n, { store.send { setFactor(n) } }, { Text("$n×") })
                    }
                }
                DropdownLine("Worked out at", e.heights, e.height.toInt()) { i -> store.send { setHeight(i.toUInt()) } }
            }
            if (e.motionStatus.isNotEmpty()) Note(e.motionStatus)
            if (e.motionOn) Note(HARD_WORK)
        }
    }
}

/** The upscaling and the shaders by kind, in the order they are applied in; each kind has a page of its own. */
@Composable
fun ShadersSheet(
    store: Store,
    place: ShadersPlace,
    onChooseShaders: () -> Unit,
    onChoosePresets: () -> Unit,
    onClose: () -> Unit,
) {
    val state by store.enhance.collectAsStateWithLifecycle()
    val e = state ?: return
    val page = place.page
    val back = {
        val inside = place.page > 0
        place.page = 0
        inside
    }
    LowSheet(onClose, fixed = true, onBack = back) {
        Title(
            e.shaderGroups.getOrNull(page - 1)?.label ?: "Shaders & Upscaling",
            onBack = if (page > 0) { { back() } } else null,
        ) {
            Switch(
                e.enabled, { v -> store.send { setEnhanced(v) } },
                Modifier.semantics { contentDescription = "All enhancements" },
            )
        }
        AnimatedContent(
            page,
            Modifier.weight(1f).graphicsLayer(alpha = if (e.enabled) 1f else 0.5f),
            transitionSpec = {
                val way = if (targetState > initialState) 1 else -1
                slideInHorizontally { it * way } togetherWith slideOutHorizontally { -it * way }
            },
            label = "shaders",
        ) { p ->
            if (p == 0) {
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 8.dp)) {
                    e.shaderGroups.forEachIndexed { i, g ->
                        GroupLine(g) {
                            place.at = 0
                            place.page = i + 1
                        }
                    }
                    OutlinedButton(
                        onClick = { store.send { shadersOff() } },
                        Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                        enabled = e.shaderGroups.any { it.detail.isNotEmpty() },
                    ) { Text("Turn all off") }
                    Note("Shaders are for watching: exports on the phone are made without them.")
                }
                return@AnimatedContent
            }
            val scroll = remember { ScrollState(place.at) }
            // (Not while it slides away: the next page has its own place.)
            LaunchedEffect(scroll) { snapshotFlow { scroll.value }.collect { if (place.page == p) place.at = it } }
            Column(
                Modifier
                    .fillMaxSize()
                    .scrollbar(scroll, MaterialTheme.colorScheme.onSurfaceVariant)
                    .verticalScroll(scroll)
                    .padding(vertical = 8.dp),
            ) {
                when (p) {
                    AI -> AiUpscaling(store, e)
                    MPV -> MpvShaders(store, e, onChooseShaders)
                    FILTERS -> Filters(store, e)
                    // (Listed as on the desktop, to say why it is not here.)
                    VAPOURSYNTH -> Note(e.scriptNote)
                    else -> {
                        LaunchedEffect(Unit) { store.send { rescanShaders() } }
                        Lines(store, e)
                        Presets(store, e, onChoosePresets)
                    }
                }
            }
        }
    }
}

@Composable
private fun AiUpscaling(store: Store, e: EnhanceState) {
    e.upscalers.forEachIndexed { i, m ->
        val picked = e.upscaler.toInt() == i
        Choice(m.label, m.detail, picked, m.enabled) { store.send { pickUpscaler(i.toUInt()) } }
        // (Versions of the same one are chosen below it, once it is picked.)
        if (picked && m.versions.size > 1) {
            Row(Modifier.padding(start = 60.dp, end = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                m.versions.forEachIndexed { v, name ->
                    FilterChip(
                        v == e.upscalerVersion.toInt(), { store.send { pickUpscalerVersion(v.toUInt()) } },
                        { Text(name) }, enabled = m.enabled,
                    )
                }
            }
        }
    }
    if (e.upscaleStatus.isNotEmpty()) Note(e.upscaleStatus)
    if (e.upscaleOn) Note(HARD_WORK)
}

@Composable
private fun MpvShaders(store: Store, e: EnhanceState, onChoose: () -> Unit) {
    // (The folder may have changed since.)
    LaunchedEffect(Unit) { store.send { rescanShaders() } }
    e.shaders.forEachIndexed { j, s ->
        SwitchLine(
            if (s.order > 0u) "${s.order}. ${s.name}" else s.name,
            if (s.enabled) "" else "Needs compute shaders, which can't draw on phones",
            s.order > 0u,
        ) { if (s.enabled) store.send { toggleShader(j.toUInt()) } }
    }
    if (e.shaderNote.isNotEmpty()) Note(e.shaderNote)
    OutlinedButton(onClick = onChoose, Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) {
        Text(if (e.shaderFolderSet) "Change folder…" else "Choose folder…")
    }
}

@Composable
private fun Filters(store: Store, e: EnhanceState) {
    e.looks.forEachIndexed { i, l ->
        LookLine(l.label, l.detail, e.looksOn.getOrElse(i) { false }) { store.send { pickLook(i.toUInt()) } }
    }
    if (e.looksOn.getOrElse(CRT) { false }) {
        SwitchLine("Curved screen", "The glass of an old tube", e.curved) { v -> store.send { setCurved(v) } }
    }
    if (e.lined) Lines(store, e)
}

/** The lines the filters, or a preset, draw the picture in. */
@Composable
private fun Lines(store: Store, e: EnhanceState) {
    SectionTitle("Lines")
    Chips(e.lineCounts.map { "$it" }, e.lineCounts.indexOf(e.lookLines)) { n -> store.send { setLookLines(e.lineCounts[n]) } }
}

private const val HARD_WORK = "This works the phone hard: it gets warm, and the battery empties faster."

private val EffectTabs = listOf("Picture", "Repair", "Shape", "HDR", "Sound")
private const val REPAIR = 1
private const val SHAPE = 2
private const val HDR = 3

/** The kinds of shaders, by their place in the list; RetroArch's are the rest. */
private const val AI = 1
private const val MPV = 2
private const val FILTERS = 3
private const val VAPOURSYNTH = 5

/** Among the filters. */
private const val CRT = 2

// --------------------------------------------------------------- 3D and VR

/** A 3D or VR video on this flat screen: how it is made, and which eye's picture shows. */
@Composable
fun ThreeDSheet(store: Store, onClose: () -> Unit) {
    val state by store.look.collectAsStateWithLifecycle()
    val l = state ?: return
    LowSheet(onClose) {
        Title("3D & VR") {
            Switch(
                l.on, { v -> store.send { setThreeD(v) } },
                Modifier.semantics { contentDescription = "Watch 3D on this flat screen" },
            )
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Note(
                if (l.on && l.inside) "Drag the picture to look around in it. Two fingers go nearer."
                else "Shows a 3D or VR video as one sees it, on this flat screen."
            )
            DropdownLine("Video", l.kinds, l.kind.toInt()) { i -> store.send { pickKind(i.toUInt()) } }
            DropdownLine("The eyes", l.layouts, l.layout.toInt()) { i -> store.send { pickLayout(i.toUInt()) } }
            if (l.layout > 0u) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 20.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Picture", Modifier.width(84.dp))
                    l.pictures.forEachIndexed { i, name ->
                        FilterChip(l.second == (i == 1), { store.send { setSecondPicture(i == 1) } }, { Text(name) })
                    }
                }
                if (l.kind == 0u) Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Squeezed to half")
                        Text(
                            "If people look too thin or too wide",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(l.squeezed, { v -> store.send { setSqueezed(v) } }, Modifier.semantics { contentDescription = "Squeezed to half" })
                }
            }
            if (l.on) {
                StepLine(if (l.inside) "Angle seen" else "Zoom", l.text) { d ->
                    store.send { zoomView(if (d > 0) 1.15 else 1 / 1.15, 0.0, 0.0, 1.0, 1.0) }
                }
                OutlinedButton(onClick = { store.send { resetView() } }, Modifier.padding(horizontal = 20.dp)) {
                    Text(if (l.inside) "Straight ahead" else "Show all")
                }
            }
        }
    }
}

// --------------------------------------------------------- speed and pitch

private val Speeds = listOf(0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0)

@Composable
fun SpeedSheet(store: Store, now: NowState?, onClose: () -> Unit) {
    val speed = now?.speed ?: 1.0
    val pitch = now?.pitch ?: 0
    LowSheet(onClose) {
        Title("Speed & Pitch") {
            TextButton(
                onClick = { store.send { setSpeed(1.0); setPitch(0) } },
                enabled = speed != 1.0 || pitch != 0,
            ) { Text("Reset") }
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
            DropdownLine(
                "Speed",
                Speeds.map { s -> s.toString().removeSuffix(".0") + if (s == 1.0) "× (normal)" else "×" },
                Speeds.indexOf(speed),
                modifier = Modifier.padding(vertical = 4.dp),
                placeholder = now?.speedText ?: "1×",
            ) { i -> store.send { setSpeed(Speeds[i]) } }
            Note("The picture and the sound together; voices keep their pitch.", side = 0.dp)
            Row(Modifier.fillMaxWidth().padding(top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Pitch of the sound")
                    Text("In semitones", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Stepper(now?.pitchText ?: "0", { d -> store.send { setPitch((pitch + d).coerceIn(-12, 12)) } }, "Pitch")
            }
        }
    }
}

// ------------------------------------------------------------------- more

private val Deinterlacing = listOf("Auto", "On", "Off")

/** What is asked for now and then: about the video, and how it is shown. */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun MoreSheet(store: Store, now: NowState?, onInfo: () -> Unit, onPicture: () -> Unit, onExport: () -> Unit, onClose: () -> Unit) {
    val video = now?.hasVideo == true
    LowSheet(onClose) {
        Title("More")
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            androidx.compose.foundation.layout.FlowRow(
                Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(onClick = onInfo) { Text("Information") }
                OutlinedButton(onClick = onPicture, enabled = video) { Text("Save a picture") }
                OutlinedButton(onClick = onExport) { Text("Export…") }
            }
            if ((now?.subtitle ?: -1) >= 0) {
                SwitchLine("Subtitles", "Hidden, they stay chosen", !now!!.subtitlesHidden) { store.send { toggleSubtitles() } }
            }
            val chapters = now?.chapters.orEmpty()
            if (chapters.isNotEmpty()) {
                SectionTitle("Chapters")
                Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { store.send { stepChapter(-1) } }) { Text("Previous") }
                    OutlinedButton(onClick = { store.send { stepChapter(1) } }) { Text("Next") }
                }
                chapters.forEachIndexed { i, c -> Choice(c, "", now?.chapter == i) { store.send { goToChapter(i.toUInt()) } } }
            }
        }
    }
}

@Composable
private fun SwitchLine(label: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(label)
            if (detail.isNotEmpty()) Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(on, onChange, Modifier.semantics { contentDescription = label })
    }
}

// ----------------------------------------------------------------- shared

/** What it sets at the left, the choice at the right. */
@Composable
fun DropdownLine(
    label: String,
    items: List<String>,
    selected: Int,
    modifier: Modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
    enabled: Boolean = true,
    placeholder: String = "None",
    notes: List<String> = emptyList(),
    usable: List<Boolean> = emptyList(),
    onPick: (Int) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.width(92.dp))
        Box(Modifier.weight(1f)) {
            OutlinedButton(onClick = { open = true }, Modifier.fillMaxWidth(), enabled = enabled && items.isNotEmpty()) {
                Text(items.getOrNull(selected) ?: placeholder, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Icon(ViddyIcons.ChevronDown, null, Modifier.graphicsLayer(scaleX = 0.7f, scaleY = 0.7f))
            }
            DropdownMenu(open, { open = false }) {
                items.forEachIndexed { i, t ->
                    DropdownMenuItem(
                        text = {
                            Column(Modifier.padding(vertical = 4.dp)) {
                                Text(t)
                                notes.getOrNull(i)?.let {
                                    Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        },
                        enabled = usable.getOrElse(i) { true },
                        trailingIcon = if (i == selected) { { Icon(ViddyIcons.Check, null) } } else null,
                        onClick = {
                            open = false
                            onPick(i)
                        },
                    )
                }
            }
        }
    }
}
