package com.kylinos.ai.memory;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import com.kylinos.ai.memory.AuthCtx;
interface IMemoryService {
    Bundle execute(in AuthCtx auth, String requestId, in Bundle payload);
    String manage(String input, in ParcelFileDescriptor file);
}
