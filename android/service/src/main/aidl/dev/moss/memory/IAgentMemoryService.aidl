package dev.moss.memory;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import dev.moss.memory.AuthCtx;
interface IAgentMemoryService {
    Bundle execute(in AuthCtx auth, String requestId, in Bundle payload);
    String manage(String input, in ParcelFileDescriptor file);
}
