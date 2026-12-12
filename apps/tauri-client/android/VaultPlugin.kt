package io.substore.vault

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.text.InputType
import android.util.Base64
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class KeyArgs { var create: Boolean = false }

@TauriPlugin
class VaultPlugin(private val activity: Activity) : Plugin(activity) {
    private val alias = "substore-vault-wrap-v1"

    private fun generateWrappingKey(strongBox: Boolean): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val builder = KeyGenParameterSpec.Builder(
            alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        if (strongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            builder.setIsStrongBoxBacked(true)
        }
        generator.init(builder.build())
        return generator.generateKey()
    }

    private fun createBestAvailableWrappingKey(): SecretKey {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P &&
            activity.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)
        ) {
            try {
                return generateWrappingKey(strongBox = true)
            } catch (_: Exception) {
                // Fall back to standard AndroidKeyStore (TEE or system Keystore)
            }
        }
        return generateWrappingKey(strongBox = false)
    }

    private fun isKeyHardwareBacked(wrappingKey: SecretKey): Boolean {
        return try {
            val info = SecretKeyFactory.getInstance(wrappingKey.algorithm, "AndroidKeyStore")
                .getKeySpec(wrappingKey, KeyInfo::class.java) as KeyInfo
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                info.securityLevel == KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT ||
                    info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX ||
                    info.securityLevel == KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE
            } else {
                @Suppress("DEPRECATION")
                info.isInsideSecureHardware
            }
        } catch (_: Exception) {
            false
        }
    }

    @Command
    @Synchronized
    fun deviceKey(invoke: Invoke) {
        val args = invoke.parseArgs(KeyArgs::class.java)
        try {
            val prefs = activity.applicationContext.getSharedPreferences(
                "vault-sealed-key",
                Context.MODE_PRIVATE
            )
            val saved = prefs.getString("envelope", null)
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val wrappingKey = (store.getKey(alias, null) as? SecretKey) ?: run {
                check(args.create && saved == null)
                createBestAvailableWrappingKey()
            }
            val hardwareBacked = isKeyHardwareBacked(wrappingKey)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            val data = if (saved == null) {
                check(args.create)
                cipher.init(Cipher.ENCRYPT_MODE, wrappingKey)
                val raw = ByteArray(32).apply { SecureRandom().nextBytes(this) }
                val sealed = cipher.iv + cipher.doFinal(raw)
                check(prefs.edit().putString("envelope", Base64.encodeToString(sealed, Base64.NO_WRAP)).commit())
                raw
            } else {
                val sealed = Base64.decode(saved, Base64.NO_WRAP)
                check(sealed.size == 60)
                cipher.init(Cipher.DECRYPT_MODE, wrappingKey, GCMParameterSpec(128, sealed, 0, 12))
                cipher.doFinal(sealed, 12, sealed.size - 12)
            }
            try {
                val key = JSONArray()
                data.forEach { key.put(it.toInt() and 255) }
                invoke.resolve(
                    JSObject().apply {
                        put("key", key)
                        put("hardwareBacked", hardwareBacked)
                    }
                )
            } finally { data.fill(0) }
        } catch (_: Exception) { invoke.reject("设备密钥库不可用") }
    }

    @Command
    fun promptEndpoint(invoke: Invoke) {
        activity.runOnUiThread {
            if (activity.isFinishing || activity.isDestroyed) {
                invoke.reject("窗口不可用")
                return@runOnUiThread
            }
            val density = activity.resources.displayMetrics.density
            val horizontalPad = (24 * density).toInt()
            val topPad = (12 * density).toInt()
            val field = EditText(activity).apply {
                inputType = InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_PASSWORD or
                    InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                isSingleLine = true
                hint = "完整后端地址（含密钥路径）"
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
                    imeOptions = imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                }
            }
            val container = FrameLayout(activity).apply {
                setPadding(horizontalPad, topPad, horizontalPad, 0)
                addView(
                    field,
                    FrameLayout.LayoutParams(
                        FrameLayout.LayoutParams.MATCH_PARENT,
                        FrameLayout.LayoutParams.WRAP_CONTENT
                    )
                )
            }
            val dialog = AlertDialog.Builder(activity)
                .setTitle("连接 Sub-Store 后端")
                .setView(container)
                .setPositiveButton("保存") { _, _ ->
                    val text = field.text.toString()
                    field.text.clear()
                    invoke.resolve(JSObject().apply { put("value", text) })
                }
                .setNegativeButton("取消") { _, _ -> invoke.reject("已取消") }
                .setOnCancelListener { invoke.reject("已取消") }
                .create()
            dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            dialog.show()
            dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
    }
}
