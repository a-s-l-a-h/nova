// =============================================================================
// nova_bus\nova_bus_client\src\fake_data\builtin.rs
// =============================================================================
// Standard generators (random noise, sine waves, static bytes).
// Included to keep files explicitly defined as per your directory tree.
pub fn static_bytes_generator(size: usize) -> Vec<u8> {
    vec![0; size]
}