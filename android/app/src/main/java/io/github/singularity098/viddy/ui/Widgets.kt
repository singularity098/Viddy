package io.github.singularity098.viddy.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Paints what is drawn (an icon, say) with a brush instead of a colour. */
fun Modifier.paintWith(brush: Brush): Modifier = this
    .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
    .drawWithContent {
        drawContent()
        drawRect(brush, blendMode = BlendMode.SrcIn)
    }

/** An icon in the theme's paint. */
@Composable
fun PaintedIcon(icon: ImageVector, modifier: Modifier = Modifier, contentDescription: String? = null) {
    Icon(
        icon,
        contentDescription,
        modifier.paintWith(LocalLook.current.paint()),
        tint = Color.White,
    )
}

/** A bar at the right edge, while there is more than fits: where in it one is. */
fun Modifier.scrollbar(state: ScrollState, color: Color): Modifier = drawWithContent {
    drawContent()
    val more = state.maxValue
    // (Int.MAX_VALUE until it has been measured.)
    if (more > 0 && more != Int.MAX_VALUE) {
        val long = size.height * size.height / (size.height + more)
        val top = (size.height - long) * state.value / more
        drawRoundRect(
            color.copy(alpha = 0.6f), Offset(size.width - 7.dp.toPx(), top),
            Size(3.dp.toPx(), long), CornerRadius(1.5.dp.toPx()),
        )
    }
}

/** A section's title in a list of settings. */
@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text.uppercase(),
        modifier.padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 6.dp),
        style = MaterialTheme.typography.labelLarge,
        letterSpacing = 1.6.sp,
        color = LocalLook.current.accent,
    )
}

/** − value + */
@Composable
fun Stepper(value: String, onStep: (Int) -> Unit, label: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        FilledTonalIconButton(onClick = { onStep(-1) }, modifier = Modifier.size(36.dp)) {
            Text("−", style = MaterialTheme.typography.titleLarge)
        }
        Text(
            value,
            Modifier
                .widthIn(min = 48.dp)
                .semantics { contentDescription = "$label: $value" },
            style = MaterialTheme.typography.titleMedium,
            textAlign = TextAlign.Center,
        )
        FilledTonalIconButton(onClick = { onStep(1) }, modifier = Modifier.size(36.dp)) {
            Text("+", style = MaterialTheme.typography.titleLarge)
        }
    }
}

/** The big round play button, in the theme's paint. */
@Composable
fun PaintedCircle(
    size: Dp,
    onClick: () -> Unit,
    onClickLabel: String,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val look = LocalLook.current
    Box(
        modifier
            .size(size)
            .shadow(10.dp, CircleShape, ambientColor = look.paintB, spotColor = look.paintB)
            .clip(CircleShape)
            .background(look.paint())
            .clickable(onClickLabel = onClickLabel, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { content() }
}

/** Fills the width with a message, for empty lists. */
@Composable
fun EmptyMessage(icon: ImageVector, title: String, detail: String, modifier: Modifier = Modifier, tight: Boolean = false, action: (@Composable () -> Unit)? = null) {
    androidx.compose.foundation.layout.Column(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 32.dp, vertical = if (tight) 4.dp else 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // (Tight: where there is little height.)
        if (!tight) PaintedIcon(icon, Modifier.size(56.dp).graphicsLayer(alpha = 0.7f))
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        if (detail.isNotEmpty()) {
            Text(
                detail,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
        action?.invoke()
    }
}
