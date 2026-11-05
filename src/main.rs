mod commands;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "util", version, about = "유틸리티 CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 베스천을 경유해 여러 서버에 명령어를 실행하고 결과를 JSON 배열로 출력
    SshBroadcast(commands::ssh_broadcast::Args),
    /// 셸 자동완성 스크립트 출력
    Completion(commands::completion::Args),
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::SshBroadcast(args) => commands::ssh_broadcast::run(args).await,
        Commands::Completion(args) => commands::completion::run::<Cli>(args),
    }
}
