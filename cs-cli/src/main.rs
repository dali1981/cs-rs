// cs-cli: Command-line interface for calendar spread backtesting

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    cs_cli::run().await
}
