package id.alirin.torrent.ui.navigation

/** All navigation routes (string-based, predictive-back friendly). */
object Routes {
    const val ONBOARDING = "onboarding"
    const val HOME = "home"
    const val ADD = "add"
    const val LIBRARY = "library"
    const val RSS = "rss"
    const val STORAGE = "storage"
    const val SETTINGS = "settings"
    const val NETWORK = "network"
    const val PERMISSIONS = "permissions"

    const val DETAIL = "detail/{torrentId}"
    fun detail(torrentId: String) = "detail/$torrentId"

    const val PLAYER = "player/{torrentId}/{fileIndex}"
    fun player(torrentId: String, fileIndex: Int) = "player/$torrentId/$fileIndex"

    /** Bottom bar destinations (UI §7.2 strip). */
    val bottomBar = listOf(HOME, LIBRARY, RSS, STORAGE, SETTINGS)
}
