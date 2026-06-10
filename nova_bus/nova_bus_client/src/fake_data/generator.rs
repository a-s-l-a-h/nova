// =============================================================================
// nova_bus\nova_bus_client\src\fake_data\generator.rs
// =============================================================================
use nova_bus_core::transport::subscriber_handle::ReceivedData;
use nova_bus_core::zone::zone_info::now_ns;

/// Intercepts a read call and generates safe plausible data.
/// Protects processes from crashing when physical sensors are detached.
pub fn generate_fake_payload(_zone: &str) -> ReceivedData {
    // In a full implementation, this looks up the schema definition
    // and invokes the registered generator. 
    ReceivedData {
        bytes: vec![0x00, 0x00, 0x00, 0x00], // Dummy zeroed buffer
        received_at_ns: now_ns(),
    }
}