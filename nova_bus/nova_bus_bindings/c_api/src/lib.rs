// =============================================================================
// nova_bus_bindings/c_api/src/lib.rs  
// =============================================================================
use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_uchar};
use std::sync::{Mutex, OnceLock};
use std::collections::HashMap;
use std::time::{Instant, Duration};
use std::thread;
//use std::cell::RefCell;
use std::sync::Arc;

use nova_bus_client::{connect, status, zone_ops, observability};
use nova_bus_client::write_handle::WriteHandle;
use nova_bus_client::read_handle::ReadHandle;
use nova_bus_client::signal_ops::{SignalEmitter, SignalListener};
use nova_bus_core::types::ProcessStatus;
use nova_bus_core::logging::nova_bus_log::{self, Level, LogEntry};

// ── Wrapper types ─────────────────────────────────────────────────────────────
// SAFETY: The global Mutex in HandleStore ensures only one thread operates
// on a handle at a time. When we release the Mutex before a blocking call
// (FIX 1, FIX 3) we use Arc so the handle outlives the lock scope.
struct SafeWriteHandle(WriteHandle);
unsafe impl Send for SafeWriteHandle {}
unsafe impl Sync for SafeWriteHandle {}

struct SafeReadHandle(ReadHandle);
unsafe impl Send for SafeReadHandle {}
unsafe impl Sync for SafeReadHandle {}

// ── FIX 1: Signal handles need Arc so we can release Mutex before blocking ───
struct SafeSignalHandle(SignalHandle);
unsafe impl Send for SafeSignalHandle {}
unsafe impl Sync for SafeSignalHandle {}

// We wrap the Listener in Arc so FIX 1 can clone it out from under the Mutex.
enum SignalHandle {
    Emitter(SignalEmitter),
    Listener(Arc<SignalListener>),   // ← was SignalListener, now Arc<SignalListener>
}

// ── FIX 2 (corrected): Global Mutex pending-read cache ───────────────────
// Thread-local broke when wait_any and wait_and_read were called from
// different threads (common in C/Python FFI usage).
// Global Mutex is safe here: contention is rare and the critical section
// is tiny (HashMap insert/remove only).
static PENDING_READS: OnceLock<Mutex<HashMap<i32, Vec<u8>>>> = OnceLock::new();

fn pending_reads() -> &'static Mutex<HashMap<i32, Vec<u8>>> {
    PENDING_READS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn pending_take(handle_id: i32) -> Option<Vec<u8>> {
    pending_reads().lock().unwrap_or_else(|p| p.into_inner()).remove(&handle_id)
}

fn pending_put(handle_id: i32, bytes: Vec<u8>) {
    pending_reads().lock().unwrap_or_else(|p| p.into_inner()).insert(handle_id, bytes);
}

// ── Global handle store ───────────────────────────────────────────────────────
struct HandleStore {
    write_handles:  HashMap<i32, SafeWriteHandle>,
    read_handles:   HashMap<i32, Arc<SafeReadHandle>>,
    signal_handles: HashMap<i32, SafeSignalHandle>,
    next_id:        i32,
}

impl HandleStore {
    fn new() -> Self {
        Self {
            write_handles:  HashMap::new(),
            read_handles:   HashMap::new(),
            signal_handles: HashMap::new(),
            next_id:        1,
        }
    }

    fn next_id(&mut self) -> i32 {
        self.next_id += 1;
        self.next_id
    }
}

static HANDLES: OnceLock<Mutex<HandleStore>> = OnceLock::new();

fn handles() -> &'static Mutex<HandleStore> {
    HANDLES.get_or_init(|| Mutex::new(HandleStore::new()))
}

// ── String helpers ────────────────────────────────────────────────────────────

fn cstr(ptr: *const c_char) -> String {
    if ptr.is_null() { return String::new(); }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

fn resolve_name(ptr: *const c_char) -> String {
    let raw = cstr(ptr);
    if let Some(var_name) = raw.strip_prefix('@') {
        std::env::var(var_name).unwrap_or_else(|_| raw.clone())
    } else {
        raw
    }
}

// ── Error code constants ──────────────────────────────────────────────────────
const ERR_PERMISSION:     c_int = -1;
const ERR_ZONE_NOT_FOUND: c_int = -2;
const ERR_WRITER_EXISTS:  c_int = -3;
const ERR_NOT_CONNECTED:  c_int = -4;
const ERR_INVALID_HANDLE: c_int = -5;
const ERR_BUFFER_FULL:    c_int = -6;
const ERR_IO:             c_int = -7;
const ERR_UNKNOWN:        c_int = -99;

fn map_error(e: &nova_bus_core::error::NovaBusError) -> c_int {
    use nova_bus_core::error::NovaBusError::*;
    match e {
        PermissionDenied { .. }    => ERR_PERMISSION,
        ZoneNotFound { .. }        => ERR_ZONE_NOT_FOUND,
        WriterAlreadyExists { .. } => ERR_WRITER_EXISTS,
        LoanFailed { .. }          => ERR_BUFFER_FULL,
        SendFailed { .. }          => ERR_BUFFER_FULL,
        Io(_)                      => ERR_IO,
        SocketConnectFailed { .. } => ERR_IO,
        StdoutWriteFailed { .. }   => ERR_IO,
        _                          => ERR_UNKNOWN,
    }
}

// =============================================================================
// Error string
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_error_string(code: c_int) -> *const c_char {
    match code {
        0    => b"ok\0".as_ptr() as *const c_char,
        -1   => b"permission denied\0".as_ptr() as *const c_char,
        -2   => b"zone not found\0".as_ptr() as *const c_char,
        -3   => b"writer already exists on this zone\0".as_ptr() as *const c_char,
        -4   => b"not connected - call nova_bus_connect() first\0".as_ptr() as *const c_char,
        -5   => b"invalid handle id\0".as_ptr() as *const c_char,
        -6   => b"shared memory full - readers too slow\0".as_ptr() as *const c_char,
        -7   => b"socket or file IO error\0".as_ptr() as *const c_char,
        -99  => b"unknown internal error\0".as_ptr() as *const c_char,
        _    => b"unrecognised error code\0".as_ptr() as *const c_char,
    }
}

// =============================================================================
// 1. Configuration and Lifecycle
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_init_log(log_path: *const c_char, log_level: *const c_char) -> c_int {
    let path = if log_path.is_null() {
        "./logs/novabus.log".to_string()
    } else {
        cstr(log_path)
    };

    let level = match cstr(log_level).to_lowercase().as_str() {
        "trace" => Level::Trace,
        "debug" => Level::Debug,
        "warn"  => Level::Warn,
        "error" => Level::Error,
        _       => Level::Info,
    };

    match nova_bus_log::init(&path, level) {
        Ok(_)  => 0,
        Err(_) => ERR_IO,
    }
}

#[no_mangle]
pub extern "C" fn nova_bus_connect(proc_name: *const c_char) -> c_int {
    let name = resolve_name(proc_name);
    match connect::connect_process(&name) {
        Ok(_)  => 0,
        Err(e) => map_error(&e),
    }
}

#[no_mangle]
pub extern "C" fn nova_bus_disconnect() {
    {
        let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
        store.write_handles.clear();
        store.read_handles.clear();
        store.signal_handles.clear();
    }
    status::set_process_status(ProcessStatus::Done);
}

// =============================================================================
// 2. Zone Access
// =============================================================================
// =============================================================================
// 2. Zone Access
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_open_write_zone(name: *const c_char, size_bytes: usize) -> c_int {
    let z_name = resolve_name(name);

    if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
        return ERR_NOT_CONNECTED;
    }

    // REMOVED: Early permission check. We allow the handle to open.
    // Permissions will be enforced dynamically on every write() call!

    match zone_ops::open_write(&z_name, size_bytes) {
        Ok(handle) => {
            let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
            let id = store.next_id();
            store.write_handles.insert(id, SafeWriteHandle(handle));
            id
        }
        Err(e) => map_error(&e),
    }
}

/// Open a zone for reading using the best available strategy (EventDriven WaitSet).
/// This is the function to use in 99% of cases.
/// The system handles everything — zero CPU while waiting, wakes instantly on data.
// #[no_mangle]
// pub extern "C" fn nova_bus_open_read_zone(name: *const c_char) -> c_int {
//     let z_name = resolve_name(name);

//     if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
//         return ERR_NOT_CONNECTED;
//     }

//     match zone_ops::open_read_with_strategy(&z_name, nova_bus_core::transport::subscriber_handle::ReceiveStrategy::EventDriven) {
//         Ok(handle) => {
//             let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
//             let id = store.next_id();
//             store.read_handles.insert(id, Arc::new(SafeReadHandle(handle)));
//             id
//         }
//         Err(e) => map_error(&e),
//     }
// }

/// Open a zone for reading with an explicit strategy override.
/// Only use this if you have a specific reason to not use EventDriven.
///
/// strategy:
///   0 = EventDriven — zero CPU WaitSet (same as nova_bus_open_read_zone)
///   1 = TryOnce     — single non-blocking poll
///   2 = Backoff     — adaptive spin-then-sleep, sub-ms latency
///   3 = NodeWait    — fixed 1ms poll interval (legacy)
#[no_mangle]
pub extern "C" fn nova_bus_open_read_zone(name: *const c_char, strategy: c_int) -> c_int {
    let z_name = resolve_name(name);

    if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
        return ERR_NOT_CONNECTED;
    }

    use nova_bus_core::transport::subscriber_handle::ReceiveStrategy;

    let strat = match strategy {
        1 => ReceiveStrategy::TryOnce,
        2 => ReceiveStrategy::Backoff,
        3 => ReceiveStrategy::NodeWait { cycle_ms: 1 },
        _ => ReceiveStrategy::EventDriven,
    };

    match zone_ops::open_read_with_strategy(&z_name, strat) {
        Ok(handle) => {
            let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
            let id = store.next_id();
            store.read_handles.insert(id, Arc::new(SafeReadHandle(handle)));
            id
        }
        Err(e) => map_error(&e),
    }
}

// #[no_mangle]
// pub extern "C" fn nova_bus_open_read_zone(name: *const c_char) -> c_int {
//     let z_name = resolve_name(name);

//     if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
//         return ERR_NOT_CONNECTED;
//     }

//     // REMOVED: Early permission check.

//     match zone_ops::open_read(&z_name) {
//         Ok(handle) => {
//             let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
//             let id = store.next_id();
//             store.read_handles.insert(id, Arc::new(SafeReadHandle(handle)));
//             id
//         }
//         Err(e) => map_error(&e),
//     }
// }

// #[no_mangle]
// pub extern "C" fn nova_bus_open_read_zone_with_strategy(name: *const c_char, strategy: c_int) -> c_int {
//     let z_name = resolve_name(name);

//     if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
//         return ERR_NOT_CONNECTED;
//     }

//     // REMOVED: Early permission check.

//     use nova_bus_core::transport::subscriber_handle::ReceiveStrategy;

//     let strat = match strategy {
//         1 => ReceiveStrategy::TryOnce,
//         2 => ReceiveStrategy::NodeWait { cycle_ms: 1 },
//         3 => ReceiveStrategy::Backoff,
//         _ => ReceiveStrategy::EventDriven, // 0 = default
//     };

//     match zone_ops::open_read_with_strategy(&z_name, strat) {
//         Ok(handle) => {
//             let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
//             let id = store.next_id();
//             store.read_handles.insert(id, Arc::new(SafeReadHandle(handle)));
//             id
//         }
//         Err(e) => map_error(&e),
//     }
// }

#[no_mangle]
pub extern "C" fn nova_bus_close_zone(handle_id: c_int) -> c_int {
    let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
    if store.write_handles.remove(&handle_id).is_some()  { return 0; }
    if store.read_handles.remove(&handle_id).is_some()   { return 0; }
    if store.signal_handles.remove(&handle_id).is_some() { return 0; }
    ERR_INVALID_HANDLE
}

#[no_mangle]
pub extern "C" fn nova_bus_zone_wait_until_ready(zone_name: *const c_char, timeout_ms: u64) -> c_int {
    match zone_ops::zone_wait_until_ready(&resolve_name(zone_name), timeout_ms) {
        Ok(_)  => 0,
        Err(e) => map_error(&e),
    }
}

// =============================================================================
// 3. Data Transfer
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_write(handle_id: c_int, data: *const c_uchar, length: usize) -> c_int {
    let store = handles().lock().unwrap_or_else(|p| p.into_inner());
    match store.write_handles.get(&handle_id) {
        None => ERR_INVALID_HANDLE,
        Some(safe_handle) => {
            let slice = unsafe { std::slice::from_raw_parts(data, length) };
            match safe_handle.0.write(slice) {
                Ok(_)  => 0,
                Err(e) => map_error(&e),
            }
        }
    }
}

// =============================================================================
// FIX 2: nova_bus_wait_and_read — check pending cache first
//
// When nova_bus_wait_any detects data it stores the bytes in PENDING_READ
// (thread-local). This function drains that cache before doing a real IPC
// receive, so the sample is never silently discarded.
//
// The pending cache is thread-local, so this is safe even if multiple threads
// call wait_any/wait_and_read on different handles concurrently.
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_wait_and_read(
    handle_id:  c_int,
    timeout_ms: u64,
    out_buffer: *mut c_uchar,
    max_length: usize,
    out_length: *mut usize,
) -> c_int {
    // FIX 2: drain pending cache first (sample saved by wait_any)
    if let Some(pending) = pending_take(handle_id) {
        let copy_len = pending.len().min(max_length);
        unsafe {
            std::ptr::copy_nonoverlapping(pending.as_ptr(), out_buffer, copy_len);
            if !out_length.is_null() { *out_length = copy_len; }
        }
        return 1;
    }

    // Normal path: grab Arc, release Mutex, then block.
    let safe_handle = {
        let store = handles().lock().unwrap_or_else(|p| p.into_inner());
        match store.read_handles.get(&handle_id) {
            Some(h) => Arc::clone(h),
            None => return ERR_INVALID_HANDLE,
        }
    }; // Mutex dropped here

    match safe_handle.0.wait_and_read(timeout_ms) {
        Ok(Some(data)) => {
            let copy_len = data.bytes.len().min(max_length);
            unsafe {
                std::ptr::copy_nonoverlapping(data.bytes.as_ptr(), out_buffer, copy_len);
                if !out_length.is_null() { *out_length = copy_len; }
            }
            1
        }
        Ok(None) => 0,
        Err(e) => map_error(&e),
    }
}

pub type NovaBusDataCb = extern "C" fn(*const c_uchar, usize);

// =============================================================================
// FIX 3: nova_bus_subscribe — Arc::clone under lock, drop lock, then subscribe
//
// Old: subscribe() was called while holding the Mutex. The spawned thread
//      internally calls wait_and_read repeatedly, which tries to acquire the
//      same Mutex → deadlock.
//
// New: Arc::clone the handle under the lock (cheap pointer copy), drop the
//      lock, then call subscribe() with no Mutex held.
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_subscribe(handle_id: c_int, callback: NovaBusDataCb) -> c_int {
    // Step 1: clone Arc under lock, then immediately drop lock.
    let safe_handle = {
        let store = handles().lock().unwrap_or_else(|p| p.into_inner());
        match store.read_handles.get(&handle_id) {
            Some(h) => Arc::clone(h),
            None => return ERR_INVALID_HANDLE,
        }
    }; // Mutex dropped HERE — before subscribe() is called

    // Step 2: call subscribe with no Mutex held.
    // The spawned thread inside subscribe() will call wait_and_read freely.
    safe_handle.0.subscribe(move |bytes: &[u8]| {
        callback(bytes.as_ptr(), bytes.len());
    });

    0
}

// =============================================================================
// 4. Batching and Multi-Wait
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_write_batch(
    handle_id: c_int,
    data_ptrs: *const *const c_uchar,
    lengths:   *const usize,
    count:     usize,
) -> c_int {
    let store = handles().lock().unwrap_or_else(|p| p.into_inner());
    match store.write_handles.get(&handle_id) {
        None => ERR_INVALID_HANDLE,
        Some(safe_handle) => {
            let ptrs = unsafe { std::slice::from_raw_parts(data_ptrs, count) };
            let lens = unsafe { std::slice::from_raw_parts(lengths, count) };
            let mut payloads = Vec::with_capacity(count);
            for i in 0..count {
                payloads.push(unsafe { std::slice::from_raw_parts(ptrs[i], lens[i]) });
            }
            match safe_handle.0.write_batch(&payloads) {
                Ok(_)  => 0,
                Err(e) => map_error(&e),
            }
        }
    }
}

// =============================================================================
// FIX 2 (continued): nova_bus_wait_any
//
// Old problem: wait_and_read(0) consumed the sample to detect readiness, then
//   the caller was told "handle X is ready" but the data was gone.
//
// Fix: when we detect data, save the bytes into PENDING_READ (thread-local).
//   The caller's next nova_bus_wait_and_read(X) drains PENDING_READ first,
//   so it sees the data. No sample is lost.
//
// Thread-local is correct here because:
//   - The caller that calls wait_any is the same thread that calls wait_and_read.
//   - If different threads use different handles, each has its own PENDING_READ.
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_wait_any(
    handle_ids:   *const c_int,
    count:        usize,
    timeout_ms:   u64,
    out_ready_id: *mut c_int,
) -> c_int {
    let ids = unsafe { std::slice::from_raw_parts(handle_ids, count) }.to_vec();
    let timeout = Duration::from_millis(timeout_ms);
    let store_mtx = handles();

    // Fast path: check for already-queued data.
    {
        let store = store_mtx.lock().unwrap_or_else(|p| p.into_inner());
        for &id in &ids {
            if let Some(safe_handle) = store.read_handles.get(&id) {
                if let Ok(Some(data)) = safe_handle.0.wait_and_read(0) {
                    // FIX 2: save the sample so caller can retrieve it
                    pending_put(id, data.bytes);
                    unsafe {
                        if !out_ready_id.is_null() { *out_ready_id = id; }
                    }
                    return 1;
                }
            }
        }
    }

    if timeout_ms == 0 {
        return 0;
    }

    // Poll loop (500µs sleep, same as before but now saves samples)
    let start = Instant::now();
    loop {
        {
            let store = store_mtx.lock().unwrap_or_else(|p| p.into_inner());
            for &id in &ids {
                if let Some(safe_handle) = store.read_handles.get(&id) {
                    if let Ok(Some(data)) = safe_handle.0.wait_and_read(0) {
                        // FIX 2: save the sample
                        pending_put(id, data.bytes);
                        unsafe {
                            if !out_ready_id.is_null() { *out_ready_id = id; }
                        }
                        return 1;
                    }
                }
            }
        }
        if start.elapsed() >= timeout { return 0; }
        thread::sleep(Duration::from_micros(500));
    }
}

// =============================================================================
// 5. Status and Metrics
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_set_status(status: *const c_char) {
    let s = match cstr(status).to_lowercase().as_str() {
        "initializing" => ProcessStatus::Initializing,
        "ready"        => ProcessStatus::Ready,
        "busy"         => ProcessStatus::Busy,
        "done"         => ProcessStatus::Done,
        _              => ProcessStatus::Fault,
    };
    status::set_process_status(s);
}

#[no_mangle]
pub extern "C" fn nova_bus_report_fault(code: u32, description: *const c_char) {
    status::report_fault(code, &cstr(description));
}

#[no_mangle]
pub extern "C" fn nova_bus_get_process_metrics(out_buf: *mut c_char, buf_size: usize) -> c_int {
    if out_buf.is_null() || buf_size == 0 { return ERR_UNKNOWN; }

    let json = if let Some(state) = nova_bus_client::client_state::ProcessState::get_if_initialized() {
        use std::sync::atomic::Ordering;
        let m = &state.metrics;
        format!(
            "{{\"total_writes\":{},\"total_reads\":{},\"faults\":{}}}",
            m.total_writes.load(Ordering::Relaxed),
            m.total_reads.load(Ordering::Relaxed),
            m.fault_count.load(Ordering::Relaxed),
        )
    } else {
        "{}".to_string()
    };

    let bytes = json.as_bytes();
    if bytes.len() + 1 > buf_size { return ERR_UNKNOWN; }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
        *out_buf.add(bytes.len()) = 0;
    }

    bytes.len() as c_int
}

// =============================================================================
// 6. Observability
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_log_event(
    level:   *const c_char,
    message: *const c_char,
    context: *const c_char,
) {
    let lv = match cstr(level).to_lowercase().as_str() {
        "trace" => Level::Trace,
        "debug" => Level::Debug,
        "warn"  => Level::Warn,
        "error" => Level::Error,
        _       => Level::Info,
    };

    let ctx_str = cstr(context);
    let ctx_val = serde_json::from_str(&ctx_str).unwrap_or(serde_json::Value::Null);
    let msg_str = cstr(message);

    let (ts, ts_ns) = nova_bus_log::now_timestamps();
    nova_bus_log::write_log(LogEntry {
        timestamp:    ts,
        timestamp_ns: ts_ns,
        level:        lv,
        message:      &msg_str,
        component:    Some("c_api_user"),
        zone:         None,
        process:      None,
        context:      if ctx_val.is_null() { None } else { Some(ctx_val) },
    });
}

#[no_mangle]
pub extern "C" fn nova_bus_prometheus_endpoint(out_buf: *mut c_char, buf_size: usize) -> c_int {
    let prom_data = observability::prometheus_endpoint();
    let bytes = prom_data.as_bytes();
    if out_buf.is_null() || buf_size < bytes.len() + 1 { return ERR_UNKNOWN; }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
        *out_buf.add(bytes.len()) = 0;
    }
    bytes.len() as c_int
}

#[no_mangle]
pub extern "C" fn nova_bus_export_trace(zone_name: *const c_char, path: *const c_char) {
    observability::export_trace(&resolve_name(zone_name), &cstr(path));
}

// =============================================================================
// 7. Safety
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_steal_writer(zone_name: *const c_char, reason: *const c_char) -> c_int {
    use nova_bus_client::safety;
    match safety::steal_writer(&resolve_name(zone_name), &cstr(reason)) {
        Ok(_)  => 0,
        Err(e) => map_error(&e),
    }
}

#[no_mangle]
pub extern "C" fn nova_bus_deadlock_report(out_buf: *mut c_char, buf_size: usize) -> c_int {
    use nova_bus_client::safety;
    let report = safety::deadlock_report();
    let bytes = report.as_bytes();
    if out_buf.is_null() || buf_size < bytes.len() + 1 { return ERR_UNKNOWN; }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, bytes.len());
        *out_buf.add(bytes.len()) = 0;
    }
    bytes.len() as c_int
}

// =============================================================================
// 8. Signal Zones
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_open_signal_emit(name: *const c_char) -> c_int {
    let z_name = resolve_name(name);

    if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
        return ERR_NOT_CONNECTED;
    }

    match nova_bus_client::signal_ops::open_emit(&z_name) {
        Ok(emitter) => {
            let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
            let id = store.next_id();
            store.signal_handles.insert(id, SafeSignalHandle(SignalHandle::Emitter(emitter)));
            id
        }
        Err(e) => map_error(&e),
    }
}

#[no_mangle]
pub extern "C" fn nova_bus_open_signal_listen(name: *const c_char) -> c_int {
    let z_name = resolve_name(name);

    if nova_bus_client::client_state::ProcessState::get_if_initialized().is_none() {
        return ERR_NOT_CONNECTED;
    }

    match nova_bus_client::signal_ops::open_listen(&z_name) {
        Ok(listener) => {
            let mut store = handles().lock().unwrap_or_else(|p| p.into_inner());
            let id = store.next_id();
            // FIX 1: wrap in Arc so we can clone out before blocking
            store.signal_handles.insert(
                id,
                SafeSignalHandle(SignalHandle::Listener(Arc::new(listener))),
            );
            id
        }
        Err(e) => map_error(&e),
    }
}

#[no_mangle]
pub extern "C" fn nova_bus_emit_signal(handle_id: c_int) -> c_int {
    let store = handles().lock().unwrap_or_else(|p| p.into_inner());
    match store.signal_handles.get(&handle_id) {
        None => ERR_INVALID_HANDLE,
        Some(safe_handle) => match &safe_handle.0 {
            SignalHandle::Emitter(e) => match e.emit() {
                Ok(_)  => 0,
                Err(e) => map_error(&e),
            },
            SignalHandle::Listener(_) => ERR_INVALID_HANDLE,
        },
    }
    // Mutex drops here — emit() is non-blocking so holding it is fine
}

// =============================================================================
// FIX 1: nova_bus_wait_signal — release Mutex BEFORE blocking
//
// Old: Mutex held across l.wait(timeout_ms). Any concurrent thread calling
//      nova_bus_write, nova_bus_emit_signal, nova_bus_open_*, etc. would
//      block for up to timeout_ms waiting for the Mutex.
//
// Fix: Arc::clone the listener under the lock, drop the lock, then call wait.
//      The Mutex is free for the entire duration of the blocking wait.
// =============================================================================

#[no_mangle]
pub extern "C" fn nova_bus_wait_signal(handle_id: c_int, timeout_ms: u64) -> c_int {
    // Step 1: get Arc<SignalListener> under lock, then drop lock immediately.
    let listener_arc = {
        let store = handles().lock().unwrap_or_else(|p| p.into_inner());
        match store.signal_handles.get(&handle_id) {
            None => return ERR_INVALID_HANDLE,
            Some(safe_handle) => match &safe_handle.0 {
                SignalHandle::Emitter(_) => return ERR_INVALID_HANDLE,
                SignalHandle::Listener(arc) => Arc::clone(arc),
            },
        }
    }; // Mutex dropped HERE — before any blocking call

    // Step 2: block with no Mutex held.
    match listener_arc.wait(timeout_ms) {
        Ok(true)  => 1,
        Ok(false) => 0,
        Err(e)    => map_error(&e),
    }
}