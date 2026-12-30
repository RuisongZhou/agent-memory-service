package com.kylinos.ai.memory

import com.kylinos.ai.capability.contract.RetryPolicy
import com.kylinos.ai.capability.service.DescriptorBuilder
import com.kylinos.ai.capability.service.JsonSchema
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class RuntimeCallTest {
    private val declaration = DescriptorBuilder.validate(File("src/main/assets"), "capability/service.json")

    private fun json(text: String): JsonObject = Json.parseToJsonElement(text).jsonObject

    private fun problem(capability: String, input: String) =
        JsonSchema(declaration.capabilities.single { it.id == capability }.inputSchema).firstProblem(json(input))

    private fun core(capability: String, input: String, project: String? = "a", session: String? = "s", key: String? = null): JsonObject {
        assertNull(problem(capability, input))
        return coreRequest(capability, json(input), "guest:1", session, project, key)
    }

    @Test
    fun provenanceIsSeparateFromPayloadAndKeepsTheCallingProject() {
        assertNotNull(problem("fact.search", """{"query":"x","limit":5,"callerId":"other"}"""))
        assertNotNull(problem("add", """{"category":"fact","text":"x","scope":"global","actor":{"kind":"manager"}}"""))
        assertEquals(json("""{"actor":{"caller":"agent:a","kind":"agent","session":"session"},"project":"project"}"""),
            runtimeContext("agent:a", "session", "project"))
        assertEquals(json("""{"actor":{"caller":"guest:1","kind":"runtime"},"project":""}"""),
            runtimeContext("guest:1", null, null))
    }

    @Test
    fun callerMetadataOnlyEntersThePrivateContext() {
        val app = runtimeContext("agent:a", null, "project", "My Agent", "example.notes", true)
        assertEquals(json("""{"name":"My Agent","packageName":"example.notes","selfReported":true}"""),
            app["actor"]!!.jsonObject["app"])
        val unnamed = runtimeContext("android:u0:example.notes", null, null, packageName = "example.notes")
        assertEquals(json("""{"packageName":"example.notes","selfReported":false}"""),
            unnamed["actor"]!!.jsonObject["app"])
        assertNotNull(problem("add", """{"category":"fact","text":"x","scope":"global","callerName":"Fake"}"""))
    }

    @Test
    fun theDescriptorOffersOnlyTheAgreedCapabilities() {
        assertEquals(emptyList<Any>(), declaration.isolated.toList())
        assertEquals(
            mapOf(
                "instruction.list" to RetryPolicy.READ_ONLY,
                "fact.search" to RetryPolicy.READ_ONLY,
                "read" to RetryPolicy.READ_ONLY,
                "add" to RetryPolicy.UNSAFE,
                "update" to RetryPolicy.UNSAFE,
                "dialogue.record" to RetryPolicy.SAFE,
            ),
            declaration.capabilities.associate { it.id to it.retryPolicy },
        )
    }

    @Test
    fun noArgumentReachesAnotherProject() {
        assertNotNull(problem("fact.search", """{"query":"x","limit":5,"scope":"all"}"""))
        assertNotNull(problem("fact.search", """{"query":"x","limit":5,"scope":"project","target":"b"}"""))
        assertNotNull(problem("add", """{"scope":"project","category":"fact","text":"x","destination":"b"}"""))
        assertNotNull(problem("add", """{"scope":"project","category":"fact","text":"x","projectId":"b"}"""))
        assertNotNull(problem("instruction.list", """{"op":"purgeProject"}"""))
    }

    @Test
    fun theScopeSelectsTheCurrentProjectOrGlobal() {
        val add = """{"scope":"%s","category":"fact","text":"x"}"""
        assertEquals(json("""{"category":"fact","text":"x","op":"put","projectId":"a","sessionId":"s"}"""), core("add", add.format("project")))
        assertEquals(json("""{"category":"fact","text":"x","op":"put","projectId":"","sessionId":"s"}"""), core("add", add.format("global")))
        assertThrows(IllegalArgumentException::class.java) { core("add", add.format("project"), project = null) }

        val search = """{"query":"x","limit":5,"scope":"project"}"""
        assertEquals(json("""{"query":"x","limit":5,"scope":"project","op":"search","projectId":"a","sessionId":"s"}"""), core("fact.search", search))
        assertThrows(IllegalArgumentException::class.java) { core("fact.search", search, project = null) }
    }

    @Test
    fun readRequiresANamedViewAndRecordRequiresAQuestion() {
        for (view in listOf("summary", "detail", "dialogue")) {
            val input = """{"uri":"mem://global/3","view":"$view"}"""
            assertEquals(JsonPrimitive(view), core("read", input)["view"])
        }
        assertNotNull(problem("read", """{"uri":"mem://global/3","view":1}"""))
        assertNotNull(problem("read", """{"uri":"mem://global/3","view":"full"}"""))
        assertNotNull(problem("read", """{"uri":"mem://global/3"}"""))
        assertNotNull(problem("dialogue.record", """{"answer":"a"}"""))
    }

    @Test
    fun invalidValuesNameTheRelevantFields() {
        assertTrue(invalidRequest("read").contains("uri"))
        assertTrue(invalidRequest("dialogue.record").contains("question and answer"))
    }

    @Test
    fun aGlobalUriIsReadFromAProject() {
        assertEquals(JsonPrimitive(""), core("read", """{"uri":"mem://global/3","view":"detail"}""")["projectId"])
        assertEquals(JsonPrimitive("a"), core("read", """{"uri":"mem://projects/b/3","view":"detail"}""")["projectId"])
    }

    @Test
    fun aDialogueNeedsASessionAndCarriesTheCallersKey() {
        val input = """{"question":"q","answer":"a"}"""
        assertEquals(
            json("""{"question":"q","answer":"a","op":"record","projectId":"a","sessionId":"s","idempotencyKey":"guest:1/k"}"""),
            core("dialogue.record", input, key = "k"),
        )
        assertThrows(IllegalArgumentException::class.java) { core("dialogue.record", input, session = null, key = "k") }
        assertEquals(JsonPrimitive("guest:1"), core("instruction.list", "{}", session = null)["sessionId"])
    }
}
