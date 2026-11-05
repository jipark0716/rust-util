use clap::CommandFactory;
use clap_complete::Shell;

#[derive(clap::Args)]
pub struct Args {
    /// 자동완성 스크립트를 생성할 셸
    #[arg(long, short = 's')]
    pub shell: Shell,
}

pub fn run<C: CommandFactory>(args: Args) -> anyhow::Result<()> {
    let mut cmd = C::command();
    let name = cmd.get_name().to_string();
    clap_complete::generate(args.shell, &mut cmd, name, &mut std::io::stdout());
    Ok(())
}
