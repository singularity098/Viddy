package io.github.singularity098.viddy

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DISABLED
import android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_ENABLED
import android.content.pm.PackageManager.DONT_KILL_APP
import android.util.Log

/** The launcher's icon in the colours of each theme (made by android/icons.py). */
enum class AppIcon(private val theme: String, private val alias: String, val tile: Int, val bars: Int) {
    // (Its alias has the name Viddy was started by before there were others:
    // home screens keep what they have.)
    Azure("Azure", "MainActivity", R.drawable.ic_launcher_background, R.drawable.ic_launcher_foreground),
    Iris("Iris", "IconIris", R.drawable.ic_launcher_iris_background, R.drawable.ic_launcher_iris_foreground),
    Ember("Ember", "IconEmber", R.drawable.ic_launcher_ember_background, R.drawable.ic_launcher_ember_foreground),
    Abyss("Abyss", "IconAbyss", R.drawable.ic_launcher_abyss_background, R.drawable.ic_launcher_abyss_foreground),
    Phosphor("Phosphor", "IconPhosphor", R.drawable.ic_launcher_phosphor_background, R.drawable.ic_launcher_phosphor_foreground),
    Synthwave("Synthwave", "IconSynthwave", R.drawable.ic_launcher_synthwave_background, R.drawable.ic_launcher_synthwave_foreground),
    GoldLeaf("Gold Leaf", "IconGoldLeaf", R.drawable.ic_launcher_gold_leaf_background, R.drawable.ic_launcher_gold_leaf_foreground),
    Aurora("Aurora", "IconAurora", R.drawable.ic_launcher_aurora_background, R.drawable.ic_launcher_aurora_foreground),
    BloodMoon("Blood Moon", "IconBloodMoon", R.drawable.ic_launcher_blood_moon_background, R.drawable.ic_launcher_blood_moon_foreground),
    Glacier("Glacier", "IconGlacier", R.drawable.ic_launcher_glacier_background, R.drawable.ic_launcher_glacier_foreground),
    Graphite("Graphite", "IconGraphite", R.drawable.ic_launcher_graphite_background, R.drawable.ic_launcher_graphite_foreground),
    Oxide("Oxide", "IconOxide", R.drawable.ic_launcher_oxide_background, R.drawable.ic_launcher_oxide_foreground);

    companion object {
        fun of(theme: String?) = entries.firstOrNull { it.theme == theme } ?: Azure

        /**
         * Shows the icon of [theme] in the launcher: one activity alias is
         * on at a time. Best while Viddy is out of sight, as launchers may
         * take a moment over it.
         */
        fun show(context: Context, theme: String) {
            val new = of(theme)
            val pm = context.packageManager
            fun part(i: AppIcon) = ComponentName(context.packageName, "io.github.singularity098.viddy.${i.alias}")
            fun set(i: AppIcon, on: Boolean) {
                val to = if (on) COMPONENT_ENABLED_STATE_ENABLED else COMPONENT_ENABLED_STATE_DISABLED
                val now = pm.getComponentEnabledSetting(part(i))
                // (As the manifest has it, only Azure's is on.)
                val isOn = if (now == 0) i == Azure else now == COMPONENT_ENABLED_STATE_ENABLED
                if (isOn != on) pm.setComponentEnabledSetting(part(i), to, DONT_KILL_APP)
            }
            try {
                // The new one first: never none at all.
                set(new, true)
                entries.forEach { if (it != new) set(it, false) }
            } catch (e: Exception) {
                Log.w("viddy", "the icon could not be changed", e)
            }
        }
    }
}
