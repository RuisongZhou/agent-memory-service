package com.kylinos.ai.memory

import com.kylinos.ai.capability.contract.ErrorCodes
import com.kylinos.ai.capability.contract.Execution
import com.kylinos.ai.capability.contract.RetryPolicy
import com.kylinos.ai.capability.service.CapabilityCall
import com.kylinos.ai.capability.service.CapabilityService
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * Offers part of the memory store to Agents through the Runtime: the current project and
 * global records. Other projects, deletion and purging stay with [AgentMemoryService].
 */
class RuntimeMemoryService : CapabilityService() {
    override fun onInvoke(call: CapabilityCall) {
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
            "INVALID" -> call.fail(ErrorCodes.INVALID_REQUEST, invalidRequest(call.capability.id), Execution.NOT_STARTED)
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
