package com.tauritavern.client

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

// Disabling a launcher alias can remove its task even with DONT_KILL_APP.
// Start the singleTask WebView under its own stable identity. Do not forward
// extras, data or flags supplied by an external caller to a launcher alias.
class LauncherActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    try {
      startActivity(
        Intent(this, MainActivity::class.java)
          .setAction(Intent.ACTION_MAIN)
          .addCategory(Intent.CATEGORY_LAUNCHER)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      )
    } finally {
      finish()
    }
  }
}

@InvokeArg
class AppIconArgs {
  var name: String? = null
}

@TauriPlugin
class AppIconPlugin(activity: Activity) : Plugin(activity) {
  private val manager = activity.packageManager
  private val launcher = Intent(Intent.ACTION_MAIN)
    .addCategory(Intent.CATEGORY_LAUNCHER)
    .setPackage(activity.packageName)
  private val aliases = listOf(
    "RosePath", "ForestPath", "DuskPath", "RoseCurtain", "ForestCurtain", "DuskCurtain",
  ).associateWith { ComponentName(activity, "com.tauritavern.client.Launcher$it") }

  // Android owns the per-installation choice, including the manifest default.
  @Suppress("DEPRECATION")
  private fun enabledIcons(): List<String> {
    val enabled = manager.queryIntentActivities(launcher, 0).map { it.activityInfo.name }
    return aliases.filterValues { it.className in enabled }.keys.toList()
  }

  @Command
  @Synchronized
  fun resolveIcon(invoke: Invoke) {
    try {
      val requested = invoke.parseArgs(AppIconArgs::class.java).name
      require(requested == null || requested in aliases) { "Unknown app icon" }
      val enabled = enabledIcons()
      val selected = requested ?: checkNotNull(enabled.firstOrNull()) { "No launcher icon is enabled" }
      if (enabled != listOf(selected)) {
        // A read also finishes an interrupted pre-33 switch that left two entries.
        selectIcon(selected, enabled)
        check(enabledIcons() == listOf(selected)) { "Android did not apply the launcher icon" }
      }
      invoke.resolve(JSObject().put("name", selected))
    } catch (error: Exception) {
      invoke.reject("Android launcher icon: ${error.message}")
    }
  }

  private fun selectIcon(selected: String, enabled: List<String>) {
    val changes = linkedMapOf<ComponentName, Int>()
    if (selected !in enabled) {
      changes[aliases.getValue(selected)] = PackageManager.COMPONENT_ENABLED_STATE_ENABLED
    }
    for (old in enabled) {
      if (old != selected) {
        changes[aliases.getValue(old)] = PackageManager.COMPONENT_ENABLED_STATE_DISABLED
      }
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      manager.setComponentEnabledSettings(changes.map { (alias, state) ->
        PackageManager.ComponentEnabledSetting(alias, state, PackageManager.DONT_KILL_APP)
      })
    } else {
      // Enable the replacement first. An interruption must never hide the app.
      for ((alias, state) in changes) {
        manager.setComponentEnabledSetting(alias, state, PackageManager.DONT_KILL_APP)
      }
    }
  }
}
