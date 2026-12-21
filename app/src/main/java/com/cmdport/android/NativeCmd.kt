package com.cmdport.android

object NativeCmd {
    init {
        System.loadLibrary("cmd_engine")
    }

    external fun init(
        cRoot: String,
        dRoot: String,
        model: String,
        androidVer: String,
        hasStorage: Boolean
    )

    external fun exec(line: String): String
    external fun getPrompt(): String
    external fun isEchoOn(): Boolean
    external fun setVar(key: String, value: String)
    external fun complete(input: String): String
    external fun refreshRoot(hasStorage: Boolean)
}
