use vinyl_player_backend::{core::config::AppConfig, server::run_server};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let config = AppConfig::load();
    if let Err(e) = run_server(config).await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
