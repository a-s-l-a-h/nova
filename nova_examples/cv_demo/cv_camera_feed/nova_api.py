import ctypes
import os
import sys

def _load_lib():
    # Look for the .so file in the adjacent 'nova' folder
    base_dir = os.path.dirname(os.path.abspath(__file__))
    lib_path = os.path.join(base_dir, "..", "nova", "libnova_bus_c_api.so")
    
    if os.path.exists(lib_path):
        return ctypes.CDLL(lib_path)
    print(f"Error: Could not find {lib_path}")
    sys.exit(1)

lib = _load_lib()

# --- Setup C Signatures ---
lib.nova_bus_init_log.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
lib.nova_bus_connect.argtypes = [ctypes.c_char_p]
lib.nova_bus_open_write_zone.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
lib.nova_bus_open_read_zone.argtypes = [ctypes.c_char_p, ctypes.c_int]
lib.nova_bus_write.argtypes = [ctypes.c_int, ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t]
lib.nova_bus_wait_and_read.argtypes = [ctypes.c_int, ctypes.c_uint64, ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
lib.nova_bus_set_status.argtypes = [ctypes.c_char_p]

def connect(process_name: str):
    lib.nova_bus_init_log(b"./logs/cv_nodes.log", b"info")
    res = lib.nova_bus_connect(process_name.encode())
    if res != 0:
        print(f"[{process_name}] Failed to connect to NovaBus")
        sys.exit(1)
    lib.nova_bus_set_status(b"ready")

def open_write(zone_name: str, size_bytes: int = 2 * 1024 * 1024) -> int:
    return lib.nova_bus_open_write_zone(zone_name.encode(), size_bytes)

def open_read(zone_name: str, strategy: int = 0) -> int:
    return lib.nova_bus_open_read_zone(zone_name.encode(), strategy)

def write(handle: int, data: bytes):
    if handle < 0: return
    c_data = (ctypes.c_uint8 * len(data)).from_buffer_copy(data)
    lib.nova_bus_write(handle, c_data, len(data))

def read(handle: int, timeout_ms: int = 1000) -> bytes:
    if handle < 0: return b""
    buf = (ctypes.c_uint8 * (2 * 1024 * 1024))() # 2MB buffer
    out_len = ctypes.c_size_t(0)
    
    res = lib.nova_bus_wait_and_read(handle, timeout_ms, buf, len(buf), ctypes.byref(out_len))
    if res == 1 and out_len.value > 0:
        return bytes(buf[:out_len.value])
    return b""

def disconnect():
    lib.nova_bus_set_status(b"done")
    lib.nova_bus_disconnect()