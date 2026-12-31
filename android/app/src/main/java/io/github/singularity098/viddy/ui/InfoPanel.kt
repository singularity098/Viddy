package io.github.singularity098.viddy.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import io.github.singularity098.viddy.Store
import io.github.singularity098.viddy.core.InfoSection
import kotlinx.coroutines.delay

/**
 * All there is to tell of the video that plays, seen through over it: it stays
 * while the video goes on, and changes with it. (A tap beside its cross is one
 * on the video.)
 */
@Composable
fun InfoPanel(store: Store, modifier: Modifier, onClose: () -> Unit) {
    var all by remember { mutableStateOf(emptyList<InfoSection>()) }
    LaunchedEffect(Unit) {
        while (true) {
            store.ask { details() }?.let { all = it }
            delay(500)
        }
    }
    if (all.isEmpty()) return
    val shape = RoundedCornerShape(14.dp)
    BoxWithConstraints(modifier.padding(10.dp).widthIn(max = 700.dp)) {
        val beside = maxWidth >= 520.dp
        Box(
            Modifier
                .clip(shape)
                .background(Color(0xB40A0A10))
                .border(1.dp, Color.White.copy(alpha = 0.14f), shape),
        ) {
            Box(Modifier.verticalScroll(rememberScrollState()).padding(14.dp)) {
                if (beside) {
                    // The file and its video, then what is made of them.
                    Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                        Sections(all.take(2), Modifier.weight(1f))
                        Sections(all.drop(2), Modifier.weight(1f).padding(end = 28.dp))
                    }
                } else {
                    Sections(all, Modifier.padding(end = 28.dp))
                }
            }
            IconButton(onClick = onClose, Modifier.align(Alignment.TopEnd).size(44.dp)) {
                Icon(ViddyIcons.Close, "Close the information", Modifier.size(20.dp), tint = Color.White)
            }
        }
    }
}

@Composable
private fun Sections(sections: List<InfoSection>, modifier: Modifier) {
    val style = MaterialTheme.typography.bodySmall
    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        sections.forEach { s ->
            Column {
                Text(s.title.uppercase(), style = MaterialTheme.typography.labelMedium, color = LocalLook.current.accent)
                s.rows.forEach { r ->
                    Row {
                        Text(r.name, Modifier.width(104.dp), style = style, color = Color.White.copy(alpha = 0.65f))
                        Text(r.value, Modifier.weight(1f), style = style, color = Color.White)
                    }
                }
            }
        }
    }
}
