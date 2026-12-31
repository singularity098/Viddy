package io.github.singularity098.viddy.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.EnhanceState
import io.github.singularity098.viddy.core.NowState
import io.github.singularity098.viddy.core.OptionRow
import kotlin.math.abs

/**
 * A sheet from below, low enough to leave the picture in sight, which is
 * not darkened: what is set here is judged by eye.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LowSheet(onClose: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val height = LocalConfiguration.current.let { if (it.screenHeightDp > it.screenWidthDp) it.screenHeightDp * 0.55f else it.screenHeightDp * 0.8f }
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow.copy(alpha = 0.96f),
        scrimColor = Color.Transparent,
    ) {
        Column(Modifier.fillMaxWidth().heightIn(max = height.dp).navigationBarsPadding(), content = content)
    }
}

@Composable
private fun Title(text: String, trailing: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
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

// --------------------------------------------------------------- subtitles

/** Every subtitle found (in the file, beside it, online), and the sound tracks. */
@Composable
fun SubtitlesSheet(store: Store, now: NowState?, onFile: () -> Unit, onClose: () -> Unit) {
    var subtitles by remember { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(now?.title, now?.subtitle, now?.buffering) { subtitles = store.ask { subtitles() }.orEmpty() }
    LowSheet(onClose) {
        Title("Subtitles") { TextButton(onClick = onFile) { Text("From a file…") } }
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

// ------------------------------------------------------------ enhancements

/** How the picture is made better: the models at the top, then the sliders. */
@Composable
fun EnhanceSheet(store: Store, onClose: () -> Unit) {
    val state by store.enhance.collectAsStateWithLifecycle()
    val e = state ?: return
    var cropOpen by rememberSaveable { mutableStateOf(false) }
    LowSheet(onClose) {
        Title("Enhancements") {
            Switch(
                e.enabled, { v -> store.send { setEnhanced(v) } },
                Modifier.semantics { contentDescription = "All enhancements" },
            )
        }
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .graphicsLayer(alpha = if (e.enabled) 1f else 0.5f)
                .padding(vertical = 8.dp),
        ) {
            Scaling(store, e)
            e.sliders.forEachIndexed { i, s -> if (!s.crop) SliderLine(store, i, s) }
            CropLine(e, cropOpen) { cropOpen = !cropOpen }
            if (cropOpen) {
                Column(Modifier.padding(start = 16.dp)) {
                    e.sliders.forEachIndexed { i, s -> if (s.crop) SliderLine(store, i, s) }
                }
            }
            OutlinedButton(
                onClick = { store.send { resetEffects() } },
                Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
                enabled = e.sliders.any { abs(it.value - it.rest) > 0.001f },
            ) { Text("Reset the effects") }
        }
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

/** The line that holds the crop's sliders: it opens and closes them. */
@Composable
private fun CropLine(e: EnhanceState, open: Boolean, onClick: () -> Unit) {
    val look = LocalLook.current
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = if (open) "Close" else "Open", onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Crop", Modifier.width(92.dp), style = MaterialTheme.typography.bodyLarge)
        Text(
            e.cropText,
            Modifier.weight(1f).padding(end = 12.dp),
            color = if (e.cropText != "Off") look.accent else MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.End,
        )
        Icon(ViddyIcons.ChevronDown, null, Modifier.graphicsLayer(rotationZ = if (open) 180f else 0f, scaleX = 0.7f, scaleY = 0.7f))
    }
}

/** The models, a line each; what goes with one shows while it is on. */
@Composable
private fun Scaling(store: Store, e: EnhanceState) {
    @Composable
    fun mode(label: String, all: List<OptionRow>, picked: Int, pick: (UInt) -> Unit) = DropdownLine(
        label, all.map { it.label }, picked,
        notes = all.map { it.detail },
        usable = all.map { it.enabled },
    ) { i -> pick(i.toUInt()) }
    mode("Motion", e.interpolations, e.interpolation.toInt()) { i -> store.send { pickInterpolation(i) } }
    if (e.interpolation.toInt() > 0) {
        Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf(2u, 3u, 4u).forEach { n ->
                FilterChip(e.factor == n, { store.send { setFactor(n) } }, { Text("$n×") })
            }
        }
        DropdownLine("Worked out at", e.heights, e.height.toInt()) { i -> store.send { setHeight(i.toUInt()) } }
    }
    mode("Upscaling", e.upscalers, e.upscaler.toInt()) { i -> store.send { pickUpscaler(i) } }
    if (e.status.isNotEmpty()) Note(e.status)
    if (e.interpolation.toInt() > 0 || e.upscaler.toInt() > 0) {
        Note("These work the phone hard: it gets warm, and the battery empties faster.")
    }
}

// --------------------------------------------------------------- 3D and VR

/** A 3D or VR video on this flat screen: how it is made, and which eye's picture shows. */
@Composable
fun ThreeDSheet(store: Store, onClose: () -> Unit) {
    val state by store.look.collectAsStateWithLifecycle()
    val l = state ?: return
    LowSheet(onClose) {
        Title("3D and VR") {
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

private val Speeds = listOf(0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0)

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun SpeedSheet(store: Store, now: NowState?, onClose: () -> Unit) {
    val speed = now?.speed ?: 1.0
    val pitch = now?.pitch ?: 0
    LowSheet(onClose) {
        Title("Speed and pitch") {
            TextButton(
                onClick = { store.send { setSpeed(1.0); setPitch(0) } },
                enabled = speed != 1.0 || pitch != 0,
            ) { Text("Reset") }
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
            Text("Speed: ${now?.speedText ?: "1×"}")
            Note("The picture and the sound together; voices keep their pitch.", side = 0.dp)
            androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Speeds.forEach { s ->
                    FilterChip(s == speed, { store.send { setSpeed(s) } }, { Text(s.toString().removeSuffix(".0") + "×") })
                }
            }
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
@Composable
fun MoreSheet(store: Store, now: NowState?, onInfo: () -> Unit, onPicture: () -> Unit, onClose: () -> Unit) {
    val video = now?.hasVideo == true
    LowSheet(onClose) {
        Title("More")
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Row(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = onInfo) { Text("Information") }
                OutlinedButton(onClick = onPicture, enabled = video) { Text("Save a picture") }
            }
            if (video) {
                SectionTitle("Deinterlacing")
                Note("Takes the combs out of moving things in older TV and DVD video. Auto does so where the video says it needs it.")
                Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Deinterlacing.forEachIndexed { i, name ->
                        FilterChip(now.deinterlace.toInt() == i, { store.send { setDeinterlace(i.toUInt()) } }, { Text(name) })
                    }
                }
                SectionTitle("Shown")
                SwitchLine("Fill the screen", "No bars: the edges of the picture are cut off", now.filled) { v -> store.send { setFilled(v) } }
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
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
