# NovaSupervisor

NovaSupervisor is the Phoenix LiveView control plane and process manager for the Nova IPC ecosystem. It acts as the central brain of the application, managing the lifecycle of the **NovaBus** manager, monitoring zone health, enforcing dynamic permissions, and launching developer applications .

## Features
* **Real-time LiveView Dashboard:** Monitor shared-memory zones, live metrics, and process health instantly via WebSockets.
* **Process Orchestration:** Automatically start, stop, and restart developer processes (Python, C++, Elixir, etc.) in exact dependency order.
* **Embedded Mnesia DB:** Zero-dependency, on-disk configuration storage.
* **Single Binary Deployment:** Uses `Burrito` to compile the entire Erlang VM, Phoenix app, and web assets into a single run-anywhere executable.

---

## 🚀 How to Run in Development

To run NovaSupervisor locally for development and UI modifications:

1. **Install Dependencies:**
   ```bash
   mix setup
   ```
2. **Start the Phoenix Server:**
   ```bash
   mix phx.server
   ```
  
3. **Access the Dashboard:**
   Open your browser and navigate to [http://localhost:4000](http://localhost:4000).

---

## 📦 How to Build the Single Executable (Burrito)

We use [Burrito](https://github.com/burrito-elixir/burrito) to package NovaSupervisor into a single cross-platform executable. This means you can drop the resulting file onto a robot or production server, and it will run without needing Elixir, Erlang, or Mix installed.

1. **Build the Release:**
   ```bash
   MIX_ENV=prod mix release nova_supervisor
   ```
2. **Locate the Binary:**
   Once compilation finishes, your single executable will be located in the `burrito_out/` directory (e.g., `burrito_out/nova_supervisor_linux_x86_64`).
3. **Run the Binary:**
   ```bash
   ./burrito_out/nova_supervisor_linux_x86_64
   ```

*Note: The local Mnesia database will be automatically created in a `nova_data/` folder next to wherever you run the executable.*

---

## 📡 NovaBus ↔ Supervisor Communication Protocol

NovaSupervisor does **not** link directly to Rust via NIFs (which can crash the Erlang VM). Instead, it spawns `nova_bus_manager` as an OS process and communicates securely over standard I/O (`stdin` / `stdout`), while data payloads travel over zero-copy shared memory.

### Supervisor → Manager Commands (Sent via `stdin`)
The Elixir supervisor sends strict, newline-terminated commands to control the IPC state:

* **Create a dynamic zone:**
  `CREATE_ZONE <zone_name> {"size": 1048576, "blackboard": false}`
* **Destroy a zone:**
  `DESTROY <zone_name>`
* **Update Permissions Dynamically:**
  `PERMISSION_UPDATE <process_name> <zone_name> <permission_level>`
  *(Levels: `read_write`, `read_only`, `write_only`, `fake_data`, `deny`, `no_access`)*
* **Request Telemetry/Metrics:**
  `GET_METRICS`
* **Graceful Shutdown:**
  `SHUTDOWN`

### Manager → Supervisor Responses (Received via `stdout`)
The Rust manager asynchronously pushes state changes and alerts back to Elixir:

* **Boot Confirmation:**
  `READY`
* **Metrics Payload (JSON):**
  `METRICS {"manager_metrics": {"active_zones_count": 2, "zones": [...]}}`
* **Watchdog / Health Alert:**
  `HEALTH_FAIL camera_frames 1500ms elapsed (limit 1000ms)`
* **Zone Announcements:**
  `ZONE_CREATED chat_commands 1048576`
  `ZONE_EXPIRED chat_telemetry`
```

### 💻 Optional: Integrated IDE Support (code-server)

If you want to use the built-in, web-based IDE within the Nova GUI, you need to manually add `code-server` to your deployment directory after building the standalone application.

1. Go to the [code-server GitHub Releases page](https://github.com/coder/code-server/releases).
2. Find and download the standalone Linux `.tar.gz` release that matches your architecture (e.g., `code-server-<version>-linux-amd64.tar.gz`).
3. Extract the downloaded archive.
4. Rename the newly extracted folder to exactly `code-server`.
5. Create a folder named `nova_tools` next to your Nova executable, and move the `code-server` folder inside it.


### 📂 Final Directory Tree
When deploying or run Nova ecosystem, your folder structure should look exactly like this. *(Note: `nova_data` is created automatically on first boot).*

```text
nova_project_folder/
├── nova_supervisor_linux_x86_64      <-- Your Burrito executable (Control Plane)
├── nova_bus_manager                  <-- Compiled Rust Daemon (Data Plane)
├── libnova_bus_c_api.so              <-- C-ABI Shared Library (for Python/C++ clients)
├── nova_data/                        <-- (Auto-generated) Mnesia DB files
└── nova_tools/                       <-- (Manually created)
    └── code-server/                  <-- Extracted & renamed code-server folder
        ├── bin/
        │   └── code-server           <-- The actual executable Nova looks for
        ├── lib/
        ├── node/
        └── package.json
```