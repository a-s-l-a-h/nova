
# 🌌 Nova Ecosystem

**Nova** is a next-generation, multi-process framework designed for high-performance robotics, autonomous systems, and AI edge computing. 

Modern robotics requires moving massive amounts of data (like uncompressed 4K camera frames or point clouds) at zero latency, while simultaneously ensuring bulletproof fault tolerance, process orchestration, and observability. Nova solves this by strictly separating the **Data Plane** from the **Control Plane**.

---

## 🏗️ Architecture Overview

Nova is split into two co-dependent halves:

1. **The Nervous System: NovaBus (Data Plane)**
2. **The Brain: NovaSupervisor (Control Plane)**

```text
 ┌────────────────────────────────────┐       stdio       ┌─────────────────────────────────┐
 │        NovaSupervisor (Elixir)     │ ◄───────────────► │    NovaBus Manager (Rust)       │
 │                                    │                   │                                 │
 │  • Phoenix LiveView Web UI         │                   │  • Manages iceoryx2 Services    │
 │  • Process Lifecycle (Start/Stop)  │                   │  • Enforces IPC Permissions     │
 │  • Embedded 'code-server' IDEs     │                   │  • Health & Stall Watchdogs     │
 └─────────────────┬──────────────────┘                   └────────────────┬────────────────┘
                   │                                                       │
             spawns & monitors                                     allocates & manages
                   │                                                       │
                   ▼                                                       v
 ┌────────────────────────────────────┐      zero-copy    ┌─────────────────────────────────┐
 │   Developer Process (Python/C++)   │ ◄───────────────► │     Shared Memory (iceoryx2)    │
 │                                    │                   │                                 │
 │  • Uses NovaBus C-ABI bindings     │                   │  • /nova_bus/project/camera     │
 │  • Zero serialization overhead     │                   │  • /nova_bus/project/lidar      │
 └────────────────────────────────────┘                   └─────────────────────────────────┘
```

### 🦀 [NovaBus (`/nova_bus`)](./nova_bus/README.md)
Built in **Rust** on top of `iceoryx2`, NovaBus provides true zero-copy shared memory communication. Data never leaves RAM and requires zero serialization overhead to transport. 
*   **Language Agnostic:** Provides a highly stable **C ABI** allowing Python, C++, Go, and Elixir processes to communicate instantly.
*   **Smart Management:** Adds Blackboard modes, millisecond-level stall detection (watchdogs), and dynamic role-based access control (RBAC) on top of raw shared memory.

### 💧 [NovaSupervisor (`/nova_supervisor`)](./nova_supervisor/README.md)
Built in **Elixir/Phoenix**, taking advantage of the Erlang VM's legendary fault tolerance. 
*   **Web Dashboard:** Provides a real-time, WebSocket-driven control panel to visualize metrics, read logs, and manipulate the system.
*   **Orchestration:** Automatically boots processes in the correct dependency order. If a process crashes, the supervisor knows exactly how to handle it.
*   **Developer Experience:** Can dynamically spin up browser-based `code-server` (VS Code) instances injected directly into a worker's environment for immediate remote debugging.

---

## ✨ Key Capabilities

* **Hot-Swappable Permissions:** Revoke a misbehaving AI module's write access to the robot's hardware in real-time from the web UI, without restarting the process.
* **Single Binary Deploy:** The entire Supervisor (Erlang VM, Web Server, DB, UI) compiles down into a single native executable using Burrito. Drop it onto a robot and run it. No dependencies required.

---

## 🧭 Repository Navigation & Getting Started

Because Nova uses two entirely different toolchains (Cargo/Rust and Mix/Elixir), build instructions are kept in their respective directories.

1. **To build the IPC layer and C bindings:**
   👉 Go to [`nova_bus/README.md`](./nova_bus/README.md)
2. **To build the C-API integration:**
   👉 Go to [`nova_bus/nova_bus_bindings/c_api/README.md`](./nova_bus/nova_bus_bindings/c_api/README.md)
3. **To run the Web UI and Orchestrator:**
   👉 Go to [`nova_supervisor/README.md`](./nova_supervisor/README.md)

---

## 🤝 Philosophy
* **Rust** is used where predictable performance, memory safety, and raw speed are mandatory (Data plane).
* **Elixir** is used where fault tolerance, concurrency, UI rendering, and orchestration are mandatory (Control plane).
* **Developer Languages (Python/C++)** are left entirely up to the user to write their actual robotics/AI logic.
```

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

## 🎥 Demo

A single camera node publishes frames through Nova IPC while multiple independent processes subscribe and perform different operations in parallel.

https://github.com/user-attachments/assets/9d86e4c6-fda9-48aa-9402-df3cd5067733

**What's happening in this demo?**

- One camera publisher
- Shared memory transport via NovaBus
- Pub/Sub frame distribution
- Independent processing nodes
- Real-time computer vision pipeline
- Processes remain fully decoupled

```text
Camera Node
     │
     ▼
camera_frames
     │
 ┌───┴─────────┐
 ▼             ▼

Cartoon      Other CV
 Node         Nodes
```


---

## 🚀 Roadmap

- cgroups-based CPU & memory limiting
- Resource quotas per process
- Podman container support
- Container orchestration from NovaSupervisor
- Enhanced deployment workflows
