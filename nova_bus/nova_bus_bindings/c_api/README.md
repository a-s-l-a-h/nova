

### C API Documentation
*Save this as `nova/nova_bus/nova_bus_bindings/c_api/README.md`.*

```markdown
# NovaBus C API Reference (v0.5)

The NovaBus C API exposes a stable, universal ABI for developer processes written in C, C++, Python, or Elixir. It allows external languages to leverage true zero-copy shared memory with full integration into the NovaSupervisor control plane.

> **UPDATE FROM PREVIOUS VERSIONS (Thread Safety):** 
> The underlying shared-memory handles are **now fully thread-safe** (using a global Mutex and internal `Arc` references). You can safely open a zone on your main initialization thread and read/write to it from background threads. Concurrent reads/writes on different handles will not block each other.

---

## 1. Environment Requirements

Before any NovaBus function is called, the environment variable `NOVA_BUS_PROJECT_NAME` **must** be set. All IPC namespaces are scoped by this variable to prevent collisions.
```bash
export NOVA_BUS_PROJECT_NAME="my_robot"
```

---

## 2. Initialization & Lifecycle

These functions connect your process to the NovaSupervisor.

### `nova_bus_init_log`
```c
int nova_bus_init_log(const char* log_path, const char* log_level);
```
Initializes the JSON structured logger. 
*   **`log_level`**: `"trace"`, `"debug"`, `"info"`, `"warn"`, or `"error"`.

### `nova_bus_connect`
```c
int nova_bus_connect(const char* proc_name);
```
Connects the process to the control-plane Unix socket and performs the handshake with the Supervisor. 
*   **Returns**: `0` on success, or a negative error code (e.g., if the supervisor is offline).
*   *Note: Must be called before opening any zones.*

### `nova_bus_disconnect`
```c
void nova_bus_disconnect(void);
```
Closes all open handles, frees shared memory references, and sets the process status to `Done`.

---

## 3. Zone Management (Opening Zones)

Zones must be opened before data can be transferred. Handle IDs are positive integers (`>= 1`). Negative returns indicate an error.

### `nova_bus_open_write_zone`
```c
int nova_bus_open_write_zone(const char* name, size_t size_bytes);
```
Opens a zone for writing. 
*   **Returns**: Handle ID (`> 0`) on success, negative error code on failure.

### `nova_bus_open_read_zone`
```c
int nova_bus_open_read_zone(const char* name, int strategy);
```
Opens a zone for reading, dictating *how* the process will wait for data.

**Waiting Strategies:**
*   **`0` = EventDriven (Recommended)**: Zero-CPU WaitSet blocking. Wakes instantly when the publisher writes. Best for all sensor/camera data.
*   **`1` = TryOnce**: Single non-blocking poll. Returns immediately whether data is there or not. Use if you have a strict custom event loop.
*   **`2` = Backoff**: Adaptive spin-then-sleep. Delivers sub-millisecond latency. High CPU for ~20 spins, then drops to near-zero.
*   **`3` = NodeWait**: Fixed 1ms interval OS sleep between polls. (Legacy option).

### `nova_bus_close_zone`
```c
int nova_bus_close_zone(int handle_id);
```
Safely destroys the handle and drops shared memory references.

---

## 4. Data Transfer (Publish / Subscribe)

### `nova_bus_write`
```c
int nova_bus_write(int handle_id, const uint8_t* data, size_t length);
```
Copies your data into the zero-copy shared memory segment and instantly notifies listeners.
*   **Returns**: `0` on success.

### `nova_bus_wait_and_read`
```c
int nova_bus_wait_and_read(int handle_id, uint64_t timeout_ms, uint8_t* out_buffer, size_t max_length, size_t* out_length);
```
Reads data using the strategy defined when the zone was opened.
*   **`timeout_ms`**: Max time to wait. `0` means check immediately and return.
*   **Returns**:
    *   `1`: Data received. (Check `out_length` for actual bytes copied to `out_buffer`).
    *   `0`: Timeout elapsed, no data arrived.
    *   `< 0`: Error (e.g., `-5` Invalid Handle, `-1` Permission Denied).

### `nova_bus_wait_any`
```c
int nova_bus_wait_any(const int* handle_ids, size_t count, uint64_t timeout_ms, int* out_ready_id);
```
Waits for data on *multiple* read handles simultaneously. 
*   **Returns**: `1` if data arrived, placing the ready Handle ID into `*out_ready_id`. You must then call `nova_bus_wait_and_read` on that Handle ID to extract the actual data.

---

## 5. Process Status & Observability

### `nova_bus_set_status`
```c
void nova_bus_set_status(const char* status);
```
Updates the Supervisor (and Control Panel UI) on what this process is doing.
*   **Valid statuses**: `"ready"`, `"busy"`, `"done"`, `"fault"`. 
*   *(Note: `"initializing"` is set automatically by `nova_bus_connect`).*

### `nova_bus_report_fault`
```c
void nova_bus_report_fault(uint32_t code, const char* description);
```
Reports a fatal anomaly. The Manager logs this and alerts the Supervisor, which may trigger a Safe Stop.

### `nova_bus_get_process_metrics`
```c
int nova_bus_get_process_metrics(char* out_buf, size_t buf_size);
```
Writes a null-terminated JSON string into `out_buf` containing local process metrics (Total Reads, Total Writes, Faults). Returns the length of the string.

---

## 6. Error Codes

Whenever a function returns a negative integer, you can pass it to `nova_bus_error_string` to get a human-readable description.

```c
const char* nova_bus_error_string(int error_code);
```

| Code | Constant | Meaning |
| :--- | :--- | :--- |
| `0` | `NOVA_BUS_OK` | Success |
| `-1` | `NOVA_BUS_ERR_PERMISSION` | Permission Denied (Current role restricts access) |
| `-2` | `NOVA_BUS_ERR_ZONE_NOT_FOUND` | Zone does not exist / NoAccess |
| `-3` | `NOVA_BUS_ERR_WRITER_EXISTS` | Only one publisher is allowed per zone |
| `-4` | `NOVA_BUS_ERR_NOT_CONNECTED` | Forgot to call `nova_bus_connect()` |
| `-5` | `NOVA_BUS_ERR_INVALID_HANDLE` | Handle ID does not exist or was closed |
| `-6` | `NOVA_BUS_ERR_BUFFER_FULL` | Shared memory is full (readers are too slow) |
| `-7` | `NOVA_BUS_ERR_IO` | Unix socket or file IO error |
| `-99`| `NOVA_BUS_ERR_UNKNOWN` | Internal Rust panic / catch-all error |
```