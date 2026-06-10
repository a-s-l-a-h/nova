# NovaBus

NovaBus is a robust, managed Inter-Process Communication (IPC) framework designed for high-performance, multi-process robotics and AI applications. 

While **[iceoryx2](https://github.com/eclipse-iceoryx/iceoryx2)** does the heavy lifting of providing true zero-copy shared memory transport, **NovaBus** acts as the intelligent management layer on top. It transforms raw shared memory into a secure, observable, and friendly ecosystem.

## What NovaBus Offers

NovaBus wraps the zero-copy transport layer to provide  process management:

*   **Dedicated Control Plane:** NovaBus completely separates the Control Plane (Unix sockets) from the Data Plane (shared memory). Your developer processes maintain 100% control over `stdin` and `stdout` for their own logs, TUIs, or REST endpoints.
*   **Dynamic Role-Based Permissions:** The NovaSupervisor can dynamically assign permissions at runtime. A process can be granted `ReadWrite`, `ReadOnly`, `WriteOnly`, `Deny`, or `NoAccess` to any zone.
*   **Fake Data Interception (`FakeData` mode):** If a physical sensor disconnects or a developer lacks hardware, NovaBus can instantly downgrade their permission to `FakeData`. The IPC read calls will silently return locally generated, plausible mock data preventing the application from crashing.
*   **Millisecond Stall Detection (Watchdogs):** Both the Client and Manager continuously monitor the flow of data. If a high-priority publisher (like a camera driver) misses its expected interval, NovaBus automatically reports a fault.
*   **Blackboard Mode:** Special zones can be configured as "Blackboards" (History size = 1). Late-joining subscribers instantly receive the last known state (perfect for configuration zones or robot state), without waiting for the next publish cycle.
*   **Universal C-ABI Bindings:** Native wrappers allowing seamless zero-copy integration with Python, C, C++, Go, and Elixir—without data type definitions bleeding into the IPC layer.

## Architecture Structure

*   `nova_bus_core`: Shared primitives, logging (JSON structured), metrics, and transport wrappers.
*   `nova_bus_manager`: Standalone daemon tracking zone lifecycles, health, and permissions.
*   `nova_bus_client`: The Rust library embedded into developer processes.
*   `nova_bus_bindings`: The C ABI exposing NovaBus to the rest of the world.

```bash
cd nova_bus
cargo build --release
```

