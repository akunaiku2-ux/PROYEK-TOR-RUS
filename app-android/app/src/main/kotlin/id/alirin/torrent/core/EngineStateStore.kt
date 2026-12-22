package id.alirin.torrent.core

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Holds the throttled live engine snapshot as a [StateFlow]. The gateway pushes updates
 * at most a few times per second; UI collects this flow and never blocks on the engine.
 */
class EngineStateStore(
    private val scope: CoroutineScope,
) {
    private val _state = MutableStateFlow(EngineState())
    val state: StateFlow<EngineState> = _state.asStateFlow()

    fun publish(update: EngineState) {
        scope.launch { _state.emit(update) }
    }

    fun mutate(transform: (EngineState) -> EngineState) {
        scope.launch { _state.emit(transform(_state.value)) }
    }
}
