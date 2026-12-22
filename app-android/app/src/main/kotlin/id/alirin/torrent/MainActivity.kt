package id.alirin.torrent

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import id.alirin.torrent.core.AppStateHolder
import id.alirin.torrent.ui.navigation.AppNavHost
import id.alirin.torrent.ui.navigation.Routes
import id.alirin.torrent.ui.screens.home.HomeViewModel
import id.alirin.torrent.ui.theme.AlirinTheme
import kotlinx.coroutines.launch

/**
 * Edge-to-edge single activity: magnet/.torrent/SEND intent handling, PiP support
 * and the Compose navigation host. Handles external add intents transparently.
 */
class MainActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val startDestination = Routes.HOME
        setContent {
            AlirinTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    AppNavHost(
                        startDestination = startDestination,
                        onOpenPermissions = {
                            startActivity(Intent(this, MainActivity::class.java).apply {
                                data = Uri.parse("alirin://permissions")
                            })
                        },
                    )
                }
            }
        }
        handleAddIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleAddIntent(intent)
    }

    private fun handleAddIntent(intent: Intent?) {
        if (intent == null) return
        val text: String? = when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)
            else -> null
        }
        val magnet = text?.trim()?.takeIf { HomeViewModel.isMagnetUri(it) } ?: return
        AppStateHolder.appScope.launch {
            runCatching {
                AppStateHolder.gateway.addMagnet(
                    magnet,
                    id.alirin.torrent.core.AddOptions(),
                )
            }
        }
    }
}
