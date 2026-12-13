use std::path::PathBuf;

use kronis_telemetry_hub::{run_hub, HubConfig, DEFAULT_HUB_ADDR};

#[tokio::main]
async fn main() {
    let bind_addr = std::env::var("KRONIS_HUB_ADDR").unwrap_or_else(|_| DEFAULT_HUB_ADDR.to_string());
    let data_dir = std::env::var("KRONIS_HUB_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let require_signature = std::env::var("KRONIS_HUB_REQUIRE_SIG")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    eprintln!(
        "kronis-telemetry-hub listening on {} (data_dir={}, require_signature={})",
        bind_addr,
        data_dir.display(),
        require_signature
    );

    let config = HubConfig {
        bind_addr,
        data_dir,
        require_signature,
    };
    if let Err(err) = run_hub(config).await {
        eprintln!("kronis-telemetry-hub error: {err}");
        std::process::exit(1);
    }
}
