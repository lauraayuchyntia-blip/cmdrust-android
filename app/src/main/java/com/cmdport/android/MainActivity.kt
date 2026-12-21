package com.cmdport.android

import android.Manifest
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.graphics.Typeface
import android.text.Editable
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.text.TextWatcher
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.MimeTypeMap
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.GravityCompat
import androidx.drawerlayout.widget.DrawerLayout
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.Socket
import java.net.URL
import java.util.Locale

class MainActivity : AppCompatActivity() {

    private lateinit var drawerLayout: DrawerLayout
    private lateinit var viewTerminal: LinearLayout
    private lateinit var viewEditor: LinearLayout
    private lateinit var viewStorage: LinearLayout
    private lateinit var viewPlugins: LinearLayout
    private lateinit var viewSettings: LinearLayout

    // Terminal views
    private lateinit var windowFrame: LinearLayout
    private lateinit var titleBarText: TextView
    private lateinit var permissionBanner: LinearLayout
    private lateinit var consoleScroll: ScrollView
    private lateinit var consoleOutput: TextView
    private lateinit var promptLabel: TextView
    private lateinit var commandInput: EditText

    // Editor views
    private lateinit var editorFileName: TextView
    private lateinit var editorExplorer: LinearLayout
    private lateinit var editorExplorerList: LinearLayout
    private lateinit var editorLineNumbers: TextView
    private lateinit var editorInput: EditText
    private lateinit var editorStatusText: TextView
    private lateinit var editorBottomPanel: LinearLayout
    private lateinit var panelOutputView: ScrollView
    private lateinit var panelTerminalView: LinearLayout
    private lateinit var panelPluginsView: ScrollView
    private lateinit var editorOutputText: TextView
    private lateinit var editorTermScroll: ScrollView
    private lateinit var editorTermOutput: TextView
    private lateinit var editorTermInput: EditText
    private lateinit var editorPluginsQuickList: LinearLayout
    private lateinit var tabPanelOutput: TextView
    private lateinit var tabPanelTerminal: TextView
    private lateinit var tabPanelPlugins: TextView

    // Storage & Plugins views
    private lateinit var storagePathText: TextView
    private lateinit var storageListContainer: LinearLayout
    private lateinit var pluginsListContainer: LinearLayout

    private lateinit var pluginManager: PluginManager
    private val history = mutableListOf<String>()
    private var historyIndex = -1
    @Volatile private var isCommandRunning = false
    @Volatile private var activeWorker: Thread? = null
    @Volatile private var commandCancelled = false
    private var pendingInputCallback: ((String) -> Unit)? = null
    private var fontSizeSp = 12f
    private var currentEditorFile: File? = null
    private var storageDir: File = Environment.getExternalStorageDirectory()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        pluginManager = PluginManager(this)
        bindViews()

        val prefs = getSharedPreferences("cmd_ide_settings", MODE_PRIVATE)
        fontSizeSp = prefs.getFloat("font_size", 12f)
        val savedBg = prefs.getString("theme_bg", "#0C0C0C") ?: "#0C0C0C"
        val savedFg = prefs.getString("theme_fg", "#CCCCCC") ?: "#CCCCCC"

        val cRoot = Environment.getExternalStorageDirectory().absolutePath
        val dRoot = (getExternalFilesDir(null) ?: filesDir).absolutePath
        storageDir = if (hasStorageAccess()) Environment.getExternalStorageDirectory() else filesDir

        NativeCmd.init(
            cRoot = cRoot,
            dRoot = dRoot,
            model = "${Build.MANUFACTURER} ${Build.MODEL}",
            androidVer = "${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})",
            hasStorage = hasStorageAccess()
        )

        applyTheme(savedBg, savedFg)
        applyFontSize(fontSizeSp)
        setupDrawer()
        setupTerminalListeners()
        setupEditorListeners()
        setupStorageListeners()
        setupPluginsListeners()
        setupSettingsListeners()
        updatePermissionUI()

        appendLine("Microsoft Windows [Version 10.0.28000.3614]")
        appendLine("(c) Microsoft Corporation. All rights reserved.\n")
        refreshPrompt()

        if (!hasStorageAccess()) {
            requestStoragePermission()
        }
        commandInput.requestFocus()
    }

    private fun bindViews() {
        drawerLayout = findViewById(R.id.drawerLayout)
        viewTerminal = findViewById(R.id.viewTerminal)
        viewEditor = findViewById(R.id.viewEditor)
        viewStorage = findViewById(R.id.viewStorage)
        viewPlugins = findViewById(R.id.viewPlugins)
        viewSettings = findViewById(R.id.viewSettings)

        windowFrame = findViewById(R.id.windowFrame)
        titleBarText = findViewById(R.id.titleBarText)
        permissionBanner = findViewById(R.id.permissionBanner)
        consoleScroll = findViewById(R.id.consoleScroll)
        consoleOutput = findViewById(R.id.consoleOutput)
        promptLabel = findViewById(R.id.promptLabel)
        commandInput = findViewById(R.id.commandInput)

        editorFileName = findViewById(R.id.editorFileName)
        editorExplorer = findViewById(R.id.editorExplorer)
        editorExplorerList = findViewById(R.id.editorExplorerList)
        editorLineNumbers = findViewById(R.id.editorLineNumbers)
        editorInput = findViewById(R.id.editorInput)
        editorStatusText = findViewById(R.id.editorStatusText)
        editorBottomPanel = findViewById(R.id.editorBottomPanel)
        panelOutputView = findViewById(R.id.panelOutputView)
        panelTerminalView = findViewById(R.id.panelTerminalView)
        panelPluginsView = findViewById(R.id.panelPluginsView)
        editorOutputText = findViewById(R.id.editorOutputText)
        editorTermScroll = findViewById(R.id.editorTermScroll)
        editorTermOutput = findViewById(R.id.editorTermOutput)
        editorTermInput = findViewById(R.id.editorTermInput)
        editorPluginsQuickList = findViewById(R.id.editorPluginsQuickList)
        tabPanelOutput = findViewById(R.id.tabPanelOutput)
        tabPanelTerminal = findViewById(R.id.tabPanelTerminal)
        tabPanelPlugins = findViewById(R.id.tabPanelPlugins)

        storagePathText = findViewById(R.id.storagePathText)
        storageListContainer = findViewById(R.id.storageListContainer)
        pluginsListContainer = findViewById(R.id.pluginsListContainer)
    }

    private fun setupDrawer() {
        val open: (View) -> Unit = { drawerLayout.openDrawer(GravityCompat.START) }
        findViewById<TextView>(R.id.btnOpenDrawer).setOnClickListener(open)
        findViewById<TextView>(R.id.btnEditorDrawer).setOnClickListener(open)
        findViewById<TextView>(R.id.btnStorageDrawer).setOnClickListener(open)
        findViewById<TextView>(R.id.btnPluginsDrawer).setOnClickListener(open)
        findViewById<TextView>(R.id.btnSettingsDrawer).setOnClickListener(open)

        findViewById<TextView>(R.id.navTerminal).setOnClickListener { switchScreen(viewTerminal) }
        findViewById<TextView>(R.id.navEditor).setOnClickListener {
            refreshEditorExplorer()
            refreshEditorQuickPlugins()
            switchScreen(viewEditor)
        }
        findViewById<TextView>(R.id.navStorage).setOnClickListener {
            refreshStorageList()
            switchScreen(viewStorage)
        }
        findViewById<TextView>(R.id.navPlugins).setOnClickListener {
            refreshPluginsList()
            switchScreen(viewPlugins)
        }
        findViewById<TextView>(R.id.navSettings).setOnClickListener { switchScreen(viewSettings) }
    }

    private fun switchScreen(target: View) {
        viewTerminal.visibility = if (target === viewTerminal) View.VISIBLE else View.GONE
        viewEditor.visibility = if (target === viewEditor) View.VISIBLE else View.GONE
        viewStorage.visibility = if (target === viewStorage) View.VISIBLE else View.GONE
        viewPlugins.visibility = if (target === viewPlugins) View.VISIBLE else View.GONE
        viewSettings.visibility = if (target === viewSettings) View.VISIBLE else View.GONE
        drawerLayout.closeDrawer(GravityCompat.START)
    }

    private fun setupTerminalListeners() {
        findViewById<TextView>(R.id.btnWinMin).setOnClickListener { moveTaskToBack(true) }
        findViewById<TextView>(R.id.btnWinClose).setOnClickListener { finish() }
        findViewById<TextView>(R.id.btnWinMax).setOnClickListener {
            val next = when (fontSizeSp) { 12f -> 14f; 14f -> 10.5f; else -> 12f }
            applyFontSize(next)
        }
        findViewById<TextView>(R.id.btnGrantPermission).setOnClickListener { requestStoragePermission() }

        consoleScroll.setOnClickListener {
            commandInput.requestFocus()
            val imm = getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager
            imm.showSoftInput(commandInput, InputMethodManager.SHOW_IMPLICIT)
        }
        commandInput.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_SEND ||
                actionId == EditorInfo.IME_ACTION_DONE ||
                (event != null && event.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)
            ) {
                submitCommand(); true
            } else false
        }
        findViewById<TextView>(R.id.qEnter).setOnClickListener { submitCommand() }
        findViewById<TextView>(R.id.qDir).setOnClickListener { runQuick("DIR") }
        findViewById<TextView>(R.id.qCdUp).setOnClickListener { runQuick("CD..") }
        findViewById<TextView>(R.id.qCls).setOnClickListener { runQuick("CLS") }
        findViewById<TextView>(R.id.qTab).setOnClickListener {
            val completed = NativeCmd.complete(commandInput.text.toString())
            commandInput.setText(completed)
            commandInput.setSelection(completed.length)
        }
        findViewById<TextView>(R.id.qCtrlC).setOnClickListener {
            if (isCommandRunning) {
                commandCancelled = true
                activeWorker?.interrupt()
                isCommandRunning = false
                appendLine("^C (interrupted)")
            } else {
                appendLine("${promptLabel.text}${commandInput.text}^C")
            }
            commandInput.setText("")
            pendingInputCallback = null
            refreshPrompt()
        }
        findViewById<TextView>(R.id.qUp).setOnClickListener {
            if (history.isNotEmpty()) {
                if (historyIndex < history.lastIndex) historyIndex++
                commandInput.setText(history[history.lastIndex - historyIndex])
                commandInput.setSelection(commandInput.text.length)
            }
        }
        findViewById<TextView>(R.id.qDown).setOnClickListener {
            if (historyIndex > 0) {
                historyIndex--
                commandInput.setText(history[history.lastIndex - historyIndex])
                commandInput.setSelection(commandInput.text.length)
            } else {
                historyIndex = -1
                commandInput.setText("")
            }
        }
    }

    private fun setupEditorListeners() {
        findViewById<TextView>(R.id.btnEditorFiles).setOnClickListener {
            editorExplorer.visibility = if (editorExplorer.visibility == View.VISIBLE) View.GONE else View.VISIBLE
            refreshEditorExplorer()
        }
        findViewById<TextView>(R.id.btnExplorerNew).setOnClickListener { showCreateFileDialog(storageDir) { openInEditor(it) } }
        findViewById<TextView>(R.id.btnEditorSave).setOnClickListener { saveCurrentEditorFile() }
        findViewById<TextView>(R.id.btnEditorRun).setOnClickListener { runCurrentEditorFile() }
        findViewById<TextView>(R.id.btnToggleBottomPanel).setOnClickListener {
            editorBottomPanel.visibility = if (editorBottomPanel.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        }

        tabPanelOutput.setOnClickListener { showEditorTab("OUTPUT") }
        tabPanelTerminal.setOnClickListener { showEditorTab("TERMINAL") }
        tabPanelPlugins.setOnClickListener {
            refreshEditorQuickPlugins()
            showEditorTab("PLUGINS")
        }

        editorInput.addTextChangedListener(object : TextWatcher {
            private var highlighting = false
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                if (highlighting) return
                val text = s?.toString() ?: ""
                val lines = text.count { it == '\n' } + 1
                editorLineNumbers.text = (1..lines).joinToString("\n")
                editorStatusText.text = "Ln $lines | ${text.length} chars | UTF-8"
                if (s != null && text.length <= 25000) {
                    highlighting = true
                    try {
                        applySyntaxHighlighting(s, currentEditorFile?.extension?.lowercase(Locale.ROOT) ?: "bat")
                    } finally {
                        highlighting = false
                    }
                }
            }
        })

        editorTermInput.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_SEND ||
                actionId == EditorInfo.IME_ACTION_DONE ||
                (event != null && event.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)
            ) {
                val cmd = editorTermInput.text.toString()
                editorTermInput.setText("")
                editorTermOutput.append("> $cmd\n")
                Thread {
                    val packet = try {
                        NativeCmd.exec(cmd)
                    } catch (e: Throwable) {
                        "Error: ${e.message}"
                    }
                    val out = packet.substringBefore('\u0001')
                    runOnUiThread {
                        if (out.isNotEmpty()) editorTermOutput.append("$out\n")
                        editorTermScroll.post { editorTermScroll.fullScroll(View.FOCUS_DOWN) }
                    }
                }.start()
                true
            } else false
        }
    }

    private fun showEditorTab(tab: String) {
        editorBottomPanel.visibility = View.VISIBLE
        panelOutputView.visibility = if (tab == "OUTPUT") View.VISIBLE else View.GONE
        panelTerminalView.visibility = if (tab == "TERMINAL") View.VISIBLE else View.GONE
        panelPluginsView.visibility = if (tab == "PLUGINS") View.VISIBLE else View.GONE
        tabPanelOutput.setTextColor(Color.parseColor(if (tab == "OUTPUT") "#FFFFFF" else "#8A8A8A"))
        tabPanelTerminal.setTextColor(Color.parseColor(if (tab == "TERMINAL") "#FFFFFF" else "#8A8A8A"))
        tabPanelPlugins.setTextColor(Color.parseColor(if (tab == "PLUGINS") "#FFFFFF" else "#8A8A8A"))
    }

    private fun openInEditor(file: File) {
        currentEditorFile = file
        editorFileName.text = file.name
        val content = try {
            if (file.length() > 256 * 1024) file.readText().take(65536) else file.readText()
        } catch (e: Exception) {
            "Gagal membuka file: ${e.message}"
        }
        editorInput.setText(content)
        switchScreen(viewEditor)
        refreshEditorExplorer()
    }

    private fun saveCurrentEditorFile(): Boolean {
        val f = currentEditorFile
        if (f == null) {
            showCreateFileDialog(storageDir) { created ->
                created.writeText(editorInput.text.toString())
                currentEditorFile = created
                editorFileName.text = created.name
                refreshEditorExplorer()
                Toast.makeText(this, "Disimpan: ${created.name}", Toast.LENGTH_SHORT).show()
            }
            return false
        }
        return try {
            f.writeText(editorInput.text.toString())
            Toast.makeText(this, "Disimpan: ${f.name}", Toast.LENGTH_SHORT).show()
            true
        } catch (e: Exception) {
            Toast.makeText(this, "Gagal simpan: ${e.message}", Toast.LENGTH_SHORT).show()
            false
        }
    }

    private fun runCurrentEditorFile() {
        val f = currentEditorFile
        if (f == null) {
            saveCurrentEditorFile()
            return
        }
        saveCurrentEditorFile()
        showEditorTab("OUTPUT")
        val cmd = if (f.extension.equals("sh", ignoreCase = true)) {
            "SH \"${f.absolutePath}\""
        } else {
            "CALL \"${f.absolutePath}\""
        }
        val out = NativeCmd.exec(cmd).substringBefore('\u0001')
        editorOutputText.text = "$ ${f.name}\n$out"
    }

    private fun refreshEditorExplorer() {
        editorExplorerList.removeAllViews()
        val files = storageDir.listFiles()
            ?.sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase(Locale.ROOT) }))
            ?: emptyList()
        for (f in files.take(60)) {
            val row = TextView(this).apply {
                text = if (f.isDirectory) "[${f.name}]" else f.name
                setTextColor(Color.parseColor(if (f.isDirectory) "#9CDCFE" else "#D4D4D4"))
                textSize = 11f
                typeface = android.graphics.Typeface.MONOSPACE
                setPadding(8, 10, 8, 10)
                setOnClickListener {
                    if (f.isDirectory) {
                        storageDir = f
                        refreshEditorExplorer()
                    } else {
                        openInEditor(f)
                    }
                }
            }
            editorExplorerList.addView(row)
        }
    }

    private fun refreshEditorQuickPlugins() {
        editorPluginsQuickList.removeAllViews()
        val plugins = pluginManager.listPlugins().filter { it.enabled }
        if (plugins.isEmpty()) {
            editorPluginsQuickList.addView(TextView(this).apply {
                text = "Belum ada plugin aktif."
                setTextColor(Color.parseColor("#8A8A8A"))
                typeface = android.graphics.Typeface.MONOSPACE
            })
            return
        }
        for (p in plugins) {
            val btn = TextView(this).apply {
                text = "RUN  ${p.file.name}"
                setTextColor(Color.parseColor("#FFFFFF"))
                setBackgroundColor(Color.parseColor("#2D2D2D"))
                textSize = 11.5f
                typeface = android.graphics.Typeface.MONOSPACE
                setPadding(16, 12, 16, 12)
                setOnClickListener {
                    showEditorTab("OUTPUT")
                    val cmd = if (p.ext == "sh") "SH \"${p.file.absolutePath}\"" else "CALL \"${p.file.absolutePath}\""
                    val out = NativeCmd.exec(cmd).substringBefore('\u0001')
                    editorOutputText.text = "[Plugin: ${p.file.name}]\n$out"
                }
            }
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 8 }
            editorPluginsQuickList.addView(btn, lp)
        }
    }

    private fun setupStorageListeners() {
        findViewById<TextView>(R.id.btnStorageUp).setOnClickListener {
            val parent = storageDir.parentFile
            if (parent != null && parent.canRead()) {
                storageDir = parent
                refreshStorageList()
            }
        }
        findViewById<TextView>(R.id.btnStorageNewFile).setOnClickListener {
            showCreateFileDialog(storageDir) { refreshStorageList() }
        }
    }

    private fun refreshStorageList() {
        storagePathText.text = storageDir.absolutePath
        storageListContainer.removeAllViews()
        val files = storageDir.listFiles()
            ?.sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase(Locale.ROOT) }))
            ?: emptyList()
        if (files.isEmpty()) {
            storageListContainer.addView(TextView(this).apply {
                text = "(Kosong atau butuh izin penyimpanan)"
                setTextColor(Color.parseColor("#8A8A8A"))
                typeface = android.graphics.Typeface.MONOSPACE
                setPadding(12, 20, 12, 20)
            })
            return
        }
        for (f in files) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setBackgroundColor(Color.parseColor("#252526"))
                setPadding(16, 14, 12, 14)
            }
            val nameView = TextView(this).apply {
                text = if (f.isDirectory) "[DIR] ${f.name}" else "${f.name} (${f.length()} B)"
                setTextColor(Color.parseColor(if (f.isDirectory) "#9CDCFE" else "#D4D4D4"))
                textSize = 12f
                typeface = android.graphics.Typeface.MONOSPACE
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
                setOnClickListener {
                    if (f.isDirectory) {
                        storageDir = f
                        refreshStorageList()
                    } else {
                        openInEditor(f)
                    }
                }
            }
            val renBtn = TextView(this).apply {
                text = "REN"
                setTextColor(Color.parseColor("#9CDCFE"))
                textSize = 10.5f
                typeface = android.graphics.Typeface.MONOSPACE
                setPadding(12, 8, 10, 8)
                setOnClickListener { showRenameDialog(f) }
            }
            val delBtn = TextView(this).apply {
                text = "HAPUS"
                setTextColor(Color.parseColor("#F48771"))
                textSize = 10.5f
                typeface = android.graphics.Typeface.MONOSPACE
                setPadding(10, 8, 8, 8)
                setOnClickListener {
                    AlertDialog.Builder(this@MainActivity)
                        .setTitle("Hapus ${f.name}?")
                        .setMessage("Tindakan ini tidak bisa dibatalkan.")
                        .setPositiveButton("Hapus") { _, _ ->
                            if (f.isDirectory) f.deleteRecursively() else f.delete()
                            refreshStorageList()
                        }
                        .setNegativeButton("Batal", null)
                        .show()
                }
            }
            nameView.setOnLongClickListener {
                val ext = f.extension.lowercase(Locale.ROOT)
                val opts = mutableListOf("Rename", "Salin Path", "Hapus")
                if (!f.isDirectory && ext in listOf("bat", "cmd", "sh")) {
                    opts.add(0, "Impor sebagai Plugin")
                }
                AlertDialog.Builder(this@MainActivity)
                    .setTitle(f.name)
                    .setItems(opts.toTypedArray()) { _, which ->
                        when (opts[which]) {
                            "Impor sebagai Plugin" -> {
                                val res = pluginManager.importFromFile(f)
                                Toast.makeText(
                                    this@MainActivity,
                                    if (res != null) "Plugin diimpor: ${res.name}" else "Gagal impor plugin",
                                    Toast.LENGTH_SHORT
                                ).show()
                            }
                            "Rename" -> showRenameDialog(f)
                            "Salin Path" -> {
                                val cm = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
                                cm.setPrimaryClip(ClipData.newPlainText("path", f.absolutePath))
                                Toast.makeText(this@MainActivity, "Path disalin", Toast.LENGTH_SHORT).show()
                            }
                            "Hapus" -> {
                                if (f.isDirectory) f.deleteRecursively() else f.delete()
                                refreshStorageList()
                            }
                        }
                    }
                    .show()
                true
            }
            row.addView(nameView)
            row.addView(renBtn)
            row.addView(delBtn)
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 6 }
            storageListContainer.addView(row, lp)
        }
    }

    private fun showRenameDialog(target: File) {
        val input = EditText(this).apply {
            setText(target.name)
            setSelection(target.name.length)
        }
        AlertDialog.Builder(this)
            .setTitle("Rename ${target.name}")
            .setView(input)
            .setPositiveButton("Simpan") { _, _ ->
                val newName = input.text.toString().trim()
                if (newName.isNotEmpty() && newName != target.name) {
                    val dest = File(target.parentFile, newName)
                    if (target.renameTo(dest)) {
                        refreshStorageList()
                    } else {
                        Toast.makeText(this, "Gagal rename file", Toast.LENGTH_SHORT).show()
                    }
                }
            }
            .setNegativeButton("Batal", null)
            .show()
    }

    private fun applySyntaxHighlighting(editable: Editable, ext: String) {
        val oldSpans = editable.getSpans(0, editable.length, ForegroundColorSpan::class.java)
        for (sp in oldSpans) editable.removeSpan(sp)
        val text = editable.toString()
        fun paint(regex: Regex, hex: String) {
            val color = Color.parseColor(hex)
            for (m in regex.findAll(text)) {
                editable.setSpan(
                    ForegroundColorSpan(color),
                    m.range.first,
                    m.range.last + 1,
                    Spannable.SPAN_EXCLUSIVE_EXCLUSIVE
                )
            }
        }
        if (ext == "sh" || ext == "py") {
            paint(Regex("#.*$", RegexOption.MULTILINE), "#6A9955")
            paint(Regex("\"[^\"]*\"|'[^']*'"), "#CE9178")
            paint(Regex("\\b(if|then|else|elif|fi|for|while|do|done|case|esac|echo|export|def|return|import|from)\\b"), "#569CD6")
            paint(Regex("\\$[A-Za-z_][A-Za-z0-9_]*|\\$\\{[^}]+\\}"), "#9CDCFE")
        } else {
            paint(Regex("(?i)^\\s*(REM\\b|::).*$", RegexOption.MULTILINE), "#6A9955")
            paint(Regex("(?m)^\\s*:[A-Za-z0-9_]+"), "#DCDCAA")
            paint(Regex("\"[^\"]*\""), "#CE9178")
            paint(Regex("(?i)\\b(ECHO|SET|SETLOCAL|ENDLOCAL|IF|ELSE|EXIST|DEFINED|EQU|NEQ|LSS|LEQ|GTR|GEQ|FOR|IN|DO|GOTO|CALL|EXIT|SHIFT|PAUSE|DIR|COPY|XCOPY|MOVE|DEL|MKDIR|RMDIR|CD|PUSHD|POPD|START|CURL|WGET|PING|CHOICE)\\b"), "#569CD6")
            paint(Regex("%[A-Za-z0-9_~:*=,]+%|![A-Za-z0-9_~:*=,]+!"), "#9CDCFE")
        }
    }

    private fun setupPluginsListeners() {
        findViewById<TextView>(R.id.btnAddPlugin).setOnClickListener { showAddPluginDialog() }
    }

    private fun refreshPluginsList() {
        pluginsListContainer.removeAllViews()
        val list = pluginManager.listPlugins()
        for (p in list) {
            val card = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundColor(Color.parseColor("#252526"))
                setPadding(18, 14, 18, 14)
            }
            val title = TextView(this).apply {
                text = "${p.name} (${p.file.name}) v${p.version}  [${if (p.enabled) "AKTIF" else "OFF"}]"
                setTextColor(Color.parseColor(if (p.enabled) "#D4D4D4" else "#7A7A7A"))
                textSize = 12f
                typeface = android.graphics.Typeface.MONOSPACE
            }
            card.addView(title)
            if (p.description.isNotBlank()) {
                card.addView(TextView(this).apply {
                    text = p.description
                    setTextColor(Color.parseColor("#8A8A8A"))
                    textSize = 10.5f
                    setPadding(0, 4, 0, 0)
                })
            }
            val actions = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, 12, 0, 0)
            }
            val btnRun = makeSmallBtn("RUN", "#007ACC") {
                openInEditor(p.file)
                showEditorTab("OUTPUT")
                val cmd = buildPluginRunCommand(p.file)
                if (cmd == null) {
                    editorOutputText.text = "[Plugin: ${p.file.name}]\nEkstensi .${p.ext} membutuhkan runtime terpisah (mis. PowerShell/Python/Node)."
                } else {
                    editorOutputText.text = "[Plugin: ${p.file.name}] Menjalankan...\n"
                    Thread {
                        val out = NativeCmd.exec(cmd).substringBefore('\u0001')
                        runOnUiThread {
                            editorOutputText.text = "[Plugin: ${p.file.name}]\n$out"
                        }
                    }.start()
                }
            }
            val btnEdit = makeSmallBtn("EDIT", "#333333") { openInEditor(p.file) }
            val btnExport = makeSmallBtn("EXPORT", "#2D4F3E") {
                val out = pluginManager.exportPluginTo(p, storageDir)
                Toast.makeText(
                    this,
                    if (out != null) "Diekspor ke: ${out.absolutePath}" else "Gagal ekspor",
                    Toast.LENGTH_SHORT
                ).show()
            }
            val btnToggle = makeSmallBtn(if (p.enabled) "OFF" else "ON", "#333333") {
                pluginManager.setEnabled(p.file.name, !p.enabled)
                refreshPluginsList()
            }
            val btnDel = makeSmallBtn("HAPUS", "#5A1D1D") {
                AlertDialog.Builder(this@MainActivity)
                    .setTitle("Hapus plugin ${p.file.name}?")
                    .setPositiveButton("Hapus") { _, _ ->
                        pluginManager.deletePlugin(p)
                        refreshPluginsList()
                    }
                    .setNegativeButton("Batal", null)
                    .show()
            }
            actions.addView(btnRun)
            actions.addView(btnEdit)
            actions.addView(btnExport)
            actions.addView(btnToggle)
            actions.addView(btnDel)
            card.addView(actions)
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 10 }
            pluginsListContainer.addView(card, lp)
        }
    }

    private fun makeSmallBtn(label: String, bgHex: String, onClick: () -> Unit): TextView {
        return TextView(this).apply {
            text = label
            setTextColor(Color.WHITE)
            setBackgroundColor(Color.parseColor(bgHex))
            textSize = 10.5f
            typeface = android.graphics.Typeface.MONOSPACE
            setPadding(16, 8, 16, 8)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { marginEnd = 8 }
            setOnClickListener { onClick() }
        }
    }

    private fun showAddPluginDialog() {
        val options = arrayOf(
            "Buat Plugin Baru (tulis kode)",
            "Install dari URL (HTTPS / GitHub Raw)",
            "Impor dari File Penyimpanan"
        )
        AlertDialog.Builder(this)
            .setTitle("Tambah / Install Plugin")
            .setItems(options) { _, which ->
                when (which) {
                    0 -> showManualPluginEditorDialog()
                    1 -> showInstallPluginUrlDialog()
                    2 -> {
                        switchScreen(viewStorage)
                        Toast.makeText(
                            this,
                            "Tekan lama file .bat/.cmd/.sh lalu pilih 'Impor sebagai Plugin'",
                            Toast.LENGTH_LONG
                        ).show()
                    }
                }
            }
            .setNegativeButton("Batal", null)
            .show()
    }

    private fun buildPluginRunCommand(file: File): String? {
        return when (file.extension.lowercase(Locale.ROOT)) {
            "bat", "cmd" -> "CALL \"${file.absolutePath}\""
            "sh" -> "SH \"${file.absolutePath}\""
            "py" -> "SH python3 \"${file.absolutePath}\" 2>/dev/null || python \"${file.absolutePath}\""
            "js" -> "SH node \"${file.absolutePath}\""
            else -> null
        }
    }

    private fun showManualPluginEditorDialog() {
        val tmpls = pluginManager.templates()
        val titles = tmpls.map { it.title }.toTypedArray()
        AlertDialog.Builder(this)
            .setTitle("Pilih Template Plugin")
            .setItems(titles) { _, which ->
                val t = tmpls[which]
                val f = pluginManager.addPlugin(t.defaultName, t.ext, t.code)
                refreshPluginsList()
                openInEditor(f)
                Toast.makeText(this, "Template dibuat: ${f.name} (edit & simpan)", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("Batal", null)
            .show()
    }

    private fun showInstallPluginUrlDialog() {
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(32, 20, 32, 10)
        }
        val urlInput = EditText(this).apply { hint = "https://raw.githubusercontent.com/.../script.bat" }
        val nameInput = EditText(this).apply { hint = "Nama file opsional (kosongkan = otomatis)" }
        box.addView(urlInput)
        box.addView(nameInput)
        AlertDialog.Builder(this)
            .setTitle("Install Plugin dari URL")
            .setView(box)
            .setPositiveButton("Install") { _, _ ->
                val url = urlInput.text.toString().trim()
                val customName = nameInput.text.toString().trim().ifEmpty { null }
                if (url.isNotEmpty()) {
                    Toast.makeText(this, "Mengunduh plugin...", Toast.LENGTH_SHORT).show()
                    Thread {
                        val res = pluginManager.installFromUrl(url, customName)
                        runOnUiThread {
                            res.onSuccess { f ->
                                Toast.makeText(this, "Terpasang: ${f.name}", Toast.LENGTH_SHORT).show()
                                refreshPluginsList()
                            }.onFailure { err ->
                                Toast.makeText(this, "Gagal: ${err.message}", Toast.LENGTH_LONG).show()
                            }
                        }
                    }.start()
                }
            }
            .setNegativeButton("Batal", null)
            .show()
    }

    private fun showCreateFileDialog(dir: File, onCreated: (File) -> Unit) {
        val input = EditText(this).apply { hint = "Nama file (misal: script.bat)" }
        AlertDialog.Builder(this)
            .setTitle("Buat File Baru")
            .setView(input)
            .setPositiveButton("Buat") { _, _ ->
                val name = input.text.toString().trim()
                if (name.isNotEmpty()) {
                    val f = File(dir, name)
                    if (!f.exists()) f.createNewFile()
                    onCreated(f)
                }
            }
            .setNegativeButton("Batal", null)
            .show()
    }

    private fun setupSettingsListeners() {
        findViewById<TextView>(R.id.setFontSmall).setOnClickListener { applyFontSize(10.5f) }
        findViewById<TextView>(R.id.setFontMed).setOnClickListener { applyFontSize(12f) }
        findViewById<TextView>(R.id.setFontLarge).setOnClickListener { applyFontSize(14f) }

        findViewById<TextView>(R.id.setThemeWin).setOnClickListener { applyTheme("#0C0C0C", "#CCCCCC") }
        findViewById<TextView>(R.id.setThemeVscode).setOnClickListener { applyTheme("#1E1E1E", "#D4D4D4") }
        findViewById<TextView>(R.id.setThemeGreen).setOnClickListener { applyTheme("#0C0C0C", "#16C60C") }
        findViewById<TextView>(R.id.setThemeBlue).setOnClickListener { applyTheme("#0037DA", "#F2F2F2") }
        findViewById<TextView>(R.id.setRequestStorage).setOnClickListener { requestStoragePermission() }
    }

    private fun applyFontSize(sp: Float) {
        fontSizeSp = sp
        consoleOutput.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        promptLabel.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        commandInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        editorInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        editorLineNumbers.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        getSharedPreferences("cmd_ide_settings", MODE_PRIVATE).edit().putFloat("font_size", sp).apply()
    }

    private fun applyTheme(bgHex: String, fgHex: String) {
        val bg = Color.parseColor(bgHex)
        val fg = Color.parseColor(fgHex)
        windowFrame.setBackgroundColor(bg)
        consoleScroll.setBackgroundColor(bg)
        consoleOutput.setTextColor(fg)
        promptLabel.setTextColor(fg)
        commandInput.setTextColor(fg)
        getSharedPreferences("cmd_ide_settings", MODE_PRIVATE).edit()
            .putString("theme_bg", bgHex)
            .putString("theme_fg", fgHex)
            .apply()
    }

    override fun onResume() {
        super.onResume()
        updatePermissionUI()
        if (hasStorageAccess()) {
            NativeCmd.refreshRoot(true)
            if (pendingInputCallback == null) refreshPrompt()
        }
    }

    private fun runQuick(cmd: String) {
        commandInput.setText(cmd)
        submitCommand()
    }

    private fun submitCommand() {
        val raw = commandInput.text.toString()
        commandInput.setText("")
        historyIndex = -1

        val cb = pendingInputCallback
        if (cb != null) {
            appendLine("${promptLabel.text}$raw")
            pendingInputCallback = null
            cb(raw)
            refreshPrompt()
            return
        }

        if (isDangerousCommand(raw)) {
            AlertDialog.Builder(this)
                .setTitle("Konfirmasi Perintah Berisiko")
                .setMessage("Perintah ini dapat menghapus banyak file atau mengubah izin:\n\n$raw")
                .setPositiveButton("Tetap Jalankan") { _, _ -> executeConfirmedCommand(raw) }
                .setNegativeButton("Batal") { _, _ ->
                    appendLine("[dibatalkan] $raw")
                    refreshPrompt()
                }
                .show()
            return
        }
        executeConfirmedCommand(raw)
    }

    private fun isDangerousCommand(raw: String): Boolean {
        val low = raw.trim().lowercase(Locale.ROOT)
        return low.contains("rm -rf") ||
            low.contains("rm -fr") ||
            low.contains("mkfs") ||
            low.contains("dd if=") ||
            low.contains("chmod -r 777") ||
            low.startsWith("del /s") ||
            low.startsWith("erase /s") ||
            low.startsWith("rd /s") ||
            low.startsWith("rmdir /s")
    }

    private fun executeConfirmedCommand(raw: String) {
        if (raw.isNotBlank()) history.add(raw.trim())
        val prompt = NativeCmd.getPrompt()
        if (NativeCmd.isEchoOn()) appendLine("$prompt$raw")

        if (isCommandRunning) {
            appendLine("[busy] Perintah sebelumnya masih berjalan. Tekan ^C untuk membatalkan.")
            return
        }
        isCommandRunning = true
        commandCancelled = false
        promptLabel.text = "[running...] "
        val worker = Thread {
            val packet = try {
                NativeCmd.exec(raw)
            } catch (e: Throwable) {
                "Engine error: ${e.message ?: e.javaClass.simpleName}"
            }
            runOnUiThread {
                val cancelled = commandCancelled
                isCommandRunning = false
                activeWorker = null
                if (cancelled) return@runOnUiThread
                val sep = packet.indexOf('\u0001')
                val outputText = if (sep == -1) packet else packet.substring(0, sep)
                val actionPart = if (sep == -1) "" else packet.substring(sep + 1)
                if (outputText.isNotEmpty()) appendLine(outputText)
                if (actionPart.isNotEmpty()) actionPart.split('\u0002').forEach { handleNativeAction(it) }
                if (pendingInputCallback == null) {
                    appendLine("")
                    refreshPrompt()
                }
                consoleScroll.post { consoleScroll.fullScroll(View.FOCUS_DOWN) }
            }
        }
        activeWorker = worker
        worker.start()
    }

    private fun handleNativeAction(action: String) {
        when {
            action == "CLS" -> consoleOutput.text = ""
            action == "EXIT" -> finish()
            action.startsWith("TITLE:") -> titleBarText.text = action.removePrefix("TITLE:")
            action.startsWith("COLOR:") -> {
                val parts = action.removePrefix("COLOR:").split(":")
                if (parts.size == 2) applyTheme(parts[0], parts[1])
            }
            action.startsWith("PAUSE:") -> {
                promptLabel.text = action.removePrefix("PAUSE:")
                pendingInputCallback = {}
            }
            action.startsWith("CHOICE:") -> {
                val parts = action.removePrefix("CHOICE:").split('|', limit = 3)
                if (parts.size == 3) {
                    val choices = parts[0]
                    val cs = parts[1] == "1"
                    val prompt = parts[2]
                    promptLabel.text = prompt
                    lateinit var askChoice: (String) -> Unit
                    askChoice = { value ->
                        val ch = value.trim().firstOrNull()
                        val idx = if (ch == null) -1 else {
                            if (cs) choices.indexOf(ch) else choices.lowercase(Locale.ROOT).indexOf(ch.lowercaseChar())
                        }
                        if (idx >= 0) {
                            NativeCmd.setVar("ERRORLEVEL", (idx + 1).toString())
                            appendLine("CHOICE -> ${choices[idx]} (ERRORLEVEL=${idx + 1})")
                        } else {
                            appendLine("Pilihan tidak valid. Gunakan salah satu dari: $choices")
                            promptLabel.text = prompt
                            pendingInputCallback = askChoice
                        }
                    }
                    pendingInputCallback = askChoice
                }
            }
            action.startsWith("INPUT:") -> {
                val payload = action.removePrefix("INPUT:")
                val colon = payload.indexOf(':')
                if (colon != -1) {
                    val key = payload.substring(0, colon)
                    val prompt = payload.substring(colon + 1)
                    promptLabel.text = prompt
                    pendingInputCallback = { value -> NativeCmd.setVar(key, value) }
                }
            }
            action.startsWith("CLIP:") -> {
                val cm = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("cmd", action.removePrefix("CLIP:")))
            }
            action.startsWith("VIEWER:") -> handleViewerAction(action.removePrefix("VIEWER:"))
            action.startsWith("PKG:") -> handlePkgAction(action.removePrefix("PKG:"))
            action.startsWith("FETCH:") -> fetchUrl(action.removePrefix("FETCH:"))
            action.startsWith("START:") -> launchTarget(action.removePrefix("START:"))
        }
    }

    private fun handleViewerAction(payload: String) {
        val bar = payload.indexOf('|')
        val sub = if (bar == -1) payload else payload.substring(0, bar)
        val arg = if (bar == -1) "" else payload.substring(bar + 1)
        when (sub) {
            "OPEN" -> {
                try {
                    val intent = Intent("com.cmdport.viewer.OPEN_DISPLAY").apply {
                        setPackage("com.cmdport.viewer")
                        putExtra("port", 7777)
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    startActivity(intent)
                } catch (_: Exception) {
                    appendLine("CMD Viewer (com.cmdport.viewer) belum terpasang. Install APK cmd-viewer terlebih dahulu.")
                }
            }
            "TEST" -> {
                Thread {
                    try {
                        Socket("127.0.0.1", 7777).use { sock ->
                            sock.soTimeout = 3000
                            val out = sock.getOutputStream().bufferedWriter()
                            val cmds = listOf(
                                "TITLE CMD Rust -> CMD Viewer (Connected)",
                                "SIZE 800 480",
                                "CLEAR #0C0C0C",
                                "RECT 40 40 720 400 #1E1E1E",
                                "RECT 60 60 680 60 #007ACC",
                                "TEXT 85 100 28 #FFFFFF CMD Rust Display Bridge Aktif!",
                                "CIRCLE 200 280 70 #13A10E",
                                "TEXT 310 270 22 #CCCCCC TCP 127.0.0.1:7777",
                                "TEXT 310 305 18 #9CDCFE Koneksi antar 2 aplikasi berhasil.",
                                "PRESENT"
                            )
                            for (c in cmds) {
                                out.write(c)
                                out.write("\n")
                            }
                            out.flush()
                        }
                        runOnUiThread { appendLine("Frame tes terkirim ke CMD Viewer (127.0.0.1:7777).") }
                    } catch (e: Exception) {
                        runOnUiThread {
                            appendLine("Gagal terhubung ke CMD Viewer:7777 (${e.message}). Jalankan DISPLAY OPEN dulu.")
                        }
                    }
                }.start()
            }
            "SEND" -> {
                Thread {
                    try {
                        Socket("127.0.0.1", 7777).use { sock ->
                            sock.soTimeout = 3000
                            val out = sock.getOutputStream().bufferedWriter()
                            out.write(arg)
                            out.write("\n")
                            out.write("PRESENT\n")
                            out.flush()
                        }
                        runOnUiThread { appendLine("Terkirim ke CMD Viewer: $arg") }
                    } catch (e: Exception) {
                        runOnUiThread {
                            appendLine("Gagal kirim ke CMD Viewer:7777 (${e.message}). Jalankan DISPLAY OPEN dulu.")
                        }
                    }
                }.start()
            }
        }
    }

    private fun handlePkgAction(payload: String) {
        val bar = payload.indexOf('|')
        val sub = if (bar == -1) payload else payload.substring(0, bar)
        val arg = if (bar == -1) "" else payload.substring(bar + 1)
        when (sub) {
            "LIST" -> {
                val plugins = pluginManager.listPlugins()
                if (plugins.isEmpty()) {
                    appendLine("Belum ada plugin terpasang.")
                } else {
                    appendLine("Plugin terpasang (${pluginManager.pluginsDir.absolutePath}):")
                    for (p in plugins) {
                        val st = if (p.enabled) "AKTIF" else "OFF"
                        appendLine("  - ${p.file.name} [$st] (${p.file.length()} B)")
                    }
                }
            }
            "INSTALL" -> {
                if (arg.startsWith("http://", true) || arg.startsWith("https://", true) || arg.contains(".")) {
                    val localFile = File(arg)
                    if (localFile.exists() && localFile.isFile) {
                        val imported = pluginManager.importFromFile(localFile)
                        appendLine(
                            if (imported != null) "Plugin terpasang dari file lokal: ${imported.name}"
                            else "Gagal: hanya file .bat, .cmd, atau .sh yang didukung."
                        )
                        refreshPluginsList()
                    } else {
                        Thread {
                            val res = pluginManager.installFromUrl(arg)
                            runOnUiThread {
                                res.onSuccess { f ->
                                    appendLine("Plugin terpasang: ${f.name} -> ${f.absolutePath}")
                                    refreshPluginsList()
                                }.onFailure { err ->
                                    appendLine("PKG INSTALL gagal: ${err.message}")
                                }
                                refreshPrompt()
                            }
                        }.start()
                    }
                } else {
                    appendLine("PKG INSTALL gagal: '$arg' bukan URL valid atau file lokal tidak ditemukan.")
                }
            }
            "REMOVE" -> {
                val target = pluginManager.findPlugin(arg)
                if (target != null && pluginManager.deletePlugin(target)) {
                    appendLine("Plugin dihapus: ${target.file.name}")
                    refreshPluginsList()
                } else {
                    appendLine("Plugin tidak ditemukan: $arg")
                }
            }
            "RUN" -> {
                val target = pluginManager.findPlugin(arg)
                if (target == null) {
                    appendLine("Plugin tidak ditemukan: $arg")
                } else if (!target.enabled) {
                    appendLine("Plugin '${target.file.name}' sedang nonaktif. Aktifkan di menu Plugins.")
                } else {
                    val cmd = buildPluginRunCommand(target.file) ?: "ECHO Ekstensi .${target.ext} butuh runtime terpisah."
                    Thread {
                        val out = NativeCmd.exec(cmd).substringBefore('\u0001')
                        runOnUiThread {
                            if (out.isNotEmpty()) appendLine(out)
                            refreshPrompt()
                        }
                    }.start()
                }
            }
        }
    }

    private fun fetchUrl(payload: String) {
        val bar = payload.indexOf('|')
        val urlStr = if (bar == -1) payload else payload.substring(0, bar)
        val savePath = if (bar == -1) "" else payload.substring(bar + 1)
        Thread {
            try {
                var currentUrl = urlStr
                var conn: HttpURLConnection
                var redirects = 0
                while (true) {
                    conn = (URL(currentUrl).openConnection() as HttpURLConnection).apply {
                        instanceFollowRedirects = true
                        connectTimeout = 15000
                        readTimeout = 25000
                        setRequestProperty("User-Agent", "Mozilla/5.0 (Android; CMD-Rust)")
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
                val stream = if (code in 200..299) conn.inputStream else (conn.errorStream ?: conn.inputStream)
                if (savePath.isNotEmpty() && code in 200..299) {
                    val outFile = File(savePath)
                    outFile.parentFile?.mkdirs()
                    var total = 0L
                    FileOutputStream(outFile).use { fos ->
                        val buf = ByteArray(8192)
                        while (true) {
                            val r = stream.read(buf)
                            if (r == -1) break
                            fos.write(buf, 0, r)
                            total += r
                        }
                    }
                    conn.disconnect()
                    runOnUiThread {
                        appendLine("Saved $total bytes -> $savePath (HTTP $code)")
                        refreshPrompt()
                    }
                } else {
                    val bytes = stream.readBytes()
                    conn.disconnect()
                    val text = String(bytes, Charsets.UTF_8)
                    val shown = if (text.length > 16384) text.substring(0, 16384) + "\n...[truncated]" else text
                    runOnUiThread {
                        appendLine("HTTP $code (${bytes.size} bytes):\n$shown")
                        refreshPrompt()
                    }
                }
            } catch (e: Exception) {
                runOnUiThread {
                    appendLine("CURL error: ${e.message ?: e.javaClass.simpleName}")
                    refreshPrompt()
                }
            }
        }.start()
    }

    private fun launchTarget(target: String) {
        try {
            val intent: Intent = if (target.startsWith("http://", true) || target.startsWith("https://", true)) {
                Intent(Intent.ACTION_VIEW, Uri.parse(target))
            } else {
                val f = File(target)
                if (!f.exists()) {
                    appendLine("The system cannot find the file specified: $target")
                    return
                }
                val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", f)
                val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(f.extension.lowercase(Locale.ROOT)) ?: "*/*"
                Intent(Intent.ACTION_VIEW).apply {
                    setDataAndType(uri, mime)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
            }
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            startActivity(intent)
        } catch (e: Exception) {
            appendLine("Cannot start '$target': ${e.message}")
        }
    }

    private fun appendLine(text: String) {
        val line = text + "\n"
        if (line.indexOf('\u001b') != -1) {
            consoleOutput.append(parseAnsi(line))
        } else {
            consoleOutput.append(line)
        }
        val editable = consoleOutput.editableText
        if (editable != null && editable.length > MAX_CONSOLE_CHARS) {
            editable.delete(0, editable.length - MAX_CONSOLE_CHARS)
        } else if (consoleOutput.text.length > MAX_CONSOLE_CHARS) {
            val s = consoleOutput.text
            consoleOutput.text = s.subSequence(s.length - MAX_CONSOLE_CHARS, s.length)
        }
        consoleScroll.post { consoleScroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun parseAnsi(input: String): SpannableStringBuilder {
        val ssb = SpannableStringBuilder()
        var currentColor: Int? = null
        var isBold = false
        var i = 0
        val n = input.length
        var segStart = 0
        fun flush(end: Int) {
            if (end <= segStart) return
            val startIdx = ssb.length
            ssb.append(input.substring(segStart, end))
            val endIdx = ssb.length
            currentColor?.let { c ->
                ssb.setSpan(ForegroundColorSpan(c), startIdx, endIdx, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            if (isBold) {
                ssb.setSpan(StyleSpan(Typeface.BOLD), startIdx, endIdx, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
        }
        while (i < n) {
            if (input[i] == '\u001b' && i + 1 < n && input[i + 1] == '[') {
                flush(i)
                var j = i + 2
                while (j < n && input[j] !in 'A'..'Z' && input[j] !in 'a'..'z') j++
                if (j < n && input[j] == 'm') {
                    val codes = input.substring(i + 2, j).split(';').mapNotNull { it.toIntOrNull() }
                    if (codes.isEmpty()) {
                        currentColor = null
                        isBold = false
                    } else {
                        for (code in codes) {
                            when (code) {
                                0 -> { currentColor = null; isBold = false }
                                1 -> isBold = true
                                22 -> isBold = false
                                30 -> currentColor = Color.parseColor("#0C0C0C")
                                31 -> currentColor = Color.parseColor("#C50F1F")
                                32 -> currentColor = Color.parseColor("#13A10E")
                                33 -> currentColor = Color.parseColor("#C19C00")
                                34 -> currentColor = Color.parseColor("#0037DA")
                                35 -> currentColor = Color.parseColor("#881798")
                                36 -> currentColor = Color.parseColor("#3A96DD")
                                37 -> currentColor = Color.parseColor("#CCCCCC")
                                39 -> currentColor = null
                                90 -> currentColor = Color.parseColor("#767676")
                                91 -> currentColor = Color.parseColor("#E74856")
                                92 -> currentColor = Color.parseColor("#16C60C")
                                93 -> currentColor = Color.parseColor("#F9F1A5")
                                94 -> currentColor = Color.parseColor("#3B78FF")
                                95 -> currentColor = Color.parseColor("#B4009E")
                                96 -> currentColor = Color.parseColor("#61D6D6")
                                97 -> currentColor = Color.parseColor("#F2F2F2")
                            }
                        }
                    }
                }
                i = j + 1
                segStart = i
            } else {
                i++
            }
        }
        flush(n)
        return ssb
    }

    private fun refreshPrompt() {
        promptLabel.text = NativeCmd.getPrompt()
    }

    private fun hasStorageAccess(): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            val r = ContextCompat.checkSelfPermission(this, Manifest.permission.READ_EXTERNAL_STORAGE)
            val w = ContextCompat.checkSelfPermission(this, Manifest.permission.WRITE_EXTERNAL_STORAGE)
            r == PackageManager.PERMISSION_GRANTED && w == PackageManager.PERMISSION_GRANTED
        }
    }

    private fun requestStoragePermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                    data = Uri.parse("package:$packageName")
                })
            } catch (_: Exception) {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE),
                REQ_STORAGE
            )
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_STORAGE) {
            updatePermissionUI()
            if (hasStorageAccess()) {
                storageDir = Environment.getExternalStorageDirectory()
                NativeCmd.refreshRoot(true)
                if (pendingInputCallback == null) refreshPrompt()
            }
        }
    }

    private fun updatePermissionUI() {
        permissionBanner.visibility = if (hasStorageAccess()) View.GONE else View.VISIBLE
    }

    companion object {
        private const val REQ_STORAGE = 1001
        private const val MAX_CONSOLE_CHARS = 120000
    }
}
