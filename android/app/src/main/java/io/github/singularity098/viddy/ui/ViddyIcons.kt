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

private fun icon(name: String, line: String = "", solid: String = "", weight: Float = 2f): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        if (solid.isNotEmpty()) {
            addPath(addPathNodes(solid), fill = SolidColor(Color.Black), pathFillType = PathFillType.EvenOdd)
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
            line = "M 5 4.5 L 19 4.5 A 1.5 1.5 0 0 1 20.5 6 L 20.5 18 A 1.5 1.5 0 0 1 19 19.5 L 5 19.5 A 1.5 1.5 0 0 1 3.5 18 L 3.5 6 A 1.5 1.5 0 0 1 5 4.5 Z M 6.8 12.5 L 10.5 12.5 M 13.5 12.5 L 17.2 12.5 M 6.8 16 L 13 16 M 16 16 L 17.2 16",
        )
    }
    val Motion: ImageVector by lazy {
        icon("Motion", line = "M 2.5 8 L 6.5 8 M 2 12 L 6 12 M 2.5 16 L 6.5 16 M 10 6 L 16 12 L 10 18 M 15 6 L 21 12 L 15 18")
    }
    val Upscale: ImageVector by lazy {
        icon("Upscale", line = "M 4 13 L 11 13 L 11 20 L 4 20 Z M 4 9 L 4 4 L 20 4 L 20 20 L 15 20 M 12.5 11.5 L 17 7 M 13 7 L 17 7 L 17 11")
    }
    val Enhance: ImageVector by lazy {
        icon(
            "Enhance",
            line = "M 4 20 L 13.5 10.5 M 11.6 8.6 L 15.4 12.4 M 17.5 3 L 17.5 7 M 15.5 5 L 19.5 5 M 9 3.5 L 9 6 M 7.75 4.75 L 10.25 4.75 M 19.5 13.5 L 19.5 16 M 18.25 14.75 L 20.75 14.75",
        )
    }
    val Glasses: ImageVector by lazy {
        icon(
            "Glasses",
            line = "M 3 8 L 21 8 L 21 15.5 A 1.5 1.5 0 0 1 19.5 17 L 16 17 C 14.2 17 13.8 14 12 14 C 10.2 14 9.8 17 8 17 L 4.5 17 A 1.5 1.5 0 0 1 3 15.5 Z M 6.4 11 L 9 11 M 15 11 L 17.6 11",
        )
    }
    val FrameNext: ImageVector by lazy {
        icon(
            "FrameNext",
            solid = "M 5 5.6 L 5 18.4 A 0.9 0.9 0 0 0 6.4 19.1 L 13.6 12.7 A 0.9 0.9 0 0 0 13.6 11.3 L 6.4 4.9 A 0.9 0.9 0 0 0 5 5.6 Z M 16 5 L 17.6 5 L 17.6 19 L 16 19 Z",
        )
    }
    val FramePrev: ImageVector by lazy {
        icon(
            "FramePrev",
            solid = "M 19 5.6 L 19 18.4 A 0.9 0.9 0 0 1 17.6 19.1 L 10.4 12.7 A 0.9 0.9 0 0 1 10.4 11.3 L 17.6 4.9 A 0.9 0.9 0 0 1 19 5.6 Z M 6.4 5 L 8 5 L 8 19 L 6.4 19 Z",
        )
    }
    val Ab: ImageVector by lazy {
        icon(
            "Ab",
            line = "M 3.5 19 L 6.75 9.5 L 10 19 M 4.6 16 L 8.9 16 M 14 9.5 L 14 19 L 17 19 A 2.4 2.4 0 0 0 17 14 L 14 14 M 14 9.5 L 16.7 9.5 A 2.25 2.25 0 0 1 16.7 14 M 5 4.5 L 19 4.5 M 16.8 2.3 L 19 4.5 L 16.8 6.7",
        )
    }
    val Globe: ImageVector by lazy {
        icon(
            "Globe",
            line = "M 12 3 A 9 9 0 1 1 11.99 3 Z M 3 12 L 21 12 M 12 3 C 7.5 7.5 7.5 16.5 12 21 M 12 3 C 16.5 7.5 16.5 16.5 12 21",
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
            line = "M 4.6 18 A 9 9 0 1 1 19.4 18 M 12 13.5 L 16 8.5",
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
    val Open: ImageVector by lazy {
        icon(
            "Open",
            line = "M 6.5 3 L 14 3 L 18.5 7.5 L 18.5 19.5 A 1.5 1.5 0 0 1 17 21 L 6.5 21 A 1.5 1.5 0 0 1 5 19.5 L 5 4.5 A 1.5 1.5 0 0 1 6.5 3 Z M 14 3 L 14 7.5 L 18.5 7.5 M 11.75 10.5 L 11.75 17 M 8.5 13.75 L 15 13.75",
        )
    }
    val Export: ImageVector by lazy {
        icon(
            "Export",
            line = "M 12 3.5 L 12 14.5 M 7.5 10 L 12 14.5 L 16.5 10 M 4.5 15 L 4.5 19 A 1.5 1.5 0 0 0 6 20.5 L 18 20.5 A 1.5 1.5 0 0 0 19.5 19 L 19.5 15",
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
            line = "M 2 12 C 5 6.5 8.5 5 12 5 C 15.5 5 19 6.5 22 12 C 19 17.5 15.5 19 12 19 C 8.5 19 5 17.5 2 12 Z",
            solid = "M 15 12 A 3 3 0 1 1 9 12 A 3 3 0 1 1 15 12 Z",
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
            line = "M 18.98 9.53 L 21.39 10.00 L 21.39 14.00 L 18.98 14.47 L 18.68 15.19 L 20.05 17.22 L 17.22 20.05 L 15.19 18.68 L 14.47 18.98 L 14.00 21.39 L 10.00 21.39 L 9.53 18.98 L 8.81 18.68 L 6.78 20.05 L 3.95 17.22 L 5.32 15.19 L 5.02 14.47 L 2.61 14.00 L 2.61 10.00 L 5.02 9.53 L 5.32 8.81 L 3.95 6.78 L 6.78 3.95 L 8.81 5.32 L 9.53 5.02 L 10.00 2.61 L 14.00 2.61 L 14.47 5.02 L 15.19 5.32 L 17.22 3.95 L 20.05 6.78 L 18.68 8.81 Z M 15 12 A 3 3 0 1 1 9 12 A 3 3 0 1 1 15 12 Z",
        )
    }
    val Menu: ImageVector by lazy {
        icon(
            "Menu",
            line = "M 4 6.5 L 20 6.5 M 4 12 L 20 12 M 4 17.5 L 20 17.5",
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
