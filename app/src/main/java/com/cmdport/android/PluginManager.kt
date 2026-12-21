package com.cmdport.android

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

data class CmdPlugin(
    val file: File,
    val name: String,
    val ext: String,
    val enabled: Boolean,
    val version: String = "1.0",
    val description: String = ""
)

data class PluginTemplate(
    val title: String,
    val defaultName: String,
    val ext: String,
    val code: String
)

class PluginManager(context: Context) {
    private val prefs = context.getSharedPreferences("cmd_ide_settings", Context.MODE_PRIVATE)
    val pluginsDir: File = File(context.getExternalFilesDir(null) ?: context.filesDir, "plugins").apply {
        if (!exists()) mkdirs()
    }

    init {
        ensureDefaults()
    }

    private fun ensureDefaults() {
        val sysCheck = File(pluginsDir, "sys_check.bat")
        if (!sysCheck.exists()) {
            sysCheck.writeText(
                "@echo off\n" +
                    "REM @name: System Check\n" +
                    "REM @version: 1.0\n" +
                    "REM @desc: Cek info OS, baterai, dan zona waktu\n" +
                    "ECHO === System Check Plugin ===\n" +
                    "VER\n" +
                    "POWERCFG\n" +
                    "TZUTIL\n"
            )
        }
        val netPing = File(pluginsDir, "net_diag.bat")
        if (!netPing.exists()) {
            netPing.writeText(
                "@echo off\n" +
                    "REM @name: Network Diagnostic\n" +
                    "REM @version: 1.0\n" +
                    "REM @desc: Cek DNS, MAC, dan konfigurasi IP\n" +
                    "ECHO === Network Diagnostic ===\n" +
                    "NSLOOKUP google.com\n" +
                    "GETMAC\n" +
                    "IPCONFIG\n"
            )
        }
        val desktopHelper = File(pluginsDir, "desktop_launcher.sh")
        if (!desktopHelper.exists()) {
            desktopHelper.writeText(
                "#!/system/bin/sh\n" +
                    "# @name: Linux Desktop Helper (XFCE/LXDE/Openbox)\n" +
                    "# @version: 1.0\n" +
                    "# @desc: Optimasi low-RAM untuk Termux-X11 / proot di Helio A25\n" +
                    "DE=\"\${1:-xfce}\"\n" +
                    "export DISPLAY=:0\n" +
                    "export LIBGL_ALWAYS_SOFTWARE=1\n" +
                    "export GALLIUM_DRIVER=llvmpipe\n" +
                    "echo \"Desktop preset: \$DE | Resolusi disarankan: 1280x720 (compositor off)\"\n" +
                    "case \"\$DE\" in\n" +
                    "  xfce)\n" +
                    "    echo \"Jalankan di Termux/proot: xfconf-query -c xfwm4 -p /general/use_compositing -s false && startxfce4\"\n" +
                    "    ;;\n" +
                    "  lxde)\n" +
                    "    echo \"Jalankan di Termux/proot: startlxde\"\n" +
                    "    ;;\n" +
                    "  openbox)\n" +
                    "    echo \"Jalankan di Termux/proot: openbox-session\"\n" +
                    "    ;;\n" +
                    "  *)\n" +
                    "    echo \"Pilihan: xfce | lxde | openbox\"\n" +
                    "    ;;\n" +
                    "esac\n"
            )
        }
        val viewerPreset = File(pluginsDir, "viewer_hd_preset.bat")
        if (!viewerPreset.exists()) {
            viewerPreset.writeText(
                "@echo off\n" +
                    "REM @name: CMD Viewer HD Preset\n" +
                    "REM @version: 1.0\n" +
                    "REM @desc: Set 1280x720 RGB_565 hemat RAM + frame demo\n" +
                    "DISPLAY SEND MODE RGB565\n" +
                    "DISPLAY SEND SIZE 1280 720\n" +
                    "DISPLAY TEST\n"
            )
        }
    }

    fun templates(): List<PluginTemplate> = listOf(
        PluginTemplate(
            title = "CMD Batch Tool (.bat)",
            defaultName = "my_tool.bat",
            ext = "bat",
            code = "@echo off\nREM @name: My Tool\nREM @version: 1.0\nREM @desc: Skrip otomatisasi CMD\nECHO Halo dari plugin CMD!\nDIR\n"
        ),
        PluginTemplate(
            title = "Android Shell Tool (.sh)",
            defaultName = "shell_tool.sh",
            ext = "sh",
            code = "#!/system/bin/sh\n# @name: Shell Tool\n# @version: 1.0\n# @desc: Skrip utilitas Android shell\necho \"Android: \$(getprop ro.build.version.release)\"\ndf -h\n"
        ),
        PluginTemplate(
            title = "Network Checker (.bat)",
            defaultName = "net_check.bat",
            ext = "bat",
            code = "@echo off\nREM @name: Net Check\nREM @version: 1.0\nREM @desc: Ping & cek koneksi cepat\nPING -n 2 8.8.8.8\nNETSTAT -a\n"
        ),
        PluginTemplate(
            title = "Python Script (.py)",
            defaultName = "helper.py",
            ext = "py",
            code = "# @name: Python Helper\n# @version: 1.0\n# @desc: Butuh binary python3 di PATH Android\nprint(\"Halo dari Python plugin!\")\n"
        )
    )

    private fun parseMeta(file: File): Triple<String, String, String> {
        var displayName = file.nameWithoutExtension
        var version = "1.0"
        var desc = ""
        try {
            val headLines = file.useLines { seq -> seq.take(12).toList() }
            for (raw in headLines) {
                val line = raw.trim()
                val low = line.lowercase()
                when {
                    "@name:" in low -> displayName = line.substringAfter(':').trim().ifEmpty { displayName }
                    "@version:" in low -> version = line.substringAfter(':').trim().ifEmpty { version }
                    "@desc:" in low -> desc = line.substringAfter(':').trim()
                }
            }
        } catch (_: Exception) {
        }
        return Triple(displayName, version, desc)
    }

    fun listPlugins(): List<CmdPlugin> {
        val disabled = getDisabledSet()
        return pluginsDir.listFiles()
            ?.filter { it.isFile && it.extension.lowercase() in SUPPORTED_EXTS }
            ?.sortedBy { it.name.lowercase() }
            ?.map { f ->
                val (disp, ver, desc) = parseMeta(f)
                CmdPlugin(
                    file = f,
                    name = disp,
                    ext = f.extension.lowercase(),
                    enabled = f.name !in disabled,
                    version = ver,
                    description = desc
                )
            } ?: emptyList()
    }

    fun addPlugin(rawName: String, ext: String, code: String): File {
        val safeName = rawName.trim().replace(Regex("[^a-zA-Z0-9._-]"), "_")
            .ifEmpty { "plugin_${System.currentTimeMillis()}" }
        val cleanExt = ext.lowercase().trimStart('.').let {
            if (it in SUPPORTED_EXTS) it else "bat"
        }
        val fileName = if (safeName.endsWith(".$cleanExt")) safeName else "$safeName.$cleanExt"
        val target = File(pluginsDir, fileName)
        target.writeText(code)
        setEnabled(target.name, true)
        return target
    }

    fun duplicatePlugin(plugin: CmdPlugin): File? {
        if (!plugin.file.exists()) return null
        val copyName = "${plugin.file.nameWithoutExtension}_copy.${plugin.ext}"
        val dest = File(pluginsDir, copyName)
        plugin.file.copyTo(dest, overwrite = true)
        setEnabled(dest.name, true)
        return dest
    }

    fun deletePlugin(plugin: CmdPlugin): Boolean {
        setEnabled(plugin.file.name, true)
        return plugin.file.delete()
    }

    fun setEnabled(fileName: String, enabled: Boolean) {
        val set = getDisabledSet().toMutableSet()
        if (enabled) set.remove(fileName) else set.add(fileName)
        prefs.edit().putStringSet("disabled_plugins", set).apply()
    }

    fun importFromFile(srcFile: File): File? {
        if (!srcFile.exists() || !srcFile.isFile) return null
        val ext = srcFile.extension.lowercase()
        if (ext !in SUPPORTED_EXTS) return null
        val target = File(pluginsDir, srcFile.name)
        srcFile.copyTo(target, overwrite = true)
        setEnabled(target.name, true)
        return target
    }

    fun exportPluginTo(plugin: CmdPlugin, targetDir: File): File? {
        if (!plugin.file.exists()) return null
        if (!targetDir.exists()) targetDir.mkdirs()
        val dest = File(targetDir, plugin.file.name)
        plugin.file.copyTo(dest, overwrite = true)
        return dest
    }

    fun findPlugin(nameOrFile: String): CmdPlugin? {
        val needle = nameOrFile.trim().lowercase()
        return listPlugins().firstOrNull {
            it.file.name.lowercase() == needle ||
                it.file.nameWithoutExtension.lowercase() == needle ||
                it.name.lowercase() == needle
        }
    }

    fun installFromUrl(rawUrl: String, preferredName: String? = null): Result<File> {
        return try {
            var currentUrl = rawUrl.trim()
            if (!currentUrl.startsWith("http://", true) && !currentUrl.startsWith("https://", true)) {
                currentUrl = "https://$currentUrl"
            }
            var conn: HttpURLConnection
            var redirects = 0
            while (true) {
                conn = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
                    instanceFollowRedirects = true
                    connectTimeout = 15000
                    readTimeout = 25000
                    setRequestProperty("User-Agent", "Mozilla/5.0 (Android; CMD-Rust-PKG)")
                }
                val code = conn.responseCode
                if (code in 301..308 && redirects < 5) {
                    val loc = conn.getHeaderField("Location")
                    conn.disconnect()
                    if (loc.isNullOrBlank()) break
                    currentUrl = URL(URL(currentUrl), loc).toString()
                    redirects++
                    continue
                }
                break
            }
            val code = conn.responseCode
            if (code !in 200..299) {
                conn.disconnect()
                return Result.failure(IllegalStateException("HTTP $code dari $currentUrl"))
            }
            val urlBaseName = currentUrl.substringBefore('?').substringAfterLast('/')
                .ifBlank { "plugin_${System.currentTimeMillis()}.bat" }
            val chosenRaw = (preferredName?.takeIf { it.isNotBlank() } ?: urlBaseName)
                .replace(Regex("[^a-zA-Z0-9._-]"), "_")
            val ext = chosenRaw.substringAfterLast('.', "").lowercase()
            val finalName = if (ext in SUPPORTED_EXTS) chosenRaw else "$chosenRaw.bat"
            val target = File(pluginsDir, finalName)
            FileOutputStream(target).use { fos ->
                conn.inputStream.copyTo(fos)
            }
            conn.disconnect()
            setEnabled(target.name, true)
            Result.success(target)
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    private fun getDisabledSet(): Set<String> {
        return prefs.getStringSet("disabled_plugins", emptySet()) ?: emptySet()
    }

    companion object {
        val SUPPORTED_EXTS = listOf("bat", "cmd", "sh", "ps1", "py", "js")
    }
}
