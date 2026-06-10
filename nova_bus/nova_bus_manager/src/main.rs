// =============================================================================
// nova_bus_manager/src/main.rs
// =============================================================================

mod manager;
mod zone_lifecycle;
mod permission_enforcer;
mod stdio_protocol;
mod metrics_reporter;
mod health_monitor;

use clap::Parser;
use nova_bus_core::config::nova_bus_config::NovaBusConfig;
use nova_bus_core::error::Result;
use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::nova_bus_log;

#[derive(Parser, Debug)]
#[command(author, version, about = "NovaBus Manager - Background Daemon")]
struct Args {
    #[arg(long)]
    config: Option<String>,

    #[arg(long)]
    config_file: Option<String>,

    /// Ignore file and start with an empty configuration
    #[arg(long)]
    no_config: bool,

    /// Optional project name (Overrides JSON config)
    #[arg(long = "nova-bus-project")]
    project: Option<String>,

    #[arg(long)]
    log_level: Option<String>,

    #[arg(long)]
    log_path: Option<String>,

    #[arg(long)]
    metrics_enabled: bool,

    #[arg(long)]
    metrics_interval_ms: Option<u64>,
}

fn main() {
    let args = Args::parse();
    //let level = parse_log_level(&args.log_level);
    //// We will parse the log level AFTER loading the config

    let config = match load_config(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[nova_bus_manager] FATAL: failed to load config: {e}");
            std::process::exit(1);
        }
    };

    // ── Strict Project Name Resolution ──
    let project_name = if let Some(ref p) = args.project {
        p.clone() // 1. CLI Argument
    } else if let Some(ref p) = config.nova_bus.project_name {
        p.clone() // 2. JSON Config
    } else {
        // 3. Error out immediately
        eprintln!("[nova_bus_manager] FATAL: Project name missing! Provide via --nova-bus-project or in the JSON config.");
        std::process::exit(1);
    };

    // Force it into the environment so internal nova_bus_core functions use it natively
    std::env::set_var("NOVA_BUS_PROJECT_NAME", &project_name);

    let level = parse_log_level(&config.nova_bus.log_level);
    if let Err(e) = nova_bus_core::logging::nova_bus_log::init(&config.nova_bus.log_path, level) {
        eprintln!("[nova_bus_manager] FATAL: failed to initialise logger: {e}");
        std::process::exit(1);
    }

    // FIXED: Moved 'project' inside 'context' JSON payload to respect macro rules
    nova_bus_log!(
        Level::Info, 
        "nova_bus_manager starting", 
        context = serde_json::json!({ "project": project_name })
    );

    match crate::manager::run(config) {
        Ok(()) => nova_bus_log!(Level::Info, "nova_bus_manager shutdown complete"),
        Err(e) => {
            nova_bus_log!(Level::Error, "nova_bus_manager fatal error", context = serde_json::json!({ "error": e.to_string() }));
            std::process::exit(1);
        }
    }
}

fn load_config(args: &Args) -> Result<NovaBusConfig> {
    // 1. Load base config (or empty if --no-config is passed)
    let mut config = if args.no_config {
        NovaBusConfig {
            nova_bus: nova_bus_core::config::nova_bus_config::NovaBusSettings {
                project_name: None,
                version: "1.0.0".to_string(),
                log_path: "./logs/novabus/zones.log".to_string(),
                log_level: "info".to_string(),
                metrics_enabled: false,
                metrics_interval_ms: 1000,
            },
            zones: Default::default(),
            permissions: Default::default(),
        }
    } else if let Some(json_str) = &args.config {
        NovaBusConfig::from_json_str(json_str)?
    } else if let Some(path) = &args.config_file {
        NovaBusConfig::from_file(path)?
    } else {
        NovaBusConfig::from_file("novabus.json").unwrap_or_else(|_| {
            NovaBusConfig {
                nova_bus: nova_bus_core::config::nova_bus_config::NovaBusSettings {
                    project_name: None,
                    version: "1.0.0".to_string(),
                    log_path: "./logs/novabus/zones.log".to_string(),
                    log_level: "info".to_string(),
                    metrics_enabled: false,
                    metrics_interval_ms: 1000,
                },
                zones: Default::default(),
                permissions: Default::default(),
            }
        })
    };

    // 2. Override with CLI arguments if provided
    if let Some(level) = &args.log_level { config.nova_bus.log_level = level.clone(); }
    if let Some(path) = &args.log_path { config.nova_bus.log_path = path.clone(); }
    if args.metrics_enabled { config.nova_bus.metrics_enabled = true; }
    if let Some(ms) = args.metrics_interval_ms { config.nova_bus.metrics_interval_ms = ms; }

    Ok(config)
}

fn parse_log_level(s: &str) -> Level {
    match s.to_lowercase().as_str() {
        "trace" => Level::Trace,
        "debug" => Level::Debug,
        "warn"  => Level::Warn,
        "error" => Level::Error,
        _       => Level::Info,
    }
}