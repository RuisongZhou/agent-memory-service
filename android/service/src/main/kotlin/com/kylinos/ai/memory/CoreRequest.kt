package com.kylinos.ai.memory

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

private const val GLOBAL_ROOT = "mem://global/"

internal fun runtimeContext(
    caller: String, session: String?, project: String?,
    name: String? = null, packageName: String? = null, selfReported: Boolean = false,
) = buildJsonObject {
    put("project", project.orEmpty())
    put("actor", buildJsonObject {
        put("kind", if (caller.startsWith("agent:")) "agent" else "runtime")
        put("caller", caller)
        if (session != null) put("session", session)
        if (name != null || packageName != null) put("app", buildJsonObject {
            if (name != null) put("name", name)
            if (packageName != null) put("packageName", packageName)
            put("selfReported", selfReported)
        })
    })
}

/**
 * Translates a capability call into a request of the Rust core. [input] already matches the schema,
 * which has no field for another project. The project comes from the call context only.
 */
internal fun coreRequest(
    capabilityId: String,
    input: JsonObject,
    callerId: String,
    sessionId: String?,
    projectId: String?,
    idempotencyKey: String?,
): JsonObject {
    fun text(name: String) = input[name]?.jsonPrimitive?.content
    fun scoped(): String {
        if (text("scope") == "global") return ""
        return requireNotNull(projectId) { "the project scope needs a projectId" }
    }
    var project = projectId.orEmpty()
    var fields = input - "scope"
    val op = when (capabilityId) {
        "fact.search" -> {
            if (text("scope") == "project") scoped()
            fields = input
            "search"
        }
        "instruction.list" -> "instructions"
        "read" -> {
            if (text("uri")!!.startsWith(GLOBAL_ROOT)) project = ""
            "read"
        }
        "add", "update" -> {
            project = scoped()
            "put"
        }
        "dialogue.record" -> {
            requireNotNull(sessionId) { "a dialogue needs a sessionId" }
            "record"
        }
        else -> error("$capabilityId is declared but not implemented")
    }
    return buildJsonObject {
        fields.forEach { (name, value) -> put(name, value) }
        put("op", op)
        put("projectId", project)
        // Provenance of a record. Apps on the device may call without an Agent session.
        put("sessionId", sessionId ?: callerId)
        // The caller is part of the key, so callers cannot run into each other's keys.
        if (op == "record") put("idempotencyKey", "$callerId/$idempotencyKey")
    }
}

internal fun invalidRequest(capabilityId: String) = when (capabilityId) {
    "read" -> "use a uri returned by fact.search or instruction.list in the current project or global scope"
    "dialogue.record" -> "question and answer must each be nonblank and at most 8192 UTF-8 bytes; check the idempotency key and sessionId"
    "add", "update" -> "text must be nonblank and at most 4096 UTF-8 bytes; check the topic and revision"
    "fact.search" -> "query must be nonblank and at most 512 UTF-8 bytes"
    else -> "check the projectId and sessionId supplied with the call"
}
