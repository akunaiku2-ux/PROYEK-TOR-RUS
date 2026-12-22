package id.alirin.torrent.platform

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow

enum class NetKind { WIFI, CELLULAR, OFFLINE }

data class NetworkSnapshot(val kind: NetKind, val metered: Boolean)

/** Emits a snapshot on every connectivity change; used by Home banners and NetworkDiag. */
class NetworkMonitor(context: Context) {

    private val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager

    fun snapshot(): NetworkSnapshot {
        val network = cm.activeNetwork ?: return NetworkSnapshot(NetKind.OFFLINE, metered = false)
        val caps = cm.getNetworkCapabilities(network) ?: return NetworkSnapshot(NetKind.OFFLINE, metered = false)
        val wifi = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
        val cellular = caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
        val metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
        val kind = when {
            wifi -> NetKind.WIFI
            cellular -> NetKind.CELLULAR
            else -> NetKind.OFFLINE
        }
        return NetworkSnapshot(kind, metered)
    }

    fun snapshots(): Flow<NetworkSnapshot> = callbackFlow {
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                trySend(snapshot())
            }

            override fun onLost(network: Network) {
                trySend(snapshot())
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                trySend(snapshot())
            }
        }
        val request = NetworkRequest.Builder().build()
        cm.registerNetworkCallback(request, callback)
        trySend(snapshot())
        awaitClose { cm.unregisterNetworkCallback(callback) }
    }
}
