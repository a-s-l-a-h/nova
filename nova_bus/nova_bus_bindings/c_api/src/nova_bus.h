// =============================================================================
// nova_bus.h  —  NovaBus C ABI for developer processes
// =============================================================================

#ifndef NOVA_BUS_H
#define NOVA_BUS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// =============================================================================
// NovaBus C API  —  version v0.5
// =============================================================================
// THREAD SAFETY:
//   nova_bus_init_log() and nova_bus_connect() must be called from one thread
//   before any other calls. After nova_bus_connect() returns 0, all functions
//   are thread-safe. Multiple threads may call nova_bus_write() and
//   nova_bus_wait_and_read() concurrently using different handle IDs.
//
// RETURN VALUES:
//   Most functions return 0 on success and a negative error code on failure.
//   nova_bus_open_write_zone(), nova_bus_open_read_zone(),
//   nova_bus_open_signal_emit(), and nova_bus_open_signal_listen() return
//   a positive handle ID on success, or a negative error code on failure.
//   nova_bus_wait_and_read(), nova_bus_wait_any(), and nova_bus_wait_signal()
//   return 1 when data/signal is received, 0 on timeout, negative on error.
//
// ERROR CODES:
//   Use nova_bus_error_string(code) to get a human-readable description.
//
// ENVIRONMENT:
//   NOVA_BUS_PROJECT_NAME must be set before calling nova_bus_connect().
//   All zones are namespaced under this project name.
// =============================================================================

#define NOVA_BUS_VERSION_MAJOR 1
#define NOVA_BUS_VERSION_MINOR 1
#define NOVA_BUS_VERSION_PATCH 0

// =============================================================================
// Error codes
// =============================================================================

#define NOVA_BUS_OK                  0
#define NOVA_BUS_ERR_PERMISSION     -1
#define NOVA_BUS_ERR_ZONE_NOT_FOUND -2
#define NOVA_BUS_ERR_WRITER_EXISTS  -3
#define NOVA_BUS_ERR_NOT_CONNECTED  -4
#define NOVA_BUS_ERR_INVALID_HANDLE -5
#define NOVA_BUS_ERR_BUFFER_FULL    -6
#define NOVA_BUS_ERR_IO             -7
#define NOVA_BUS_ERR_UNKNOWN        -99

// =============================================================================
// Error string
// =============================================================================

const char* nova_bus_error_string(int error_code);

// =============================================================================
// 1. Configuration and Lifecycle
// =============================================================================

int  nova_bus_init_log(const char* log_path, const char* log_level);
int  nova_bus_connect(const char* proc_name);
void nova_bus_disconnect(void);

// =============================================================================
// 2. Zone Access
// =============================================================================

int  nova_bus_open_write_zone(const char* name, size_t size_bytes);
// Open a zone for reading.
// Uses EventDriven strategy: zero CPU while waiting, wakes instantly when data arrives.
// This is correct for all standard robotics zones (camera, LiDAR, IMU, sensor data).
//
// Returns a positive handle ID on success, or a negative error code on failure.
// int  nova_bus_open_read_zone(const char* name);

// Open a zone for reading with an explicit strategy override.
// Only use this if nova_bus_open_read_zone does not fit your specific case.
//
// strategy:
//   0 = EventDriven — zero CPU WaitSet blocking (default, best performance)
//   1 = TryOnce     — single non-blocking poll, returns immediately
//   2 = Backoff     — adaptive spin-then-sleep, sub-ms latency
//   3 = NodeWait    — fixed 1ms poll, legacy option
//
// Returns a positive handle ID on success, or a negative error code on failure.
int  nova_bus_open_read_zone(const char* name, int strategy);
int  nova_bus_close_zone(int handle_id);
int  nova_bus_zone_wait_until_ready(const char* zone_name, uint64_t timeout_ms);

// =============================================================================
// 3. Data Transfer
// =============================================================================

int nova_bus_write(int handle_id, const uint8_t* data, size_t length);

int nova_bus_wait_and_read(int handle_id, uint64_t timeout_ms,
                            uint8_t* out_buffer, size_t max_length,
                            size_t* out_length);

typedef void (*nova_bus_data_cb)(const uint8_t* data, size_t len);
int nova_bus_subscribe(int handle_id, nova_bus_data_cb callback);

// =============================================================================
// 4. Batching and Multi-Wait
// =============================================================================

int nova_bus_write_batch(int handle_id, const uint8_t** data_ptrs,
                          const size_t* lengths, size_t count);

int nova_bus_wait_any(const int* handle_ids, size_t count,
                       uint64_t timeout_ms, int* out_ready_id);

// =============================================================================
// 5. Status and Metrics
// =============================================================================

// Set the lifecycle status of this process for the NovaSupervisor.
// 
// Valid strings:
//   "ready"        - Call this when your process finishes all setup/init. 
//                    Supervisor will wait for this before starting dependent processes.
//   "busy"         - (Optional) Process is doing heavy processing.
//   "done"         - (Optional) Process was a 1-time script and finished successfully.
//   "fault"        - (Optional) Process encountered a generic error.
//
// Note: "initializing" is sent automatically when nova_bus_connect() is called.
void nova_bus_set_status(const char* status);

void nova_bus_report_fault(uint32_t code, const char* description);
int  nova_bus_get_process_metrics(char* out_buf, size_t buf_size);

// =============================================================================
// 6. Observability
// =============================================================================

void nova_bus_log_event(const char* level, const char* message,
                         const char* context_json);

int  nova_bus_prometheus_endpoint(char* out_buf, size_t buf_size);
void nova_bus_export_trace(const char* zone_name, const char* path);

// =============================================================================
// 7. Safety
// =============================================================================

int nova_bus_steal_writer(const char* zone_name, const char* reason);
int nova_bus_deadlock_report(char* out_buf, size_t buf_size);

// // =============================================================================
// // 8. Signal Zones  (CHANGE 4 — new in version 1.1.0)
// // =============================================================================
// //
// // Signal zones use the iceoryx2 event pattern: pure notifications with zero
// // payload allocation. Ideal for trigger signals and inter-process sync.
// //
// // USAGE:
// //   // Process A — emitter
// //   int sig = nova_bus_open_signal_emit("frame_ready");
// //   nova_bus_emit_signal(sig);          // fire the trigger
// //
// //   // Process B — listener
// //   int sig = nova_bus_open_signal_listen("frame_ready");
// //   if (nova_bus_wait_signal(sig, 5000) == 1) {
// //       // signal received, start processing
// //   }
// //
// // Signal handles are closed with nova_bus_close_zone() like all other handles.
// //
// // THREAD SAFETY:
// //   nova_bus_emit_signal() and nova_bus_wait_signal() are thread-safe.
// //   Concurrent calls on the same handle are serialised internally.
// //
// // NOTE: A signal zone is independent from a data zone. You can have both a
// // data zone ("camera_frames") and a signal zone ("camera_frames") with the
// // same logical name — they use different iceoryx2 service namespaces.

// // Open a signal zone for emitting (notifier role).
// //
// // Returns a positive handle ID on success.
// // Multiple emitters may be opened on the same signal zone.
// //
// // Errors:
// //   NOVA_BUS_ERR_NOT_CONNECTED  — nova_bus_connect() not called
// //   NOVA_BUS_ERR_IO             — iceoryx2 event service could not be created
// int nova_bus_open_signal_emit(const char* name);

// // Open a signal zone for listening (listener role).
// //
// // Returns a positive handle ID on success.
// // Multiple listeners may be opened on the same signal zone.
// //
// // Errors:
// //   NOVA_BUS_ERR_NOT_CONNECTED  — nova_bus_connect() not called
// //   NOVA_BUS_ERR_IO             — iceoryx2 event service could not be created
// int nova_bus_open_signal_listen(const char* name);

// // Fire a signal notification to all listeners.
// //
// // handle_id must come from nova_bus_open_signal_emit().
// //
// // Returns NOVA_BUS_OK on success.
// // Returns NOVA_BUS_ERR_INVALID_HANDLE if handle_id is a listener handle.
// int nova_bus_emit_signal(int handle_id);

// // Wait for a signal notification.
// //
// // handle_id must come from nova_bus_open_signal_listen().
// // timeout_ms: how long to wait. 0 = single non-blocking check.
// //
// // Returns:
// //   1  — signal received
// //   0  — timeout elapsed with no signal
// //  <0  — error (NOVA_BUS_ERR_INVALID_HANDLE or NOVA_BUS_ERR_IO)
// //
// // Returns NOVA_BUS_ERR_INVALID_HANDLE if handle_id is an emitter handle.
// int nova_bus_wait_signal(int handle_id, uint64_t timeout_ms);

#ifdef __cplusplus
}
#endif

#endif // NOVA_BUS_H