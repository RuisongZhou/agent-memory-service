use super::*;
use jni::{
    objects::{JClass, JString},
    sys::jstring,
    JNIEnv,
};
use std::sync::Mutex;
static DB: Mutex<Option<Store>> = Mutex::new(None);

#[no_mangle]
pub extern "system" fn Java_dev_moss_memory_MemoryEngine_runNative(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
    input: JString,
    manager: jni::sys::jboolean,
    fd: i32,
) -> jstring {
    let mut execute = || -> Result<Value> {
        let mut db = DB.lock().unwrap();
        if db.is_none() {
            let path: String = env.get_string(&path)?.into();
            *db = Some(Store::open(&path)?);
        }
        let raw: String = env.get_string(&input)?.into();
        let store = db.as_mut().unwrap();
        if manager != 0 {
            use std::os::fd::BorrowedFd;
            let file = if fd >= 0 {
                Some(
                    unsafe { BorrowedFd::borrow_raw(fd) }
                        .try_clone_to_owned()?
                        .into(),
                )
            } else {
                None
            };
            store.manage(&raw, file)
        } else {
            store.handle(&raw)
        }
    };
    let value = execute().unwrap_or_else(|e| {
        let msg = e.to_string();
        let code = match msg.as_str() {
            "INVALID" | "CONFLICT" | "NOT_FOUND" | "IDEMPOTENCY_CONFLICT" => msg.as_str(),
            "BACKUP_LIMIT" | "BACKUP_CORRUPT" | "BACKUP_VERSION" | "BACKUP_FORMAT"
            | "BACKUP_CHANGED" => msg.as_str(),
            _ => "STORAGE",
        };
        json!({"error":code,"conflict":code=="CONFLICT"})
    });
    env.new_string(value.to_string())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_dev_moss_memory_MemoryEngine_releaseNative(_: JNIEnv, _: JClass) {
    *DB.lock().unwrap() = None;
    unsafe {
        extern "C" {
            fn mallopt(param: i32, value: i32) -> i32;
        }
        mallopt(-101, 0); // Bionic M_PURGE
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_moss_memory_MemoryEngine_flushNative(_: JNIEnv, _: JClass) {
    #[cfg(native_zvec)]
    if let Some(db) = DB.lock().unwrap().as_mut() {
        db.flush_indexes()
    }
}
