package dev.moss.memory

import dev.moss.runtime.contract.ErrorCodes
import dev.moss.runtime.contract.Execution
import dev.moss.runtime.contract.RetryPolicy
import dev.moss.runtime.service.AgentCall
import dev.moss.runtime.service.AgentService
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Offers part of the memory store to Agents through the AgentRuntimeService: the current project and
 * global records. Other projects, deletion and purging stay with [AgentMemoryService].
 */
class RuntimeMemoryService : AgentService() {
    override fun onInvoke(call: AgentCall) {
        val request = try {
            coreRequest(
                call.capability.id, call.payload.jsonObject,
                call.callerId, call.sessionId, call.projectId, call.idempotencyKey,
            )
        } catch (e: IllegalArgumentException) {
            call.fail(ErrorCodes.INVALID_REQUEST, e.message, Execution.NOT_STARTED)
            return
        }
        val writes = call.capability.retryPolicy != RetryPolicy.READ_ONLY
        val source = runtimeContext(
            call.callerId, call.sessionId, call.projectId,
            call.callerName, call.callerPackageName, call.callerNameSelfReported,
        )
        val reply = Json.parseToJsonElement(MemoryEngine.run(this, request.toString(), writes, source.toString())).jsonObject
        when (val error = reply["error"]?.jsonPrimitive?.content) {
            null -> call.complete(reply)
            "INVALID" -> call.fail(ErrorCodes.INVALID_REQUEST, "a value is outside the limits of the memory store", Execution.NOT_STARTED)
            // A failed commit may still have reached the disk.
            "STORAGE" -> call.fail(error, "the memory store failed")
            else -> call.fail(error, MESSAGES[error], Execution.NOT_STARTED)
        }
    }

    @Suppress("OVERRIDE_DEPRECATION")
    override fun onLowMemory() = MemoryEngine.trim()

    override fun onTrimMemory(level: Int) = MemoryEngine.trim()

    override fun onDestroy() {
        MemoryEngine.trim()
        super.onDestroy()
    }

    private companion object {
        val MESSAGES = mapOf(
            "CONFLICT" to "the record is missing in this scope, has another revision, or its text already exists",
            "NOT_FOUND" to "the record does not exist in this scope",
            "IDEMPOTENCY_CONFLICT" to "the idempotency key was used with other content",
        )
    }
}
