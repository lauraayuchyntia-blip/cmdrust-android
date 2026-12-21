package com.cmdport.android

import android.Manifest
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
import android.util.TypedValue
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.MimeTypeMap
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.File
import java.util.Locale

class MainActivity : AppCompatActivity() {

    private lateinit var windowFrame: LinearLayout
    private lateinit var titleBarText: TextView
    private lateinit var permissionBanner: LinearLayout
    private lateinit var consoleScroll: ScrollView
    private lateinit var consoleOutput: TextView
    private lateinit var promptLabel: TextView
    private lateinit var commandInput: EditText

    private val history = mutableListOf<String>()
    private var historyIndex = -1
    private var pendingInputCallback: ((String) -> Unit)? = null
    private var fontSizeSp = 12f

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        windowFrame = findViewById(R.id.windowFrame)
        titleBarText = findViewById(R.id.titleBarText)
        permissionBanner = findViewById(R.id.permissionBanner)
        consoleScroll = findViewById(R.id.consoleScroll)
        consoleOutput = findViewById(R.id.consoleOutput)
        promptLabel = findViewById(R.id.promptLabel)
        commandInput = findViewById(R.id.commandInput)

        val cRoot = Environment.getExternalStorageDirectory().absolutePath
        val dRoot = (getExternalFilesDir(null) ?: filesDir).absolutePath
        NativeCmd.init(
            cRoot = cRoot,
            dRoot = dRoot,
            model = "${Build.MANUFACTURER} ${Build.MODEL}",
            androidVer = "${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})",
            hasStorage = hasStorageAccess()
        )

        setupListeners()
        updatePermissionUI()

        appendLine("Microsoft Windows [Version 10.0.28000.3614]")
        appendLine("(c) Microsoft Corporation. All rights reserved.\n")
        refreshPrompt()

        if (!hasStorageAccess()) {
            requestStoragePermission()
        }
        commandInput.requestFocus()
    }

    override fun onResume() {
        super.onResume()
        updatePermissionUI()
        if (hasStorageAccess()) {
            NativeCmd.refreshRoot(true)
            if (pendingInputCallback == null) refreshPrompt()
        }
    }

    private fun setupListeners() {
        findViewById<TextView>(R.id.btnWinMin).setOnClickListener { moveTaskToBack(true) }
        findViewById<TextView>(R.id.btnWinClose).setOnClickListener { finish() }
        findViewById<TextView>(R.id.btnWinMax).setOnClickListener {
            fontSizeSp = when (fontSizeSp) {
                12f -> 14f
                14f -> 10.5f
                else -> 12f
            }
            consoleOutput.setTextSize(TypedValue.COMPLEX_UNIT_SP, fontSizeSp)
            promptLabel.setTextSize(TypedValue.COMPLEX_UNIT_SP, fontSizeSp)
            commandInput.setTextSize(TypedValue.COMPLEX_UNIT_SP, fontSizeSp)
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
                submitCommand()
                true
            } else {
                false
            }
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
            val prompt = promptLabel.text.toString()
            appendLine("$prompt${commandInput.text}^C")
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

        if (raw.isNotBlank()) history.add(raw.trim())
        val prompt = NativeCmd.getPrompt()
        if (NativeCmd.isEchoOn()) {
            appendLine("$prompt$raw")
        }

        val packet = NativeCmd.exec(raw)
        val sep = packet.indexOf('\u0001')
        val outputText = if (sep == -1) packet else packet.substring(0, sep)
        val actionPart = if (sep == -1) "" else packet.substring(sep + 1)

        if (outputText.isNotEmpty()) {
            appendLine(outputText)
        }
        if (actionPart.isNotEmpty()) {
            actionPart.split('\u0002').forEach { handleNativeAction(it) }
        }
        if (pendingInputCallback == null) {
            appendLine("")
            refreshPrompt()
        }
        consoleScroll.post { consoleScroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun handleNativeAction(action: String) {
        when {
            action == "CLS" -> consoleOutput.text = ""
            action == "EXIT" -> finish()
            action.startsWith("TITLE:") -> titleBarText.text = action.removePrefix("TITLE:")
            action.startsWith("COLOR:") -> {
                val parts = action.removePrefix("COLOR:").split(":")
                if (parts.size == 2) {
                    val bg = Color.parseColor(parts[0])
                    val fg = Color.parseColor(parts[1])
                    windowFrame.setBackgroundColor(bg)
                    consoleScroll.setBackgroundColor(bg)
                    consoleOutput.setTextColor(fg)
                    promptLabel.setTextColor(fg)
                    commandInput.setTextColor(fg)
                }
            }
            action.startsWith("PAUSE:") -> {
                promptLabel.text = action.removePrefix("PAUSE:")
                pendingInputCallback = {}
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
            action.startsWith("START:") -> launchTarget(action.removePrefix("START:"))
        }
    }

    private fun launchTarget(target: String) {
        try {
            val intent: Intent
            if (target.startsWith("http://", ignoreCase = true) || target.startsWith("https://", ignoreCase = true)) {
                intent = Intent(Intent.ACTION_VIEW, Uri.parse(target))
            } else {
                val f = File(target)
                val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", f)
                val ext = f.extension.lowercase(Locale.ROOT)
                val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
                intent = Intent(Intent.ACTION_VIEW).apply {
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
        consoleOutput.append(text + "\n")
        consoleScroll.post { consoleScroll.fullScroll(View.FOCUS_DOWN) }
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
                val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                    data = Uri.parse("package:$packageName")
                }
                startActivity(intent)
            } catch (_: Exception) {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(
                    Manifest.permission.READ_EXTERNAL_STORAGE,
                    Manifest.permission.WRITE_EXTERNAL_STORAGE
                ),
                REQ_STORAGE
            )
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_STORAGE) {
            updatePermissionUI()
            if (hasStorageAccess()) {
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
    }
}
