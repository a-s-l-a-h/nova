// =============================================================================
// nova_bus\nova_bus_client\src\client_state.rs
// =============================================================================
// Global singleton for the developer's process.
// Stores the node handle, local metrics, and permission cache.
// =============================================================================

use std::sync::OnceLock;
//use parking_lot::RwLock;

use nova_bus_core::error::NovaBusError;
use nova_bus_core::permission::permission_cache::PermissionCache;
use nova_bus_core::transport::node_handle::NodeHandle;
use nova_bus_core::metrics::process_metrics::ProcessMetrics;

/// The singleton state holding the IPC node.
pub static PROCESS_STATE: OnceLock<ProcessState> = OnceLock::new();

/// Holds everything a developer process needs to communicate over NovaBus.
pub struct ProcessState {
    /// The iceoryx2 IPC node handle for this specific OS process.
    pub node: NodeHandle,
    
    /// Thread-safe local cache of permissions assigned by NovaSupervisor.
    pub permissions: PermissionCache,
    
    /// Aggregated metrics for this process, flushed periodically.
    pub metrics: ProcessMetrics,
}

impl ProcessState {
    /// Initialize the global state. Fails if called twice.
    pub fn init(node_name: &str) -> Result<(), NovaBusError> {
    // Require project name — fail fast if not set
    let project_name = std::env::var("NOVA_BUS_PROJECT_NAME").map_err(|_| NovaBusError::Internal {
        context: "NOVA_BUS_PROJECT_NAME env var not set. Set via: export NOVA_BUS_PROJECT_NAME=my_project OR use --nova-bus-project=my_project".into(),
    })?;
    
    let node = NodeHandle::create(node_name, project_name)?;
        let state = ProcessState {
            node,
            permissions: PermissionCache::new(),
            metrics: ProcessMetrics::new(),
        };
        
        PROCESS_STATE.set(state).map_err(|_| nova_bus_core::error::NovaBusError::Internal { 
            context: "PROCESS_STATE already initialized".into() 
        })?;
        Ok(())
    }

    /// Retrieve a reference to the global state. 
    /// Panics if `connect()` hasn't been called.
    pub fn get() -> &'static ProcessState {
        PROCESS_STATE.get().expect("nova_bus_client not connected! Call connect() first.")
    }
    /// Safely retrieve the global state without panicking if not connected.
    pub fn get_if_initialized() -> Option<&'static ProcessState> {
        PROCESS_STATE.get()
    }
}