package id.alirin.torrent.ui.navigation

import androidx.compose.runtime.Immutable
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.List
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import id.alirin.torrent.R
import id.alirin.torrent.ui.screens.add.AddSheet
import id.alirin.torrent.ui.screens.detail.TorrentDetailScreen
import id.alirin.torrent.ui.screens.home.HomeScreen
import id.alirin.torrent.ui.screens.library.LibraryScreen
import id.alirin.torrent.ui.screens.network.NetworkDiagScreen
import id.alirin.torrent.ui.screens.onboarding.OnboardingScreen
import id.alirin.torrent.ui.screens.permissions.PermissionsScreen
import id.alirin.torrent.ui.screens.player.PlayerScreen
import id.alirin.torrent.ui.screens.rss.RssScreen
import id.alirin.torrent.ui.screens.settings.SettingsScreen
import id.alirin.torrent.ui.screens.storage.StorageCleanerScreen

@Immutable
private data class BarItem(val route: String, val icon: ImageVector, val labelRes: Int)

private val barItems = listOf(
    BarItem(Routes.HOME, Icons.Filled.Home, R.string.filter_all),
    BarItem(Routes.LIBRARY, Icons.Filled.Star, R.string.library_completed),
    BarItem(Routes.RSS, Icons.Filled.List, R.string.rss_title),
    BarItem(Routes.STORAGE, Icons.Filled.Warning, R.string.storage_title),
    BarItem(Routes.SETTINGS, Icons.Filled.Settings, R.string.settings_behavior),
)

@Composable
fun AppNavHost(
    startDestination: String,
    onOpenPermissions: () -> Unit,
) {
    val navController = rememberNavController()
    val backStack by navController.currentBackStackEntryAsState()
    val currentRoute = backStack?.destination?.route
    val showBar = currentRoute in Routes.bottomBar

    Scaffold(
        bottomBar = {
            if (showBar) {
                NavigationBar {
                    barItems.forEach { item ->
                        NavigationBarItem(
                            selected = currentRoute == item.route,
                            onClick = {
                                navController.navigate(item.route) {
                                    popUpTo(navController.graph.findStartDestination().id) {
                                        saveState = true
                                    }
                                    launchSingleTop = true
                                    restoreState = true
                                }
                            },
                            icon = { Icon(item.icon, contentDescription = null) },
                            label = { Text(stringResource(item.labelRes)) },
                        )
                    }
                }
            }
        }
    ) { padding ->
        NavHost(
            navController = navController,
            startDestination = startDestination,
            modifier = Modifier.padding(padding),
        ) {
            composable(Routes.ONBOARDING) {
                OnboardingScreen(
                    onDone = {
                        navController.navigate(Routes.HOME) {
                            popUpTo(Routes.ONBOARDING) { inclusive = true }
                        }
                    },
                    onOpenPermissions = onOpenPermissions,
                )
            }
            composable(Routes.HOME) {
                HomeScreen(
                    onAdd = { navController.navigate(Routes.ADD) },
                    onOpenDetail = { id -> navController.navigate(Routes.detail(id)) },
                    onOpenSettings = { navController.navigate(Routes.SETTINGS) },
                )
            }
            composable(Routes.ADD) {
                AddSheet(
                    onDismiss = { navController.popBackStack() },
                    onStreamNow = { id, fileIndex ->
                        navController.navigate(Routes.player(id, fileIndex)) {
                            popUpTo(Routes.HOME)
                        }
                    },
                )
            }
            composable(Routes.LIBRARY) {
                LibraryScreen(onPlay = { id, fileIndex -> navController.navigate(Routes.player(id, fileIndex)) })
            }
            composable(Routes.RSS) { RssScreen() }
            composable(Routes.STORAGE) { StorageCleanerScreen() }
            composable(Routes.NETWORK) { NetworkDiagScreen() }
            composable(Routes.PERMISSIONS) {
                PermissionsScreen(onBack = { navController.popBackStack() })
            }
            composable(Routes.SETTINGS) {
                SettingsScreen(
                    onOpenNetwork = { navController.navigate(Routes.NETWORK) },
                    onOpenPermissions = onOpenPermissions,
                )
            }
            composable(Routes.DETAIL) { entry ->
                TorrentDetailScreen(
                    torrentId = entry.arguments?.getString("torrentId").orEmpty(),
                    onBack = { navController.popBackStack() },
                    onPlay = { id, fileIndex -> navController.navigate(Routes.player(id, fileIndex)) },
                )
            }
            composable(Routes.PLAYER) { entry ->
                PlayerScreen(
                    torrentId = entry.arguments?.getString("torrentId").orEmpty(),
                    fileIndex = entry.arguments?.getString("fileIndex")?.toIntOrNull() ?: 0,
                    onBack = { navController.popBackStack() },
                )
            }
        }
    }
}
