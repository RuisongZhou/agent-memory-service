package dev.moss.memory;
import android.os.Bundle;
import dev.moss.memory.AuthCtx;
interface IAgentMemoryService {
    Bundle execute(in AuthCtx auth, String requestId, in Bundle payload);
}
