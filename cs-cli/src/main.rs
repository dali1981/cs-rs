// cs-cli: Command-line interface for options volatility strategy backtesting and research

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    cs_cli::run().await
}
