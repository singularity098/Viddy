// Generated from crates/viddy/ui/icons.slint: Viddy's own icons (line
// drawings on a 24 x 24 grid), the same on the desktop and on Android.
// Each is a stroked path (round ends) and/or a filled one (even-odd);
// Icon() tints both with the content colour.
package io.github.singularity098.viddy.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** How much of a shaded part is drawn. */
private const val SHADED = 0.3f

private fun icon(name: String, line: String = "", solid: String = "", weight: Float = 2f, solidAlpha: Float = 1f): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        if (solid.isNotEmpty()) {
            addPath(addPathNodes(solid), fill = SolidColor(Color.Black), fillAlpha = solidAlpha, pathFillType = PathFillType.EvenOdd)
        }
        if (line.isNotEmpty()) {
            addPath(
                addPathNodes(line),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = weight,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
    }.build()

object ViddyIcons {
    val Play: ImageVector by lazy {
        icon(
            "Play",
            solid = "M 8.2 4.6 A 1.2 1.2 0 0 1 10 3.6 L 19.4 10.9 A 1.4 1.4 0 0 1 19.4 13.1 L 10 20.4 A 1.2 1.2 0 0 1 8.2 19.4 Z",
        )
    }
    val Pause: ImageVector by lazy {
        icon(
            "Pause",
            solid = "M 6.5 5 L 10 5 L 10 19 L 6.5 19 Z M 14 5 L 17.5 5 L 17.5 19 L 14 19 Z",
        )
    }
    val Stop: ImageVector by lazy {
        icon(
            "Stop",
            solid = "M 7 6 L 17 6 A 1 1 0 0 1 18 7 L 18 17 A 1 1 0 0 1 17 18 L 7 18 A 1 1 0 0 1 6 17 L 6 7 A 1 1 0 0 1 7 6 Z",
        )
    }
    val Previous: ImageVector by lazy {
        icon(
            "Previous",
            solid = "M 5.5 5 L 8 5 L 8 19 L 5.5 19 Z M 18.5 5.6 L 18.5 18.4 A 0.9 0.9 0 0 1 17.1 19.1 L 9.4 12.7 A 0.9 0.9 0 0 1 9.4 11.3 L 17.1 4.9 A 0.9 0.9 0 0 1 18.5 5.6 Z",
        )
    }
    val Next: ImageVector by lazy {
        icon(
            "Next",
            solid = "M 16 5 L 18.5 5 L 18.5 19 L 16 19 Z M 5.5 5.6 L 5.5 18.4 A 0.9 0.9 0 0 0 6.9 19.1 L 14.6 12.7 A 0.9 0.9 0 0 0 14.6 11.3 L 6.9 4.9 A 0.9 0.9 0 0 0 5.5 5.6 Z",
        )
    }
    val Repeat: ImageVector by lazy {
        icon(
            "Repeat",
            line = "M 4 11.5 L 4 9.5 A 3.5 3.5 0 0 1 7.5 6 L 19.5 6 M 16.8 3.3 L 19.5 6 L 16.8 8.7 M 20 12.5 L 20 14.5 A 3.5 3.5 0 0 1 16.5 18 L 4.5 18 M 7.2 20.7 L 4.5 18 L 7.2 15.3",
        )
    }
    val Film: ImageVector by lazy {
        icon(
            "Film",
            line = "M 5 4.5 L 19 4.5 A 1.5 1.5 0 0 1 20.5 6 L 20.5 18 A 1.5 1.5 0 0 1 19 19.5 L 5 19.5 A 1.5 1.5 0 0 1 3.5 18 L 3.5 6 A 1.5 1.5 0 0 1 5 4.5 Z M 7.5 4.5 L 7.5 19.5 M 16.5 4.5 L 16.5 19.5 M 3.5 9.5 L 7.5 9.5 M 3.5 14.5 L 7.5 14.5 M 16.5 9.5 L 20.5 9.5 M 16.5 14.5 L 20.5 14.5",
        )
    }
    val Subs: ImageVector by lazy {
        icon(
            "Subs",
            line = "M 5.5 5 L 18.5 5 A 2.5 2.5 0 0 1 21 7.5 L 21 16.5 A 2.5 2.5 0 0 1 18.5 19 L 5.5 19 A 2.5 2.5 0 0 1 3 16.5 L 3 7.5 A 2.5 2.5 0 0 1 5.5 5 Z M 10.5 10 C 9.5 8.8 6.5 9 6.5 12 C 6.5 15 9.5 15.2 10.5 14 M 17.5 10 C 16.5 8.8 13.5 9 13.5 12 C 13.5 15 16.5 15.2 17.5 14",
        )
    }
    /** CC with a note at its corner: the subtitles and the sound. */
    val SubsSound: ImageVector by lazy {
        icon(
            "SubsSound",
            line = "M 20.5 10.5 L 20.5 5.5 A 2.5 2.5 0 0 0 18 3 L 4 3 A 2.5 2.5 0 0 0 1.5 5.5 L 1.5 15.5 A 2.5 2.5 0 0 0 4 18 L 11.5 18 M 8.56 8.48 C 7.48 7.53 4.1 7.8 4.1 10.5 C 4.1 13.2 7.48 13.47 8.56 12.53 M 14.76 8.48 C 13.68 7.53 10.3 7.8 10.3 10.5 C 10.3 13.2 13.68 13.47 14.76 12.53 M 19.2 19.5 L 19.2 12.5 Q 19.8 14.6 22 15.3",
            solid = "M 19.2 19.5 A 2.4 2 0 1 1 14.4 19.5 A 2.4 2 0 1 1 19.2 19.5 Z",
        )
    }
    val Motion: ImageVector by lazy {
        icon("Motion", line = "M 2.5 8 L 6.5 8 M 2 12 L 6 12 M 2.5 16 L 6.5 16 M 10 6 L 16 12 L 10 18 M 15 6 L 21 12 L 15 18")
    }
    val Upscale: ImageVector by lazy {
        icon(
            "Upscale",
            line = "M 7 3 L 17 3 A 4 4 0 0 1 21 7 L 21 17 A 4 4 0 0 1 17 21 L 7 21 A 4 4 0 0 1 3 17 L 3 7 A 4 4 0 0 1 7 3 Z M 7.5 11 L 12 6.5 L 16.5 11 M 7.5 16.5 L 12 12 L 16.5 16.5",
        )
    }
    val Adjust: ImageVector by lazy {
        icon(
            "Adjust",
            line = "M 5 4 L 5 12.8 M 5 17.2 L 5 20 M 12 4 L 12 6.8 M 12 11.2 L 12 20 M 19 13 L 19 14.3 M 19 18.7 L 19 20 M 7.2 15 A 2.2 2.2 0 1 1 2.8 15 A 2.2 2.2 0 1 1 7.2 15 Z M 14.2 9 A 2.2 2.2 0 1 1 9.8 9 A 2.2 2.2 0 1 1 14.2 9 Z M 21.2 16.5 A 2.2 2.2 0 1 1 16.8 16.5 A 2.2 2.2 0 1 1 21.2 16.5 Z",
            solid = "M 19 1.8 Q 19 6 23.2 6 Q 19 6 19 10.2 Q 19 6 14.8 6 Q 19 6 19 1.8 Z",
        )
    }
    val Glasses: ImageVector by lazy {
        icon(
            "Glasses",
            solid = "M 4 6.5 L 20 6.5 A 2 2 0 0 1 22 8.5 L 22 15.5 A 2 2 0 0 1 20 17.5 L 16 17.5 C 14 17.5 14 14.5 12 14.5 C 10 14.5 10 17.5 8 17.5 L 4 17.5 A 2 2 0 0 1 2 15.5 L 2 8.5 A 2 2 0 0 1 4 6.5 Z M 9.7 11.5 A 2.2 2.2 0 1 1 5.3 11.5 A 2.2 2.2 0 1 1 9.7 11.5 Z M 18.7 11.5 A 2.2 2.2 0 1 1 14.3 11.5 A 2.2 2.2 0 1 1 18.7 11.5 Z",
        )
    }
    val FrameNext: ImageVector by lazy {
        icon(
            "FrameNext",
            solid = "M 8 12 A 2 2 0 1 1 4 12 A 2 2 0 1 1 8 12 Z M 11 6 L 20 12 L 11 18 Z",
        )
    }
    val FramePrev: ImageVector by lazy {
        icon(
            "FramePrev",
            solid = "M 16 12 A 2 2 0 1 0 20 12 A 2 2 0 1 0 16 12 Z M 13 6 L 4 12 L 13 18 Z",
        )
    }
    val Ab: ImageVector by lazy {
        icon(
            "Ab",
            line = "M 3.5 19 L 6.75 9.5 L 10 19 M 4.6 16 L 8.9 16 M 14 9.5 L 14 19 L 17 19 A 2.4 2.4 0 0 0 17 14 L 14 14 M 14 9.5 L 16.7 9.5 A 2.25 2.25 0 0 1 16.7 14 M 5 4.5 L 19 4.5 M 16.8 2.3 L 19 4.5 L 16.8 6.7",
        )
    }
    val Link: ImageVector by lazy {
        icon(
            "Link",
            line = "M 10 13.5 A 4.2 4.2 0 0 0 16.3 14 L 19.3 11 A 4.2 4.2 0 0 0 13.3 5 L 11.8 6.5 M 14 10.5 A 4.2 4.2 0 0 0 7.7 10 L 4.7 13 A 4.2 4.2 0 0 0 10.7 19 L 12.2 17.5",
        )
    }
    val Network: ImageVector by lazy {
        icon(
            "Network",
            line = "M 5 3.5 L 19 3.5 A 1.5 1.5 0 0 1 20.5 5 L 20.5 11.5 A 1.5 1.5 0 0 1 19 13 L 5 13 A 1.5 1.5 0 0 1 3.5 11.5 L 3.5 5 A 1.5 1.5 0 0 1 5 3.5 Z M 7 8.25 L 7.1 8.25 M 10.5 8.25 L 17 8.25 M 12 13 L 12 17.5 M 2.5 19.5 L 10 19.5 M 14 19.5 L 21.5 19.5 M 14 19.5 A 2 2 0 1 1 9.99 19.5 A 2 2 0 1 1 14 19.5 Z",
            weight = 1.7f,
        )
    }
    val Speed: ImageVector by lazy {
        icon(
            "Speed",
            solid = "M 2.5 17 A 9.5 9.5 0 1 1 21.5 17 Z M 10.5 14.5 L 17 9 L 13.5 16.5 A 1.8 1.8 0 0 1 10.5 14.5 Z",
        )
    }
    val Volume: ImageVector by lazy {
        icon(
            "Volume",
            line = "M 15.5 8.8 A 4.5 4.5 0 0 1 15.5 15.2 M 18.4 5.8 A 8.6 8.6 0 0 1 18.4 18.2",
            solid = "M 3 9 L 7 9 L 12 4.5 L 12 19.5 L 7 15 L 3 15 Z",
        )
    }
    val Mute: ImageVector by lazy {
        icon(
            "Mute",
            line = "M 15.5 9 L 21 15 M 21 9 L 15.5 15",
        )
    }
    val Folder: ImageVector by lazy {
        icon(
            "Folder",
            line = "M 3 6.5 A 1.5 1.5 0 0 1 4.5 5 L 9.3 5 L 11.3 7.2 L 19.5 7.2 A 1.5 1.5 0 0 1 21 8.7 L 21 17.5 A 1.5 1.5 0 0 1 19.5 19 L 4.5 19 A 1.5 1.5 0 0 1 3 17.5 Z",
        )
    }
    val Note: ImageVector by lazy {
        icon(
            "Note",
            line = "M 9 18 L 9 5.6 L 19 3.6 L 19 16",
            solid = "M 9 18 A 2.6 2.2 0 1 1 3.8 18 A 2.6 2.2 0 1 1 9 18 Z M 19 16 A 2.6 2.2 0 1 1 13.8 16 A 2.6 2.2 0 1 1 19 16 Z",
        )
    }
    val File: ImageVector by lazy {
        icon(
            "File",
            line = "M 6.5 3 L 14 3 L 18.5 7.5 L 18.5 19.5 A 1.5 1.5 0 0 1 17 21 L 6.5 21 A 1.5 1.5 0 0 1 5 19.5 L 5 4.5 A 1.5 1.5 0 0 1 6.5 3 Z M 14 3 L 14 7.5 L 18.5 7.5",
        )
    }
    val Export: ImageVector by lazy {
        icon(
            "Export",
            line = "M 5 3.5 L 16 3.5 L 20.5 8 L 20.5 19 A 1.5 1.5 0 0 1 19 20.5 L 5 20.5 A 1.5 1.5 0 0 1 3.5 19 L 3.5 5 A 1.5 1.5 0 0 1 5 3.5 Z M 7 13 L 17 13 L 17 20.5 L 7 20.5 Z M 8 3.5 L 8 8 L 14 8 L 14 3.5",
        )
    }
    val Info: ImageVector by lazy {
        icon(
            "Info",
            line = "M 12 3 A 9 9 0 1 1 11.99 3 Z M 12 11 L 12 16.5 M 12 7.6 L 12 7.7",
        )
    }
    val Pencil: ImageVector by lazy {
        icon(
            "Pencil",
            line = "M 4 20 L 5 15.5 L 16 4.5 L 19.5 8 L 8.5 19 Z M 13.5 7 L 17 10.5",
        )
    }
    val Up: ImageVector by lazy {
        icon(
            "Up",
            line = "M 12 19 L 12 5 M 6 11 L 12 5 L 18 11",
        )
    }
    val Back: ImageVector by lazy {
        icon(
            "Back",
            line = "M 19 12 L 5 12 M 11 6 L 5 12 L 11 18",
        )
    }
    val Forward: ImageVector by lazy {
        icon(
            "Forward",
            line = "M 5 12 L 19 12 M 13 6 L 19 12 L 13 18",
        )
    }
    val Refresh: ImageVector by lazy {
        icon(
            "Refresh",
            line = "M 19.05 9.43 A 7.5 7.5 0 1 1 13.30 4.61 M 10.75 2.07 L 13.30 4.61 L 10.76 7.16",
        )
    }
    val Home: ImageVector by lazy {
        icon(
            "Home",
            line = "M 3.5 11 L 12 3.8 L 20.5 11 M 6 9 L 6 20 L 18 20 L 18 9 M 10 20 L 10 14.5 L 14 14.5 L 14 20",
        )
    }
    val Eye: ImageVector by lazy {
        icon(
            "Eye",
            line = "M 2 12 C 5 7.68 8.5 6.5 12 6.5 C 15.5 6.5 19 7.68 22 12 C 19 16.32 15.5 17.5 12 17.5 C 8.5 17.5 5 16.32 2 12 Z",
            solid = "M 14.4 12 A 2.4 2.4 0 1 1 9.6 12 A 2.4 2.4 0 1 1 14.4 12 Z",
        )
    }
    val Filter: ImageVector by lazy {
        icon(
            "Filter",
            line = "M 4 5 L 20 5 L 14 12.5 L 14 19 L 10 17 L 10 12.5 Z",
        )
    }
    val Search: ImageVector by lazy {
        icon(
            "Search",
            line = "M 16 10.5 A 5.5 5.5 0 1 1 5 10.5 A 5.5 5.5 0 1 1 16 10.5 Z M 14.6 14.6 L 20 20",
        )
    }
    val Gear: ImageVector by lazy {
        icon(
            "Gear",
            line = "M 9.31 5.00 L 10.18 2.17 L 13.82 2.17 L 14.69 5.00 L 16.72 6.17 L 19.60 5.51 L 21.43 8.66 L 19.41 10.83 L 19.41 13.17 L 21.43 15.34 L 19.60 18.49 L 16.72 17.83 L 14.69 19.00 L 13.82 21.83 L 10.18 21.83 L 9.31 19.00 L 7.28 17.83 L 4.40 18.49 L 2.57 15.34 L 4.59 13.17 L 4.59 10.83 L 2.57 8.66 L 4.40 5.51 L 7.28 6.17 Z M 15 12 A 3 3 0 1 1 9 12 A 3 3 0 1 1 15 12 Z",
        )
    }
    val Panel: ImageVector by lazy {
        icon(
            "Panel",
            line = "M 5 4 L 19 4 A 2 2 0 0 1 21 6 L 21 18 A 2 2 0 0 1 19 20 L 5 20 A 2 2 0 0 1 3 18 L 3 6 A 2 2 0 0 1 5 4 Z M 9.5 4 L 9.5 20 M 13.5 9 L 16.5 12 L 13.5 15",
            solid = "M 3 6 A 2 2 0 0 1 5 4 L 9.5 4 L 9.5 20 L 5 20 A 2 2 0 0 1 3 18 Z",
            solidAlpha = SHADED,
        )
    }
    val PanelClose: ImageVector by lazy {
        icon(
            "PanelClose",
            line = "M 5 4 L 19 4 A 2 2 0 0 1 21 6 L 21 18 A 2 2 0 0 1 19 20 L 5 20 A 2 2 0 0 1 3 18 L 3 6 A 2 2 0 0 1 5 4 Z M 9.5 4 L 9.5 20 M 16.5 9 L 13.5 12 L 16.5 15",
            solid = "M 3 6 A 2 2 0 0 1 5 4 L 9.5 4 L 9.5 20 L 5 20 A 2 2 0 0 1 3 18 Z",
            solidAlpha = SHADED,
        )
    }
    val Fullscreen: ImageVector by lazy {
        icon(
            "Fullscreen",
            line = "M 4 9 L 4 4 L 9 4 M 15 4 L 20 4 L 20 9 M 20 15 L 20 20 L 15 20 M 9 20 L 4 20 L 4 15",
        )
    }
    val FullscreenExit: ImageVector by lazy {
        icon(
            "FullscreenExit",
            line = "M 9 4 L 9 9 L 4 9 M 15 4 L 15 9 L 20 9 M 20 15 L 15 15 L 15 20 M 9 20 L 9 15 L 4 15",
        )
    }
    val ChevronLeft: ImageVector by lazy {
        icon(
            "ChevronLeft",
            line = "M 14.5 5.5 L 8 12 L 14.5 18.5",
        )
    }
    val ChevronRight: ImageVector by lazy {
        icon(
            "ChevronRight",
            line = "M 9.5 5.5 L 16 12 L 9.5 18.5",
        )
    }
    val ChevronDown: ImageVector by lazy {
        icon(
            "ChevronDown",
            line = "M 5.5 9.5 L 12 16 L 18.5 9.5",
        )
    }
    val ChevronUp: ImageVector by lazy {
        icon(
            "ChevronUp",
            line = "M 5.5 14.5 L 12 8 L 18.5 14.5",
        )
    }
    val Minus: ImageVector by lazy {
        icon(
            "Minus",
            line = "M 6 12 L 18 12",
        )
    }
    val Plus: ImageVector by lazy {
        icon(
            "Plus",
            line = "M 6 12 L 18 12 M 12 6 L 12 18",
        )
    }
    val Close: ImageVector by lazy {
        icon(
            "Close",
            line = "M 6.5 6.5 L 17.5 17.5 M 17.5 6.5 L 6.5 17.5",
        )
    }
    val Check: ImageVector by lazy {
        icon(
            "Check",
            line = "M 5 12.5 L 10 17.5 L 19 7",
        )
    }
    val Trash: ImageVector by lazy {
        icon(
            "Trash",
            line = "M 4 6.5 L 20 6.5 M 9.5 6.5 L 9.5 4 L 14.5 4 L 14.5 6.5 M 6.2 6.5 L 7.2 20 L 16.8 20 L 17.8 6.5 M 10 10.5 L 10 16.5 M 14 10.5 L 14 16.5",
        )
    }
    val More: ImageVector by lazy {
        icon(
            "More",
            solid = "M 13.6 5.5 A 1.6 1.6 0 1 1 10.4 5.5 A 1.6 1.6 0 1 1 13.6 5.5 Z M 13.6 12 A 1.6 1.6 0 1 1 10.4 12 A 1.6 1.6 0 1 1 13.6 12 Z M 13.6 18.5 A 1.6 1.6 0 1 1 10.4 18.5 A 1.6 1.6 0 1 1 13.6 18.5 Z",
        )
    }

    // Only here: the desktop shares nothing.
    val Share: ImageVector by lazy {
        icon(
            "Share",
            line = "M 12 14.5 L 12 3.5 M 7.5 8 L 12 3.5 L 16.5 8 M 5 12.5 L 5 19 A 1.5 1.5 0 0 0 6.5 20.5 L 17.5 20.5 A 1.5 1.5 0 0 0 19 19 L 19 12.5",
        )
    }
}
