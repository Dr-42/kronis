package org.dr42.kronis

import android.app.Activity
import android.app.KeyguardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.net.URLEncoder
import java.util.concurrent.Executors

class MainActivity : TauriActivity() {
  private val widgetBridgeExecutor = Executors.newSingleThreadExecutor()
  @Volatile
  private var tauriWebView: WebView? = null
  @Volatile
  private var pendingChallengeNonce: String = ""

  companion object {
    private const val REQ_CONFIRM_DEVICE_CREDENTIAL = 4201

    @JvmStatic
    external fun nativeNotifyBiometricUnlocked(nonce: String): Boolean
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    tauriWebView = webView
    webView.addJavascriptInterface(KronisAndroidSecurityBridge(), "KronisAndroidSecurity")
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.parseColor("#0d0f14")),
      navigationBarStyle = SystemBarStyle.dark(Color.parseColor("#0d0f14"))
    )
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      insets
    }
    requestRuntimePermissionsIfNeeded()
    KronisDaemonService.ensureStarted(this)
    handleWidgetIntent(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleWidgetIntent(intent)
  }

  override fun onResume() {
    super.onResume()
    tauriWebView?.resumeTimers()
    KronisDaemonService.setUiForeground(true)
    if (KronisWidgetProvider.hasPlacedWidgets(this)) {
      KronisWidgetProvider.refreshAllWidgets(this)
    }
  }

  override fun onPause() {
    KronisDaemonService.setUiForeground(false)
    tauriWebView?.pauseTimers()
    super.onPause()
    if (KronisWidgetProvider.hasPlacedWidgets(this)) {
      KronisWidgetProvider.refreshAllWidgets(this)
    }
  }

  private fun handleWidgetIntent(intent: Intent?) {
    val action = intent?.getStringExtra(KronisWidgetProvider.EXTRA_ACTION) ?: return
    val suppliedSecret = intent.getStringExtra(KronisWidgetProvider.EXTRA_INTERNAL_SECRET) ?: ""
    val expectedSecret = KronisWidgetProvider.getOrCreateInternalAuthSecret(applicationContext)
    if (suppliedSecret.isEmpty() || suppliedSecret != expectedSecret) {
      intent.removeExtra(KronisWidgetProvider.EXTRA_ACTION)
      return
    }
    val label = intent.getStringExtra(KronisWidgetProvider.EXTRA_LABEL) ?: ""
    val infId = intent.getStringExtra(KronisWidgetProvider.EXTRA_INFERENCE_ID) ?: ""
    val accept = intent.getBooleanExtra(KronisWidgetProvider.EXTRA_ACCEPT, true)
    intent.removeExtra(KronisWidgetProvider.EXTRA_ACTION)

    val pathAndQuery = when (action) {
      "switch" -> if (label.isNotEmpty()) "/switch?label=${URLEncoder.encode(label, "UTF-8")}" else null
      "resolve" -> if (infId.isNotEmpty()) "/resolve?id=${URLEncoder.encode(infId, "UTF-8")}&accept=$accept" else null
      else -> null
    } ?: return

    val appCtx = applicationContext
    widgetBridgeExecutor.execute {
      for (attempt in 0 until 25) {
        if (KronisWidgetProvider.httpCall("POST", pathAndQuery) != null) {
          KronisWidgetProvider.refreshAllWidgets(appCtx)
          break
        }
        try {
          Thread.sleep(200)
        } catch (_: InterruptedException) {
          break
        }
      }
    }
  }

  private fun requestRuntimePermissionsIfNeeded() {
    val perms = mutableListOf(
      "android.permission.ACCESS_COARSE_LOCATION",
      "android.permission.ACCESS_FINE_LOCATION"
    )
    if (Build.VERSION.SDK_INT >= 31) {
      perms.add("android.permission.BLUETOOTH_CONNECT")
    }
    if (Build.VERSION.SDK_INT >= 33) {
      perms.add("android.permission.POST_NOTIFICATIONS")
    }
    if (Build.VERSION.SDK_INT >= 36) {
      perms.add("android.permission.ACCESS_LOCAL_NETWORK")
    }
    if (Build.VERSION.SDK_INT >= 34) {
      perms.add("android.permission.health.READ_HEART_RATE")
      perms.add("android.permission.health.READ_SLEEP")
      perms.add("android.permission.health.READ_STEPS")
      perms.add("android.permission.health.READ_HEALTH_DATA_IN_BACKGROUND")
    }
    val missing = perms.filter {
      ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
    }
    if (missing.isNotEmpty()) {
      ActivityCompat.requestPermissions(this, missing.toTypedArray(), 4200)
    }
  }

  @Suppress("DEPRECATION")
  @Deprecated("Deprecated in Java")
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    super.onActivityResult(requestCode, resultCode, data)
    if (requestCode == REQ_CONFIRM_DEVICE_CREDENTIAL) {
      if (resultCode == Activity.RESULT_OK) {
        val ok = pendingChallengeNonce.isNotEmpty() && nativeNotifyBiometricUnlocked(pendingChallengeNonce)
        pendingChallengeNonce = ""
        notifyWebBiometricResult(ok, if (ok) "" else "Challenge verification failed")
      } else {
        pendingChallengeNonce = ""
        notifyWebBiometricResult(false, "Device authentication canceled")
      }
    }
  }

  private fun isNativeBiometricsAvailable(): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      val bm = getSystemService(BiometricManager::class.java) ?: return false
      val res = bm.canAuthenticate(
        BiometricManager.Authenticators.BIOMETRIC_STRONG or
          BiometricManager.Authenticators.BIOMETRIC_WEAK or
          BiometricManager.Authenticators.DEVICE_CREDENTIAL
      )
      return res == BiometricManager.BIOMETRIC_SUCCESS
    }
    val km = getSystemService(KeyguardManager::class.java) ?: return false
    return km.isDeviceSecure
  }

  private fun triggerNativeBiometricPrompt(reason: String, challengeNonce: String) {
    val cleanReason = reason.ifBlank { "Unlock Kronis" }
    val nonce = challengeNonce.trim()
    if (nonce.isEmpty()) {
      notifyWebBiometricResult(false, "Missing biometric challenge nonce")
      return
    }
    pendingChallengeNonce = nonce
    runOnUiThread {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val builder = BiometricPrompt.Builder(this)
          .setTitle("Unlock Kronis")
          .setSubtitle(cleanReason)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
          builder.setAllowedAuthenticators(
            BiometricManager.Authenticators.BIOMETRIC_STRONG or
              BiometricManager.Authenticators.BIOMETRIC_WEAK or
              BiometricManager.Authenticators.DEVICE_CREDENTIAL
          )
        } else {
          @Suppress("DEPRECATION")
          builder.setDeviceCredentialAllowed(true)
        }
        val prompt = builder.build()
        val signal = CancellationSignal()
        prompt.authenticate(
          signal,
          mainExecutor,
          object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
              super.onAuthenticationSucceeded(result)
              val verified = nativeNotifyBiometricUnlocked(nonce)
              pendingChallengeNonce = ""
              notifyWebBiometricResult(verified, if (verified) "" else "Challenge verification failed")
            }

            override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
              super.onAuthenticationError(errorCode, errString)
              pendingChallengeNonce = ""
              notifyWebBiometricResult(false, errString.toString())
            }

            override fun onAuthenticationFailed() {
              super.onAuthenticationFailed()
              // Prompt remains active for retry; do not prematurely unlock or cancel UI state.
            }
          }
        )
        return@runOnUiThread
      }

      val km = getSystemService(KeyguardManager::class.java)
      @Suppress("DEPRECATION")
      val confirmIntent = km?.createConfirmDeviceCredentialIntent("Unlock Kronis", cleanReason)
      if (confirmIntent != null) {
        @Suppress("DEPRECATION")
        startActivityForResult(confirmIntent, REQ_CONFIRM_DEVICE_CREDENTIAL)
      } else {
        pendingChallengeNonce = ""
        notifyWebBiometricResult(false, "Device lock screen is not set up")
      }
    }
  }

  private fun notifyWebBiometricResult(ok: Boolean, errMsg: String) {
    val webView = tauriWebView ?: return
    val quotedErr = org.json.JSONObject.quote(errMsg)
    webView.post {
      webView.evaluateJavascript(
        "window.__onKronisAndroidBiometricResult && window.__onKronisAndroidBiometricResult($ok, $quotedErr)",
        null
      )
    }
  }

  private fun isTrustedWebOrigin(url: String?): Boolean {
    if (url.isNullOrBlank()) return false
    val lower = url.lowercase()
    return lower.startsWith("http://tauri.localhost") ||
      lower.startsWith("https://tauri.localhost") ||
      lower.startsWith("tauri://localhost") ||
      lower.startsWith("app://")
  }

  inner class KronisAndroidSecurityBridge {
    @JavascriptInterface
    fun isBiometricAvailable(): Boolean {
      var trusted = false
      val latch = java.util.concurrent.CountDownLatch(1)
      runOnUiThread {
        trusted = isTrustedWebOrigin(tauriWebView?.url)
        latch.countDown()
      }
      try {
        latch.await(1, java.util.concurrent.TimeUnit.SECONDS)
      } catch (_: InterruptedException) {
        return false
      }
      return if (trusted) isNativeBiometricsAvailable() else false
    }

    @JavascriptInterface
    fun promptBiometricUnlock(reason: String?, challengeNonce: String?) {
      runOnUiThread {
        if (!isTrustedWebOrigin(tauriWebView?.url)) {
          notifyWebBiometricResult(false, "Untrusted origin")
          return@runOnUiThread
        }
        triggerNativeBiometricPrompt(reason ?: "Unlock Kronis", challengeNonce ?: "")
      }
    }
  }
}
