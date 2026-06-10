
# =============================================================================
# supervisor.py — NovaBus Supervisor 
# =============================================================================

import streamlit as st
import sqlite3
import json
import os
import subprocess
import threading
import socket
import time
import signal
import sys
import tempfile

# ─────────────────────────────────────────────────────────────────────────────
# Database Initialization & Helpers
# ─────────────────────────────────────────────────────────────────────────────
DB_FILE = "novabus_projects.db"

def _conn():
    c = sqlite3.connect(DB_FILE, check_same_thread=False)
    c.row_factory = sqlite3.Row
    return c

def init_db():
    with _conn() as db:
        db.executescript("""
        CREATE TABLE IF NOT EXISTS projects (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT UNIQUE,
            log_level TEXT DEFAULT 'info',
            log_path TEXT DEFAULT './logs/novabus/zones.log',
            metrics_enabled BOOLEAN DEFAULT 0,
            metrics_interval_ms INTEGER DEFAULT 1000,
            zones TEXT DEFAULT '{}',
            permissions TEXT DEFAULT '{}',
            auto_start BOOLEAN DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS processes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            project_name TEXT NOT NULL,
            display_name TEXT NOT NULL,
            command TEXT NOT NULL,
            env_vars TEXT DEFAULT '{}',
            zone_env_map TEXT DEFAULT '{}',
            run_order INTEGER DEFAULT 0,
            auto_start BOOLEAN DEFAULT 1,
            run_in_terminal BOOLEAN DEFAULT 0,
            FOREIGN KEY(project_name) REFERENCES projects(name) ON DELETE CASCADE
        );
        """)
        # Safe migration if upgrading from previous database version
        try:
            db.execute("ALTER TABLE processes ADD COLUMN run_in_terminal BOOLEAN DEFAULT 0")
        except sqlite3.OperationalError:
            pass

def get_all_projects():
    with _conn() as db:
        return [dict(r) for r in db.execute("SELECT * FROM projects ORDER BY name").fetchall()]

def get_project(name):
    with _conn() as db:
        row = db.execute("SELECT * FROM projects WHERE name=?", (name,)).fetchone()
    if not row: return None
    p = dict(row)
    p["zones"] = json.loads(p["zones"] or "{}")
    p["permissions"] = json.loads(p["permissions"] or "{}")
    return p

def upsert_project(name, log_level, log_path, metrics_enabled, metrics_interval_ms, zones, permissions, auto_start):
    with _conn() as db:
        try:
            db.execute(
                "INSERT INTO projects(name,log_level,log_path,metrics_enabled,metrics_interval_ms,zones,permissions,auto_start) VALUES(?,?,?,?,?,?,?,?)",
                (name, log_level, log_path, int(metrics_enabled), metrics_interval_ms, json.dumps(zones), json.dumps(permissions), int(auto_start)),
            )
        except sqlite3.IntegrityError:
            db.execute(
                "UPDATE projects SET log_level=?,log_path=?,metrics_enabled=?,metrics_interval_ms=?,zones=?,permissions=?,auto_start=? WHERE name=?",
                (log_level, log_path, int(metrics_enabled), metrics_interval_ms, json.dumps(zones), json.dumps(permissions), int(auto_start), name),
            )

def delete_project(name):
    with _conn() as db:
        db.execute("DELETE FROM projects WHERE name=?", (name,))
        db.execute("DELETE FROM processes WHERE project_name=?", (name,))

# --- Process CRUD ---
def get_processes(project_name):
    with _conn() as db:
        rows = db.execute("SELECT * FROM processes WHERE project_name=? ORDER BY run_order, id", (project_name,)).fetchall()
    out = []
    for r in rows:
        d = dict(r)
        d["env_vars"] = json.loads(d["env_vars"] or "{}")
        d["zone_env_map"] = json.loads(d["zone_env_map"] or "{}")
        out.append(d)
    return out

def upsert_process(pid, project_name, display_name, command, env_vars, zone_env_map, run_order, auto_start, run_in_terminal):
    with _conn() as db:
        if pid:
            db.execute(
                "UPDATE processes SET display_name=?,command=?,env_vars=?,zone_env_map=?,run_order=?,auto_start=?,run_in_terminal=? WHERE id=?",
                (display_name, command, json.dumps(env_vars), json.dumps(zone_env_map), run_order, int(auto_start), int(run_in_terminal), pid),
            )
        else:
            db.execute(
                "INSERT INTO processes(project_name,display_name,command,env_vars,zone_env_map,run_order,auto_start,run_in_terminal) VALUES(?,?,?,?,?,?,?,?)",
                (project_name, display_name, command, json.dumps(env_vars), json.dumps(zone_env_map), run_order, int(auto_start), int(run_in_terminal)),
            )

def delete_process(pid):
    with _conn() as db: db.execute("DELETE FROM processes WHERE id=?", (pid,))

init_db()

# ─────────────────────────────────────────────────────────────────────────────
# Supervisor Daemon
# ─────────────────────────────────────────────────────────────────────────────
class SupervisorDaemon:
    def __init__(self, project_name, log_level, log_path, metrics_interval_ms, metrics_enabled):
        self.project_name = project_name
        self.log_level = log_level
        self.log_path = log_path
        self.metrics_interval_ms = metrics_interval_ms
        self.metrics_enabled = metrics_enabled
        
        self.sock_path = f"/tmp/novabus_ctrl_{project_name}.sock"
        self.pid_path = f"/tmp/novabus_{project_name}.pid"
        
        self.manager_proc = None
        self.srv_sock = None
        
        self.client_conns = {}
        self.client_states = {}  # Tracks status per client name
        self.client_conns_lock = threading.Lock()
        
        self.running = False
        self.metrics_event = threading.Event()
        self.latest_metrics = None
        
        self.log_lines = []
        self.log_lock = threading.Lock()

    def _log(self, line: str):
        with self.log_lock:
            self.log_lines.append(line)
            if len(self.log_lines) > 200:
                self.log_lines = self.log_lines[-200:]
        print(line)

    def _cleanup_stale(self):
        for path in [self.pid_path, self.sock_path]:
            try: os.unlink(path)
            except OSError: pass

    def _kill_stale_manager(self):
        if not os.path.exists(self.pid_path):
            self._cleanup_stale()
            return
        try:
            with open(self.pid_path, "r") as f: old_pid = int(f.read().strip())
            os.kill(old_pid, signal.SIGTERM)
        except Exception: pass
        self._cleanup_stale()

    def start(self):
        if self.running: return True
        self._kill_stale_manager()
        
        self.running = True 
        
        # 1. Start Control Socket
        self.srv_sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.srv_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try: self.srv_sock.bind(self.sock_path)
        except OSError as e:
            self._log(f"[DAEMON] Failed to bind socket {self.sock_path}: {e}")
            self.running = False
            return False
            
        self.srv_sock.listen(32)
        threading.Thread(target=self._accept_loop, daemon=True).start()

        # 2. Spawn Rust Manager
        manager_bin = "./target/release/nova_bus_manager" if os.path.exists("./target/release/nova_bus_manager") else "./nova_bus_manager"
        cmd = [
            manager_bin,
            "--nova-bus-project", self.project_name,
            "--log-level", self.log_level,
            "--log-path", self.log_path,
            "--metrics-interval-ms", str(self.metrics_interval_ms),
            "--no-config"
        ]
        if self.metrics_enabled: cmd.append("--metrics-enabled")

        env = os.environ.copy()
        env["NOVA_BUS_PROJECT_NAME"] = self.project_name

        try:
            self.manager_proc = subprocess.Popen(
                cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1, env=env
            )
            with open(self.pid_path, "w") as f: f.write(str(self.manager_proc.pid))
        except Exception as e:
            self._log(f"[DAEMON] Failed to start manager: {e}")
            self.running = False
            return False

        threading.Thread(target=self._read_manager_output, daemon=True).start()
        threading.Thread(target=self._sync_db_state, daemon=True).start()
        
        return True

    def _sync_db_state(self):
        time.sleep(1.0) # Let Rust boot up
        if not self.running: return
        proj_data = get_project(self.project_name)
        if not proj_data: return

        self._log(f"[DAEMON] Syncing DB state to Manager '{self.project_name}'...")
        for zname, zcfg in proj_data.get('zones', {}).items():
            self.send_to_manager(f"CREATE_ZONE {zname} {json.dumps(zcfg)}")
            time.sleep(0.05)

        for proc_name, rules in proj_data.get('permissions', {}).items():
            for zname, level in rules.items():
                self.send_to_manager(f"PERMISSION_UPDATE {proc_name} {zname} {level}")
                time.sleep(0.05)
        self._log(f"[DAEMON] Database sync complete.")

    def stop(self):
        self.running = False
        self._broadcast("SHUTDOWN")
        self.send_to_manager("SHUTDOWN")
        if self.manager_proc:
            try: self.manager_proc.wait(timeout=2)
            except subprocess.TimeoutExpired: self.manager_proc.kill()
        try: self.srv_sock.close()
        except: pass
        self._cleanup_stale()

    def send_to_manager(self, cmd: str):
        if self.manager_proc and self.manager_proc.stdin and self.running:
            try:
                self.manager_proc.stdin.write(cmd + "\n")
                self.manager_proc.stdin.flush()
            except OSError: pass

    def _broadcast(self, msg: str):
        with self.client_conns_lock:
            for conn in self.client_conns.values():
                try: conn.sendall((msg + "\n").encode())
                except OSError: pass

    def _forward_to_client(self, name: str, msg: str):
        with self.client_conns_lock:
            conn = self.client_conns.get(name)
        if conn:
            try: conn.sendall((msg + "\n").encode())
            except OSError: pass

    def _accept_loop(self):
        while self.running:
            try: 
                conn, _ = self.srv_sock.accept()
                threading.Thread(target=self._handle_client, args=(conn,), daemon=True).start()
            except OSError: break

    def _handle_client(self, conn):
        name = None
        try:
            f = conn.makefile("rwb", buffering=0)
            line = f.readline().decode().strip()
            if not line.startswith("REGISTER "): return
            name = line[len("REGISTER "):].strip()

            with self.client_conns_lock:
                self.client_conns[name] = conn
                self.client_states[name] = {"status": "connected", "fault": None}

            self._log(f"[DAEMON] Client registered: {name}")

            proj_data = get_project(self.project_name)
            perms = proj_data.get("permissions", {}) if proj_data else {}
            p_perms = perms.get(name, {})
            d_perms = perms.get("default", {})
            
            lines = []
            for z in set(list(p_perms.keys()) + list(d_perms.keys())):
                p = p_perms.get(z, d_perms.get(z))
                if p and p not in ("deny", "no_access"): lines.append(f"PERMISSION {z} {p}")
            lines.append("READY")
            
            conn.sendall(("\n".join(lines) + "\n").encode())
            self.send_to_manager(f"REGISTER_CLIENT {name}")

            while self.running:
                line = f.readline()
                if not line: break
                cmd = line.decode().strip()
                
                if cmd.startswith("COMMAND "):
                    c = cmd[len("COMMAND "):].strip()
                    if c.startswith("CREATE ") or c.startswith("CREATE_ZONE ") or c.startswith("DESTROY ") or c.startswith("PERMISSION_UPDATE ") or c.startswith("GET_METRICS"):
                        self.send_to_manager(c)
                elif cmd.startswith("STATUS "):
                    status = cmd.split(" ", 1)[1] if " " in cmd else "unknown"
                    with self.client_conns_lock:
                        if name in self.client_states: self.client_states[name]["status"] = status
                    self._log(f"[CLIENT {name}] STATUS changed to: {status}")
                elif cmd.startswith("FAULT "):
                    fault = cmd.split(" ", 1)[1] if " " in cmd else "unknown"
                    with self.client_conns_lock:
                        if name in self.client_states: self.client_states[name]["fault"] = fault
                    self._log(f"[CLIENT {name}] ⚠️ FAULT REPORTED: {fault}")

        except Exception as e: 
            self._log(f"[DAEMON] Socket error for {name}: {e}")
        finally:
            if name:
                self._log(f"[DAEMON] Client disconnected: {name}")
                with self.client_conns_lock:
                    self.client_conns.pop(name, None)
                    self.client_states.pop(name, None)
            try: conn.close()
            except: pass

    def _read_manager_output(self):
        for raw in self.manager_proc.stdout:
            line = raw.strip()
            parts = line.split(None, 4)
            verb = parts[0] if parts else ""

            if verb == "METRICS" and len(parts) >= 2:
                self.latest_metrics = line[len("METRICS "):].strip()
                self.metrics_event.set()
                self._broadcast(line)
            elif verb == "PERMISSION_UPDATED" and len(parts) >= 4:
                self._forward_to_client(parts[1], f"PERMISSION_UPDATE {parts[2]} {parts[3]}")
            elif verb == "ZONE_EXPIRED_BROADCAST" and len(parts) >= 2:
                self._broadcast(f"ZONE_EXPIRED {parts[1]}")
            
            self._log(f"[MANAGER] {line}")

# ─────────────────────────────────────────────────────────────────────────────
# Process Runner
# ─────────────────────────────────────────────────────────────────────────────
class ProcessRunner:
    def __init__(self, project_name, process_configs):
        self.project_name = project_name
        self.configs = sorted(process_configs, key=lambda x: x.get("run_order", 0))
        self.results = {}
        self.procs = {}
        self._lock = threading.Lock()

    def run_all_async(self):
        threading.Thread(target=self._run_all, daemon=True).start()

    def run_single_async(self, cfg):
        threading.Thread(target=self._run_one_wrapper, args=(cfg,), daemon=True).start()

    def stop_all(self):
        with self._lock:
            for pid, proc in self.procs.items():
                if proc.poll() is None:
                    proc.terminate()
            self.results = {k: {"status": "stopped", "log": ["[SUPERVISOR] Process stopped manually."]} for k in self.results}

    def _run_all(self):
        for cfg in self.configs: self._run_one_wrapper(cfg)

    def _run_one_wrapper(self, cfg):
        pid = cfg["id"]
        with self._lock:
            if self.results.get(pid, {}).get("status") == "running": return
            self.results[pid] = {"status": "running", "log": []}
        ok = self._run_one(cfg)
        with self._lock:
            if self.results[pid]["status"] != "stopped":
                self.results[pid]["status"] = "ok" if ok else "error"

    def _run_one(self, cfg) -> bool:
        env = os.environ.copy()
        env["NOVA_BUS_PROJECT_NAME"] = self.project_name
        for k, v in cfg.get("env_vars", {}).items(): env[k] = str(v)
        for env_key, zone_name in cfg.get("zone_env_map", {}).items(): env[env_key] = str(zone_name)

        cmd = cfg["command"]
        pid = cfg["id"]
        
        try:
            # OPTION 1: Run in External Terminal
            if cfg.get("run_in_terminal"):
                launcher_cmd = ""
                script_path = ""
                
                if sys.platform == "win32":
                    script_path = os.path.join(tempfile.gettempdir(), f"novabus_run_{pid}.bat")
                    with open(script_path, 'w') as f:
                        f.write(f"@echo off\n{cmd}\npause")
                    launcher_cmd = f'start cmd /c "{script_path}"'
                elif sys.platform == "darwin":
                    script_path = os.path.join(tempfile.gettempdir(), f"novabus_run_{pid}.command")
                    with open(script_path, 'w') as f:
                        f.write(f"#!/bin/bash\n{cmd}\nexec bash")
                    os.chmod(script_path, 0o755)
                    launcher_cmd = f'open "{script_path}"'
                else:
                    # Linux Fallback
                    script_path = os.path.join(tempfile.gettempdir(), f"novabus_run_{pid}.sh")
                    with open(script_path, 'w') as f:
                        f.write(f"#!/bin/bash\n{cmd}\nexec bash")
                    os.chmod(script_path, 0o755)
                    launcher_cmd = f'gnome-terminal -- "{script_path}" || xterm -hold -e "{script_path}"'

                proc = subprocess.Popen(launcher_cmd, shell=True, env=env)
                with self._lock: 
                    self.procs[pid] = proc
                    self.results[pid]["log"].append("[SUPERVISOR] ✨ Launched safely in External Terminal.")
                    self.results[pid]["log"].append(f"Execute script path: {script_path}")
                proc.wait() 
                return True # Terminal launchers detach immediately usually

            # OPTION 2: Run in Background (Default)
            else:
                proc = subprocess.Popen(
                    cmd, shell=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env, bufsize=1
                )
                with self._lock: self.procs[pid] = proc
                for line in proc.stdout:
                    with self._lock:
                        self.results[pid]["log"].append(line.rstrip())
                        if len(self.results[pid]["log"]) > 100: self.results[pid]["log"] = self.results[pid]["log"][-100:]
                proc.wait()
                return proc.returncode == 0
                
        except Exception as e:
            with self._lock: self.results[pid]["log"].append(f"[ERROR] {e}")
            return False

    def stop(self, pid):
        with self._lock:
            if pid in self.procs and self.procs[pid].poll() is None:
                self.procs[pid].terminate()
            if pid in self.results:
                self.results[pid]["status"] = "stopped"
                self.results[pid]["log"].append("[SUPERVISOR] Stopped manually.")

    def get_result(self, pid):
        with self._lock: return dict(self.results.get(pid, {"status": "pending", "log": []}))

# ─────────────────────────────────────────────────────────────────────────────
# Global Registry & Auto-Start
# ─────────────────────────────────────────────────────────────────────────────
@st.cache_resource
def get_globals():
    return {"daemons": {}, "runners": {}, "autostarted": False}

GS = get_globals()

def execute_runtime_cmd(proj_name, cmd_str):
    if proj_name in GS["daemons"] and GS["daemons"][proj_name].running:
        GS["daemons"][proj_name].send_to_manager(cmd_str)
        return True, "Applied to live runtime."
    return False, "Saved to DB (Supervisor offline)."

def perform_auto_start():
    if GS["autostarted"]: return
    GS["autostarted"] = True
    for proj in get_all_projects():
        if proj.get("auto_start"):
            pname = proj["name"]
            d = SupervisorDaemon(pname, proj["log_level"], proj["log_path"], proj["metrics_interval_ms"], proj["metrics_enabled"])
            if d.start():
                GS["daemons"][pname] = d
                procs = [p for p in get_processes(pname) if p.get("auto_start")]
                if procs:
                    runner = ProcessRunner(pname, procs)
                    GS["runners"][pname] = runner
                    threading.Timer(1.5, runner.run_all_async).start()

perform_auto_start()

# ─────────────────────────────────────────────────────────────────────────────
# Streamlit UI
# ─────────────────────────────────────────────────────────────────────────────
st.set_page_config(page_title="NovaBus Advanced Supervisor", layout="wide", page_icon="🚌")

if "selected_project" not in st.session_state: 
    # Automatically select the project that was auto-booted (if any exists)
    auto_proj = next((p["name"] for p in get_all_projects() if p.get("auto_start")), None)
    st.session_state.selected_project = auto_proj

if "cmd_result" not in st.session_state: 
    st.session_state.cmd_result = None

# --- SIDEBAR ---
with st.sidebar:
    st.title("🚌 NovaBus Supervisor")
    
    projects_list = get_all_projects()
    project_names = [p["name"] for p in projects_list]
    
    selected = st.selectbox("Select Project", ["-- New Project --"] + project_names, 
                            index=(project_names.index(st.session_state.selected_project) + 1) 
                            if st.session_state.selected_project in project_names else 0)
    
    if selected != "-- New Project --":
        if st.session_state.selected_project != selected:
            st.session_state.selected_project = selected
            st.session_state.cmd_result = None
            st.rerun()
    else:
        if st.session_state.selected_project is not None:
            st.session_state.selected_project = None
            st.session_state.cmd_result = None
            st.rerun()

    st.markdown("---")
    st.subheader("🖥️ Active Supervisors")
    active_count = 0
    for pname, d in list(GS["daemons"].items()):
        if d.running:
            active_count += 1
            st.success(f"🟢 **{pname}** is running")
            if st.button(f"Stop {pname}", key=f"stop_{pname}"):
                d.stop()
                if pname in GS["runners"]: GS["runners"][pname].stop_all()
                del GS["daemons"][pname]
                st.rerun()
    if active_count == 0:
        st.caption("No supervisors running.")

# --- MAIN DASHBOARD ---
if st.session_state.cmd_result:
    if st.session_state.cmd_result[0]: st.success(f"✅ {st.session_state.cmd_result[1]}")
    else: st.warning(f"⚠️ {st.session_state.cmd_result[1]}")
    if st.button("Dismiss"):
        st.session_state.cmd_result = None
        st.rerun()

if not st.session_state.selected_project:
    st.title("Welcome to NovaBus Advanced Supervisor")
    st.info("👈 Create a new project or select an existing one from the sidebar.")
    
    st.subheader("Create Project")
    new_name = st.text_input("Project Name (e.g. robot_core)")
    if st.button("Create & Save", type="primary"):
        if new_name.strip():
            upsert_project(new_name.strip(), "info", "./logs/novabus/zones.log", False, 1000, {}, {}, False)
            st.session_state.selected_project = new_name.strip()
            st.rerun()
    st.stop()

current_proj = get_project(st.session_state.selected_project)
pname = current_proj['name']
daemon = GS["daemons"].get(pname)
is_running = daemon is not None and daemon.running

col_title, col_btn, col_del = st.columns([5, 3, 1])
with col_title:
    st.title(f"🎛️ Project: {pname}")
with col_btn:
    st.markdown("<br>", unsafe_allow_html=True)
    if is_running:
        if st.button("⏹️ STOP Supervisor", type="primary", use_container_width=True):
            daemon.stop()
            if pname in GS["runners"]: GS["runners"][pname].stop_all()
            del GS["daemons"][pname]
            st.rerun()
    else:
        if st.button("▶️ START Supervisor", type="primary", use_container_width=True):
            d = SupervisorDaemon(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_interval_ms"], current_proj["metrics_enabled"])
            if d.start():
                GS["daemons"][pname] = d
                st.session_state.cmd_result = (True, "Supervisor started successfully.")
            else:
                st.session_state.cmd_result = (False, "Failed to start supervisor.")
            st.rerun()
with col_del:
    st.markdown("<br>", unsafe_allow_html=True)
    if st.button("🗑️ Delete", type="secondary", use_container_width=True):
        if is_running: daemon.stop()
        if pname in GS["daemons"]: del GS["daemons"][pname]
        delete_project(pname)
        st.session_state.selected_project = None
        st.rerun()

st.markdown("---")

tab_zones, tab_runner, tab_live = st.tabs([
    "📍 Settings, Zones & Perms", "⚙️ Process Runner", "📡 Status"
])

# -------------------------------------------------------------------------
# TAB 1: ZONES & PERMISSIONS
# -------------------------------------------------------------------------
with tab_zones:
    with st.expander("🛠️ Core Settings", expanded=False):
        c_s1, c_s2 = st.columns(2)
        with c_s1:
            log_lvl = st.selectbox("Log Level", ["trace", "debug", "info", "warn", "error"], index=["trace", "debug", "info", "warn", "error"].index(current_proj["log_level"]))
            log_p = st.text_input("Log Path", value=current_proj["log_path"])
        with c_s2:
            auto_st = st.checkbox("Auto-start Supervisor on boot", value=bool(current_proj.get("auto_start")))
            met_en = st.checkbox("Enable Metrics", value=bool(current_proj["metrics_enabled"]))
            met_int = st.number_input("Metrics Interval (ms)", value=int(current_proj["metrics_interval_ms"]), min_value=500)
            
        if st.button("💾 Save Settings"):
            upsert_project(pname, log_lvl, log_p, met_en, met_int, current_proj["zones"], current_proj["permissions"], auto_st)
            st.session_state.cmd_result = (True, "Settings saved.")
            st.rerun()

    st.subheader("Configured Zones")
    zones_dict = current_proj.get('zones', {})
    perms_dict = current_proj.get('permissions', {})
    
    for zname, zcfg in zones_dict.items():
        with st.expander(f"🟢 **{zname}** | Size: {zcfg.get('size')} bytes"):
            c1, c2 = st.columns(2)
            c1.write(f"**Blackboard:** {zcfg.get('blackboard', False)}")
            c2.write(f"**TTL:** {zcfg.get('ttl_ms', 'None')} ms")
            
            if st.button("🗑️ Delete Zone", key=f"del_z_{zname}"):
                del zones_dict[zname]
                upsert_project(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_enabled"], current_proj["metrics_interval_ms"], zones_dict, perms_dict, current_proj["auto_start"])
                success, msg = execute_runtime_cmd(pname, f"DESTROY {zname}")
                st.session_state.cmd_result = (success, f"Deleted '{zname}'. {msg}")
                st.rerun()

            st.markdown("---")
            st.markdown("#### 🔐 Zone Permissions")
            zone_perms = {p: rules[zname] for p, rules in perms_dict.items() if zname in rules}
            
            # Find if a writer already exists for this zone
            writer_proc = next((p for p, lvl in zone_perms.items() if lvl in ("read_write", "write_only")), None)
            
            # 1. Show the Writer at the very top (if it exists)
            if writer_proc:
                pc1, pc2 = st.columns([8, 2])
                pc1.markdown(f"👑 **Writer Process:** `{writer_proc}` ➔ `{zone_perms[writer_proc]}`")
                if pc2.button("Revoke Writer", key=f"del_zp_{writer_proc}_{zname}"):
                    del perms_dict[writer_proc][zname]
                    if not perms_dict[writer_proc]: del perms_dict[writer_proc]
                    upsert_project(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_enabled"], current_proj["metrics_interval_ms"], zones_dict, perms_dict, current_proj["auto_start"])
                    execute_runtime_cmd(pname, f"PERMISSION_UPDATE {writer_proc} {zname} deny")
                    st.rerun()
            
            # 2. Show the Readers below
            for p, lvl in zone_perms.items():
                if p == writer_proc: continue # Skip the writer (already shown)
                pc1, pc2 = st.columns([8, 2])
                pc1.write(f"👁️ Reader: `{p}` ➔ `{lvl}`")
                if pc2.button("Revoke", key=f"del_zp_{p}_{zname}"):
                    del perms_dict[p][zname]
                    if not perms_dict[p]: del perms_dict[p]
                    upsert_project(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_enabled"], current_proj["metrics_interval_ms"], zones_dict, perms_dict, current_proj["auto_start"])
                    execute_runtime_cmd(pname, f"PERMISSION_UPDATE {p} {zname} deny")
                    st.rerun()
            
            # 3. Add New Permission Form
            c_p1, c_p2, c_p3 = st.columns([3, 3, 2])
            new_proc = c_p1.text_input("Process Name", key=f"pn_{zname}")
            
            # Filter dropdown: Hide 'write_only' completely. Only show 'read_write' if no writer exists!
            available_levels = ["read_only", "fake_data", "deny"]
            if not writer_proc:
                available_levels.insert(0, "read_write")
                
            new_lvl = c_p2.selectbox("Access Level", available_levels, key=f"pl_{zname}")
            c_p3.markdown("<br>", unsafe_allow_html=True)
            if c_p3.button("Apply Permission", key=f"pb_{zname}", type="primary"):
                if new_proc:
                    if new_proc not in perms_dict: perms_dict[new_proc] = {}
                    perms_dict[new_proc][zname] = new_lvl
                    upsert_project(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_enabled"], current_proj["metrics_interval_ms"], zones_dict, perms_dict, current_proj["auto_start"])
                    success, msg = execute_runtime_cmd(pname, f"PERMISSION_UPDATE {new_proc} {zname} {new_lvl}")
                    st.session_state.cmd_result = (success, f"Permission Applied. {msg}")
                    st.rerun()

    st.markdown("---")
    st.subheader("➕ Create New Zone")
    with st.form("add_zone_form", clear_on_submit=True):
        col_Z1, col_Z2 = st.columns(2)
        with col_Z1:
            z_name = st.text_input("Zone Name (e.g. camera_frames)")
            z_size = st.number_input("Size in Bytes (default 1MB)", value=1048576, min_value=4096)
        with col_Z2:
            z_ttl = st.number_input("TTL (ms, 0 = disabled)", value=0)
            st.markdown("<br>", unsafe_allow_html=True)
            z_blackboard = st.checkbox("Enable Blackboard Mode")

        if st.form_submit_button("Save & Create Zone"):
            if z_name:
                # Priority defaults to 'normal' in Rust; Validation defaults to 'off'
                new_zone = {"size": int(z_size), "blackboard": z_blackboard}
                if z_ttl > 0: new_zone["ttl_ms"] = int(z_ttl)
                
                zones_dict[z_name] = new_zone
                upsert_project(pname, current_proj["log_level"], current_proj["log_path"], current_proj["metrics_enabled"], current_proj["metrics_interval_ms"], zones_dict, perms_dict, current_proj["auto_start"])
                success, msg = execute_runtime_cmd(pname, f"CREATE_ZONE {z_name} {json.dumps(new_zone)}")
                st.session_state.cmd_result = (success, f"Zone '{z_name}' Created! {msg}")
                st.rerun()

# -------------------------------------------------------------------------
# TAB 2: PROCESS RUNNER
# -------------------------------------------------------------------------
with tab_runner:
    st.markdown("### Managed Processes")
    
    col_ra, col_rb = st.columns(2)
    with col_ra:
        if st.button("▶️ Run ALL Auto-Start Processes", type="primary", use_container_width=True, disabled=not is_running):
            procs = get_processes(pname)
            if procs:
                if pname not in GS["runners"]: GS["runners"][pname] = ProcessRunner(pname, procs)
                GS["runners"][pname].run_all_async()
                st.session_state.cmd_result = (True, "Processes launched.")
                st.rerun()
    with col_rb:
        if st.button("🔄 Refresh Process Logs", use_container_width=True): st.rerun()
        
    processes = get_processes(pname)
    runner = GS["runners"].get(pname)
    
    if processes:
        for proc in processes:
            pid = proc["id"]
            res = runner.get_result(pid) if runner else {"status": "pending", "log": []}
            icon = {"pending": "⏳", "running": "🔄", "ok": "✅", "error": "❌", "stopped": "⏹️"}.get(res["status"], "⏳")
            
            with st.expander(f"{icon} **{proc['display_name']}** — {res['status'].upper()}", expanded=(res["status"] in ("running", "error"))):
                
                term_badge = "🖥️ **Runs in External Terminal**" if proc.get("run_in_terminal") else "⚙️ **Runs in Background**"
                st.markdown(f"{term_badge} | **Cmd:** `{proc['command']}`")
                
                if res["log"]:
                    st.code("\n".join(res["log"][-30:]), language="text")
                elif not proc.get("run_in_terminal"):
                    st.caption("No output yet.")
                
                c_pr1, c_pr2, c_pr3 = st.columns(3)
                with c_pr1:
                    if res["status"] == "running":
                        if st.button(f"⏹️ Stop", key=f"stop_{pid}"):
                            runner.stop(pid)
                            st.rerun()
                    else:
                        if st.button(f"▶️ Run Now", key=f"run_{pid}", disabled=not is_running):
                            if not runner:
                                runner = ProcessRunner(pname, processes)
                                GS["runners"][pname] = runner
                            runner.run_single_async(proc)
                            st.rerun()
                with c_pr3:
                    if st.button(f"🗑️ Delete Process", key=f"delp_{pid}"):
                        delete_process(pid)
                        st.rerun()
    else:
        st.info("No processes configured. Add one below.")
        
    st.markdown("---")
    st.subheader("➕ Add Process")
    with st.form("add_proc_form", clear_on_submit=True):
        fc1, fc2 = st.columns(2)
        with fc1:
            p_display = st.text_input("Display Name", placeholder="e.g. Chat User")
            p_order = st.number_input("Run Order", value=len(processes) + 1, min_value=1)
            p_auto = st.checkbox("Auto-start with Supervisor", value=True)
            p_term = st.checkbox("🖥️ Run in an External Terminal Window", value=False, help="Enable this for interactive scripts (like chat programs) so you can type inputs.")
        with fc2:
            p_cmd = st.text_area("Command", placeholder="python3 chat.py", height=90)

        p_env_raw = st.text_area("Extra Env Vars (KEY=value)", placeholder="NOVA_VERBOSE=1", height=70)
        
        if st.form_submit_button("Save Process", type="primary"):
            if p_display and p_cmd:
                env_vars = {k.strip(): v.strip() for k, _, v in (l.partition("=") for l in p_env_raw.strip().splitlines()) if k}
                upsert_process(None, pname, p_display, p_cmd.strip(), env_vars, {}, int(p_order), p_auto, p_term)
                st.rerun()

# -------------------------------------------------------------------------
# TAB 3: LIVE STATUS
# -------------------------------------------------------------------------
with tab_live:
    col_l1, col_l2 = st.columns([8, 2])
    with col_l1:
        st.markdown("### 📡 Live Manager Status")
    with col_l2:
        if st.button("🔄 Refresh Data", type="primary", use_container_width=True): 
            st.rerun()
            
    if not is_running:
        st.error("Supervisor is currently offline. Start it to see live status.")
    else:
        # Request live zones from manager's memory
        daemon.send_to_manager("GET_METRICS")
        time.sleep(0.05) # Tiny wait for the async socket reply to arrive
        
        with daemon.client_conns_lock:
            clients = daemon.client_states.copy()
            
        # --- 1. Clients Block ---
        st.subheader("🖥️ Connected IPC Clients")
        if clients:
            for c_name, c_state in clients.items():
                status = c_state.get("status", "unknown")
                fault = c_state.get("fault")
                
                # Update colors for the new statuses
                if status in ("ready", "idle"):
                    color = "🟢"
                elif status == "initializing":
                    color = "🔵" # Blue means it's booting up
                else:
                    color = "🟡" # Busy or other states
                    
                if fault: color = "🔴"
                
                with st.container(border=True):
                    cl1, cl2, cl3 = st.columns([3, 3, 4])
                    cl1.markdown(f"#### {color} `{c_name}`")
                    cl2.markdown(f"**Status:** `{status}`")
                    if fault:
                        cl3.error(f"**FAULT:** {fault}")
                    else:
                        cl3.success("No active faults.")
        else:
            st.info("No IPC clients are currently connected to the control socket.")
            
        st.markdown("---")
        
        # --- 2. Live Zones Block ---
        st.subheader("📍 Live Zones (in Shared Memory)")
        metrics_raw = daemon.latest_metrics
        live_zones = []
        
        # Safely parse the JSON payload from the manager
        if metrics_raw:
            try:
                m_data = json.loads(metrics_raw)
                if "manager_metrics" in m_data:
                    # Payload from background reporting thread
                    z_list = m_data["manager_metrics"].get("zones", [])
                    if z_list and isinstance(z_list[0], dict):
                        live_zones = [z.get("name") for z in z_list]
                    else:
                        live_zones = z_list
                else:
                    # Payload from direct GET_METRICS command
                    live_zones = m_data.get("zones", [])
            except Exception:
                pass
        
        if live_zones:
            for lz in live_zones:
                st.markdown(f"🟢 `{lz}` is running in memory")
        else:
            st.info("No active zones reported by the manager.")
            
        st.markdown("---")
        
        # --- 3. Manager Logs Block ---
        st.subheader("📜 Manager Event Logs")
        with daemon.log_lock:
            logs = daemon.log_lines[-40:]
        st.code("\n".join(logs) if logs else "(no logs yet)", language="text")