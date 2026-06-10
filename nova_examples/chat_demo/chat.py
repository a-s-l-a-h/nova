#!/usr/bin/env python3
# =============================================================================
# chat.py — NovaBus Chat Test Client
# =============================================================================
# UPDATED: Now correctly uses nova_bus_open_read_zone_ex for explicit strategy.
# =============================================================================

import ctypes
import os
import sys
import threading
import time

# ─────────────────────────────────────────────
# Load the C ABI shared library
# ─────────────────────────────────────────────

def _load_lib():
    candidates = [
        "./libnova_bus_c_api.so",
        "./target/release/libnova_bus_c_api.so",
        "./target/debug/libnova_bus_c_api.so",
    ]
    for path in candidates:
        if os.path.exists(path):
            try:
                return ctypes.CDLL(path)
            except OSError:
                continue
    print("Error: Could not load libnova_bus_c_api.so")
    sys.exit(1)

lib = _load_lib()

# ── Function signatures ───────────────────────────────────────────────────────
lib.nova_bus_init_log.restype                       = ctypes.c_int
lib.nova_bus_init_log.argtypes                      = [ctypes.c_char_p, ctypes.c_char_p]

lib.nova_bus_connect.restype                        = ctypes.c_int
lib.nova_bus_connect.argtypes                       = [ctypes.c_char_p]

lib.nova_bus_disconnect.restype                     = None
lib.nova_bus_disconnect.argtypes                    = []

lib.nova_bus_open_write_zone.restype                = ctypes.c_int
lib.nova_bus_open_write_zone.argtypes               = [ctypes.c_char_p, ctypes.c_size_t]



# Extended read zone opener (with strategy param)
lib.nova_bus_open_read_zone.restype              = ctypes.c_int
lib.nova_bus_open_read_zone.argtypes             = [ctypes.c_char_p, ctypes.c_int]

lib.nova_bus_close_zone.restype                     = ctypes.c_int
lib.nova_bus_close_zone.argtypes                    = [ctypes.c_int]

lib.nova_bus_write.restype                          = ctypes.c_int
lib.nova_bus_write.argtypes                         = [ctypes.c_int,
                                                       ctypes.POINTER(ctypes.c_uint8),
                                                       ctypes.c_size_t]

lib.nova_bus_wait_and_read.restype                  = ctypes.c_int
lib.nova_bus_wait_and_read.argtypes                 = [ctypes.c_int,
                                                       ctypes.c_uint64,
                                                       ctypes.POINTER(ctypes.c_uint8),
                                                       ctypes.c_size_t,
                                                       ctypes.POINTER(ctypes.c_size_t)]

lib.nova_bus_set_status.restype                     = None
lib.nova_bus_set_status.argtypes                    = [ctypes.c_char_p]

lib.nova_bus_error_string.restype                   = ctypes.c_char_p
lib.nova_bus_error_string.argtypes                  = [ctypes.c_int]

# ── Strategy constants ───────────────────────────────────────────────────────
STRATEGY_EVENT_DRIVEN = 0   
STRATEGY_TRY_ONCE     = 1
STRATEGY_BACKOFF      = 2
STRATEGY_NODE_WAIT    = 3

ZONE_ASSIGNMENT = {
    "alice": {
        "write": "chat_commands",
        "read":  ["chat_telemetry"],
    },
    "bob": {
        "write": "chat_telemetry",
        "read":  ["chat_commands"],
    },
}

MAX_PAYLOAD_SIZE = 1024 * 1024   # 1 MB

# ─────────────────────────────────────────────
# Terminal helpers
# ─────────────────────────────────────────────

_print_lock = threading.Lock()
_prompt     = ""

def print_above(text: str):
    """Print a message above the current input prompt without clobbering it."""
    with _print_lock:
        sys.stdout.write(f"\r\033[2K{text}\n")
        sys.stdout.write(_prompt)
        sys.stdout.flush()

def get_err_str(code: int) -> str:
    ptr = lib.nova_bus_error_string(code)
    return ctypes.cast(ptr, ctypes.c_char_p).value.decode()

# ─────────────────────────────────────────────
# Main
# ─────────────────────────────────────────────

def main():
    global _prompt

    if len(sys.argv) < 2:
        print("Usage: python3 chat.py <process_name>")
        sys.exit(1)

    user = sys.argv[1].lower()

    if "NOVA_BUS_PROJECT_NAME" not in os.environ:
        print("ERROR: NOVA_BUS_PROJECT_NAME is not set.")
        print("  export NOVA_BUS_PROJECT_NAME=test")
        sys.exit(1)

    os.makedirs("./logs", exist_ok=True)
    lib.nova_bus_init_log(f"./logs/chat_{user}.log".encode(), b"info")

    print(f"[{user}] Connecting to supervisor...")
    result = lib.nova_bus_connect(user.encode())
    if result != 0:
        print(f"[{user}] ERROR: nova_bus_connect failed: {get_err_str(result)}")
        sys.exit(1)

    print(f"[{user}] Connected! (Status automatically set to 'initializing')")
    
    # ── SIMULATE HEAVY APP SETUP (Hardware, ML Models, etc.) ──────────────────
    print(f"[{user}] Performing heavy hardware/software setup...")
    time.sleep(2.0) # Simulate a 2-second setup phase
    
    # ── Determine zone assignment ─────────────────────────────────────────────
    assignment  = ZONE_ASSIGNMENT.get(user)
    write_zones = []   # list of (zone_name, handle_id)
    read_zones  = []   # list of (zone_name, handle_id)
    
    target_write_zone = None
    write_handle = -1

    if assignment:
        target_write_zone = assignment["write"]
        wh = lib.nova_bus_open_write_zone(target_write_zone.encode(), MAX_PAYLOAD_SIZE)
        if wh >= 0:
            write_handle = wh
            write_zones.append((target_write_zone, wh))
            print(f"[{user}] WRITE → {target_write_zone}  (handle {wh})")
        else:
            print(f"[{user}] Write denied on '{target_write_zone}': {get_err_str(wh)}")

        for r_zone in assignment["read"]:
            # USING _ex FUNCTION HERE
            rh = lib.nova_bus_open_read_zone(r_zone.encode(), STRATEGY_EVENT_DRIVEN)
            if rh >= 0:
                read_zones.append((r_zone, rh))
                print(f"[{user}] READ  ← {r_zone}  (handle {rh})")
            else:
                print(f"[{user}] Read denied on '{r_zone}': {get_err_str(rh)}")

    else:
        ALL_ZONES = ["chat_commands", "chat_telemetry"]
        write_opened = set()

        for z in ALL_ZONES:
            wh = lib.nova_bus_open_write_zone(z.encode(), MAX_PAYLOAD_SIZE)
            if wh >= 0:
                target_write_zone = z
                write_handle = wh
                write_zones.append((z, wh))
                write_opened.add(z)
                print(f"[{user}] WRITE → {z}  (handle {wh})")
                break

        for z in ALL_ZONES:
            if z in write_opened:
                continue 
            
            # USING _ex FUNCTION HERE (also fixed bug where r_zone was used instead of z)
            rh = lib.nova_bus_open_read_zone(z.encode(), STRATEGY_EVENT_DRIVEN)
            if rh >= 0:
                read_zones.append((z, rh))
                print(f"[{user}] READ  ← {z}  (handle {rh})")

    if not write_zones and not read_zones:
        print(f"[{user}] ERROR: Supervisor denied all zone access.")
        lib.nova_bus_disconnect()
        sys.exit(1)

    # ── Set up prompt ─────────────────────────────────────────────────────────
    if write_handle >= 0:
        _prompt = f"\033[33m[You → {target_write_zone}]\033[0m: "
    else:
        _prompt = "\033[33m[You (read-only)]\033[0m: "

    # ── Background reader thread ──────────────────────────────────────────────
    def receive_loop(zone_name: str, initial_rh: int):
        buf     = (ctypes.c_uint8 * 65536)()
        out_len = ctypes.c_size_t(0)
        last_error = 0
        current_rh = initial_rh

        while True:
            # Dynamic reopen: If we lost the handle or were denied at start, try to get it
            if current_rh < 0:
                rh = lib.nova_bus_open_read_zone(zone_name.encode(), STRATEGY_EVENT_DRIVEN)
                if rh >= 0:
                    current_rh = rh
                    #print_above(f"\033[32m[SUCCESS]\033[0m Read permission granted dynamically for '{zone_name}'!")
                else:
                    # Still no permission, sleep to avoid spamming the CPU
                    time.sleep(1.0)
                    continue

            # Block and wait for data
            res = lib.nova_bus_wait_and_read(
                current_rh, 1000, buf, len(buf), ctypes.byref(out_len),
            )
            
            if res == 1 and out_len.value > 0:
                last_error = 0  # Reset error state on success
                try:
                    msg = bytes(buf[:out_len.value]).decode("utf-8", "replace").strip()
                    if msg: print_above(f"\033[36m[{zone_name}]\033[0m {msg}")
                except Exception: pass
            
            elif res == 0:
                last_error = 0  # Normal timeout, just loop again
            
            elif res < 0:
                if res != last_error:
                    print_above(f"\033[31m[{zone_name}]\033[0m Read error: {get_err_str(res)}")
                    last_error = res
                
                # If handle is totally invalid (e.g. zone destroyed or permission revoked), drop it
                if res in (-1, -2, -5): # Permission, ZoneNotFound, InvalidHandle
                    lib.nova_bus_close_zone(current_rh)
                    current_rh = -1
                
                time.sleep(1.0)

    for zone_name, rh in read_zones:
        t = threading.Thread(
            target=receive_loop,
            args=(zone_name, rh),
            daemon=True,
        )
        t.start()

    # ── NOTIFY SUPERVISOR WE ARE DONE SETUP ───────────────────────────────────
    lib.nova_bus_set_status(b"ready")
    print(f"[{user}] Setup complete! Marked as 'ready'.")
    
    print(f"\n  Chat started. Type a message and press Enter. Ctrl+C or /quit to exit.\n")

    # ── Input loop ────────────────────────────────────────────────────────────
    try:
        while True:
            with _print_lock:
                sys.stdout.write(_prompt)
                sys.stdout.flush()

            try:
                line = sys.stdin.readline()
            except (KeyboardInterrupt, EOFError):
                break

            if not line:
                break

            msg = line.rstrip("\n").rstrip("\r")

            with _print_lock:
                sys.stdout.write(f"\033[1A\r\033[2K\033[32m[You]\033[0m {msg}\n")
                sys.stdout.flush()

            if not msg:
                continue
            if msg.lower() in ("/quit", "/exit", "/q"):
                break

            # Dynamic Write Reopen:
            if write_handle < 0 and target_write_zone is not None:
                wh = lib.nova_bus_open_write_zone(target_write_zone.encode(), MAX_PAYLOAD_SIZE)
                if wh >= 0:
                    write_handle = wh
                    write_zones.append((target_write_zone, wh))
                    _prompt = f"\033[33m[You → {target_write_zone}]\033[0m: "
                    print_above(f"\033[32m[SUCCESS]\033[0m Write permission granted dynamically!")

            if write_handle < 0:
                print_above("\033[31m[INFO]\033[0m You have no write permission.")
                continue

            payload = f"{user}: {msg}"
            data    = payload.encode("utf-8")
            c_data  = (ctypes.c_uint8 * len(data)).from_buffer_copy(data)

            result = lib.nova_bus_write(write_handle, c_data, len(data))
            if result < 0:
                print_above(f"\033[31m[ERROR]\033[0m Write failed: {get_err_str(result)}")
                # Drop handle if permission revoked so we try to reopen next time
                if result in (-1, -5):
                    lib.nova_bus_close_zone(write_handle)
                    write_handle = -1
                    _prompt = "\033[33m[You (read-only)]\033[0m: "

    except KeyboardInterrupt:
        pass

    # ── Disconnect ────────────────────────────────────────────────────────────
    print(f"\n[{user}] Disconnecting...")
    lib.nova_bus_set_status(b"done")

    for _, wh in write_zones:
        lib.nova_bus_close_zone(wh)
    for _, rh in read_zones:
        lib.nova_bus_close_zone(rh)

    lib.nova_bus_disconnect()
    print(f"[{user}] Bye!")

if __name__ == "__main__":
    main()