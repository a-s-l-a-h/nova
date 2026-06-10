// =============================================================================
// nova_bus_core/src/transport/mod.rs
// =============================================================================
// Re-exports the iceoryx2 wrapper sub-modules.
//
// Why these wrappers exist:
//   - iceoryx2 uses generic type parameters heavily (ServiceType, etc.)
//     that would bleed throughout nova_bus if used directly.
//   - Wrappers give us a stable surface to change if iceoryx2 API evolves.
//   - Error conversion is centralised here, not scattered in each call site.
// =============================================================================

pub mod node_handle;
pub mod publisher_handle;
pub mod subscriber_handle;