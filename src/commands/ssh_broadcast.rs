use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, bail};
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::{ChannelMsg, client};
use indicatif::{ProgressBar, ProgressStyle};
use serde::Serialize;

#[derive(clap::Args)]
pub struct Args {
    /// 실행할 명령어
    #[arg(long)]
    pub command: String,

    /// 목적지 (여러 번 지정 가능). 형식:
    /// user@host[:port][,pem경로] 또는 "ssh -i pem [-p port] user@host".
    /// pem 경로를 생략하면 --identity 값을 사용
    #[arg(long = "target", short = 't', required = true)]
    pub targets: Vec<Target>,

    /// 목적지 기본 pem 키 경로 (target에 pem이 없을 때 사용)
    #[arg(long, short = 'i', value_hint = clap::ValueHint::FilePath)]
    pub identity: Option<PathBuf>,

    /// 베스천 호스트 (ip or domain)
    #[arg(long, env = "SSH_BASTION_HOST")]
    pub bastion_host: String,

    /// 베스천 포트
    #[arg(long, env = "SSH_BASTION_PORT", default_value_t = 22)]
    pub bastion_port: u16,

    /// 베스천 사용자
    #[arg(long, env = "SSH_BASTION_USER")]
    pub bastion_user: String,

    /// 베스천 비밀번호
    #[arg(long, env = "SSH_BASTION_PASS", hide_env_values = true)]
    pub bastion_pass: String,

    /// 목적지별 타임아웃(초)
    #[arg(long, default_value_t = 30)]
    pub timeout: u64,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub identity: Option<PathBuf>,
}

impl FromStr for Target {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed == "ssh" || trimmed.starts_with("ssh ") || trimmed.contains(char::is_whitespace) {
            parse_ssh_command(trimmed)
        } else {
            parse_compact(trimmed)
        }
        .map_err(|e| format!("'{s}': {e}"))
    }
}

/// `user@host[:port][,pem경로]` 형식
fn parse_compact(s: &str) -> Result<Target, String> {
    let (addr, identity) = match s.split_once(',') {
        Some((a, p)) => (a, Some(expand_tilde(p.trim()))),
        None => (s, None),
    };
    let (user, host_port) = addr
        .trim()
        .split_once('@')
        .ok_or("user@host 형식이어야 합니다")?;
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, parse_port(p)?),
        None => (host_port, 22),
    };
    build_target(Some(user), host, port, identity)
}

/// `ssh -i pem [-p port] [-l user] user@host` 형식
fn parse_ssh_command(s: &str) -> Result<Target, String> {
    let tokens = shlex::split(s).ok_or("따옴표가 올바르게 닫히지 않았습니다")?;
    let mut iter = tokens.into_iter().peekable();
    if iter.peek().map(String::as_str) == Some("ssh") {
        iter.next();
    }

    let mut identity = None;
    let mut port = None;
    let mut login = None;
    let mut dest = None;

    while let Some(tok) = iter.next() {
        // -i/-p/-l 은 붙여 쓴 형태(-ikey.pem, -p2222)도 허용
        let mut take_value = |flag: &str| -> Result<String, String> {
            match tok.strip_prefix(flag).filter(|v| !v.is_empty()) {
                Some(v) => Ok(v.to_string()),
                None => iter.next().ok_or(format!("{flag} 뒤에 값이 필요합니다")),
            }
        };
        if tok.starts_with("-i") {
            identity = Some(expand_tilde(&take_value("-i")?));
        } else if tok.starts_with("-p") {
            port = Some(parse_port(&take_value("-p")?)?);
        } else if tok.starts_with("-l") {
            login = Some(take_value("-l")?);
        } else if tok.starts_with('-') {
            // 값을 받는 기타 ssh 옵션은 값까지 건너뜀, 나머지 플래그는 무시
            let takes_arg = matches!(
                tok.as_str(),
                "-o" | "-J" | "-F" | "-b" | "-c" | "-D" | "-E" | "-L" | "-R" | "-m" | "-O"
                    | "-Q" | "-S" | "-W" | "-w" | "-B" | "-e"
            );
            if takes_arg {
                iter.next();
            }
        } else if dest.is_none() {
            dest = Some(tok);
        } else {
            return Err("목적지 뒤에 원격 명령어는 지원하지 않습니다 (--command 사용)".into());
        }
    }

    let dest = dest.ok_or("목적지(user@host)가 없습니다")?;
    let dest = dest.strip_prefix("ssh://").unwrap_or(&dest);
    let (user, host_port) = match dest.split_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, dest),
    };
    // ssh 목적지는 host만 허용하지만 ssh:// 형식의 host:port 도 받아줌
    let (host, dest_port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, Some(parse_port(p)?)),
        None => (host_port, None),
    };
    let user = login.as_deref().or(user);
    build_target(user, host, port.or(dest_port).unwrap_or(22), identity)
}

fn build_target(
    user: Option<&str>,
    host: &str,
    port: u16,
    identity: Option<PathBuf>,
) -> Result<Target, String> {
    let user = user.filter(|u| !u.is_empty()).ok_or("user가 필요합니다")?;
    if host.is_empty() {
        return Err("host가 비어 있습니다".into());
    }
    Ok(Target {
        user: user.to_string(),
        host: host.to_string(),
        port,
        identity,
    })
}

fn parse_port(p: &str) -> Result<u16, String> {
    p.parse().map_err(|_| format!("잘못된 포트 '{p}'"))
}

fn expand_tilde(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join(rest),
            None => PathBuf::from(p),
        },
        None if p == "~" => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| p.into()),
        None => PathBuf::from(p),
    }
}

#[derive(Serialize)]
struct ExecResult {
    host: String,
    success: bool,
    error: Option<String>,
    output: String,
}

struct Client;

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

pub async fn run(args: Args) -> anyhow::Result<()> {
    let config = Arc::new(client::Config::default());
    let timeout = Duration::from_secs(args.timeout);

    // 진행 상황은 stderr에 표시 (stdout JSON과 분리, 터미널이 아니면 자동으로 숨김)
    let pb = ProgressBar::new(args.targets.len() as u64)
        .with_prefix("0 ✘0")
        .with_message(format!("베스천 접속 중 ({})", args.bastion_host));
    pb.set_style(
        ProgressStyle::with_template(
            "{spinner:.green} [{elapsed_precise}] [{bar:30.cyan/blue}] {pos}/{len} ✔{prefix} {msg}",
        )
        .expect("valid template")
        .progress_chars("=> "),
    );
    pb.enable_steady_tick(Duration::from_millis(100));
    let ok_count = Arc::new(AtomicUsize::new(0));
    let fail_count = Arc::new(AtomicUsize::new(0));

    let results = match tokio::time::timeout(timeout, connect_bastion(&args, config.clone())).await
    {
        Ok(Ok(bastion)) => {
            let bastion = Arc::new(bastion);
            pb.set_message("실행 중");
            let default_identity = args
                .identity
                .as_ref()
                .map(|p| expand_tilde(&p.to_string_lossy()));
            let tasks: Vec<_> = args
                .targets
                .iter()
                .cloned()
                .map(|target| {
                    let bastion = bastion.clone();
                    let config = config.clone();
                    let command = args.command.clone();
                    let identity = target.identity.clone().or_else(|| default_identity.clone());
                    let pb = pb.clone();
                    let ok_count = ok_count.clone();
                    let fail_count = fail_count.clone();
                    tokio::spawn(async move {
                        let res = tokio::time::timeout(
                            timeout,
                            exec_on_target(&bastion, config, &target, identity, &command),
                        )
                        .await
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("타임아웃 ({}초)", timeout.as_secs())));
                        let result = to_result(&target, res);
                        if result.success {
                            ok_count.fetch_add(1, Ordering::Relaxed);
                        } else {
                            fail_count.fetch_add(1, Ordering::Relaxed);
                        }
                        pb.set_prefix(format!(
                            "{} ✘{}",
                            ok_count.load(Ordering::Relaxed),
                            fail_count.load(Ordering::Relaxed)
                        ));
                        pb.set_message(format!("완료: {}", target.host));
                        pb.inc(1);
                        result
                    })
                })
                .collect();

            let mut results = Vec::with_capacity(tasks.len());
            for (task, target) in tasks.into_iter().zip(&args.targets) {
                results.push(task.await.unwrap_or_else(|e| {
                    to_result(target, Err(anyhow::anyhow!("작업 실패: {e}")))
                }));
            }
            results
        }
        Ok(Err(e)) => fail_all(&args.targets, &format!("베스천 접속 실패: {e:#}")),
        Err(_) => fail_all(
            &args.targets,
            &format!("베스천 접속 타임아웃 ({}초)", timeout.as_secs()),
        ),
    };

    pb.finish_and_clear();
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}

async fn connect_bastion(
    args: &Args,
    config: Arc<client::Config>,
) -> anyhow::Result<client::Handle<Client>> {
    let mut session = client::connect(
        config,
        (args.bastion_host.as_str(), args.bastion_port),
        Client,
    )
    .await
    .with_context(|| format!("{}:{} 연결 실패", args.bastion_host, args.bastion_port))?;
    let auth = session
        .authenticate_password(&args.bastion_user, &args.bastion_pass)
        .await?;
    if !auth.success() {
        bail!("베스천 비밀번호 인증 실패");
    }
    Ok(session)
}

/// 성공 시 (exit status, 출력) 반환
async fn exec_on_target(
    bastion: &client::Handle<Client>,
    config: Arc<client::Config>,
    target: &Target,
    identity: Option<PathBuf>,
    command: &str,
) -> anyhow::Result<(u32, String)> {
    let identity = identity.context("pem 키가 지정되지 않았습니다 (target에 ,pem 또는 -i 지정)")?;
    let key = load_secret_key(&identity, None)
        .with_context(|| format!("pem 로드 실패: {}", identity.display()))?;

    let tunnel = bastion
        .channel_open_direct_tcpip(&target.host, target.port as u32, "127.0.0.1", 0)
        .await
        .context("베스천에서 목적지로 터널 생성 실패")?;

    let mut session = client::connect_stream(config, tunnel.into_stream(), Client)
        .await
        .context("목적지 SSH 핸드셰이크 실패")?;

    let hash = session.best_supported_rsa_hash().await?.flatten();
    let auth = session
        .authenticate_publickey(
            &target.user,
            PrivateKeyWithHashAlg::new(Arc::new(key), hash),
        )
        .await?;
    if !auth.success() {
        bail!("목적지 공개키 인증 실패");
    }

    let mut channel = session.channel_open_session().await?;
    channel.exec(true, command).await?;

    let mut output = Vec::new();
    let mut exit_status = None;
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => output.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, .. } => output.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status: code } => exit_status = Some(code),
            _ => {}
        }
    }
    let _ = session
        .disconnect(russh::Disconnect::ByApplication, "", "")
        .await;

    let output = String::from_utf8_lossy(&output).into_owned();
    match exit_status {
        Some(code) => Ok((code, output)),
        None => bail!("종료 코드 없이 채널이 닫혔습니다\n{output}"),
    }
}

fn to_result(target: &Target, res: anyhow::Result<(u32, String)>) -> ExecResult {
    match res {
        Ok((0, output)) => ExecResult {
            host: target.host.clone(),
            success: true,
            error: None,
            output,
        },
        Ok((code, output)) => ExecResult {
            host: target.host.clone(),
            success: false,
            error: Some(format!("exit status {code}")),
            output,
        },
        Err(e) => ExecResult {
            host: target.host.clone(),
            success: false,
            error: Some(format!("{e:#}")),
            output: String::new(),
        },
    }
}

fn fail_all(targets: &[Target], reason: &str) -> Vec<ExecResult> {
    targets
        .iter()
        .map(|t| ExecResult {
            host: t.host.clone(),
            success: false,
            error: Some(reason.to_string()),
            output: String::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
    }

    #[test]
    fn compact_form() {
        let t: Target = "ec2-user@10.0.0.1:2222,~/.ssh/a.pem".parse().unwrap();
        assert_eq!((t.user.as_str(), t.host.as_str(), t.port), ("ec2-user", "10.0.0.1", 2222));
        assert_eq!(t.identity, Some(home().join(".ssh/a.pem")));

        let t: Target = "ubuntu@web.internal".parse().unwrap();
        assert_eq!((t.port, t.identity), (22, None));
    }

    #[test]
    fn ssh_command_form() {
        let t: Target = "ssh -i ~/.ssh/luna_dev.pem centos@172.31.61.225".parse().unwrap();
        assert_eq!((t.user.as_str(), t.host.as_str(), t.port), ("centos", "172.31.61.225", 22));
        assert_eq!(t.identity, Some(home().join(".ssh/luna_dev.pem")));

        let t: Target = "ssh -p 2222 -o StrictHostKeyChecking=no -l root -i'/k k.pem' host.x"
            .parse()
            .unwrap();
        assert_eq!((t.user.as_str(), t.host.as_str(), t.port), ("root", "host.x", 2222));
        assert_eq!(t.identity, Some(PathBuf::from("/k k.pem")));

        let t: Target = "ssh centos@h".parse().unwrap();
        assert_eq!(t.identity, None);
    }

    #[test]
    fn invalid() {
        assert!("bad".parse::<Target>().is_err());
        assert!("ssh -i a.pem host".parse::<Target>().is_err());
        assert!("ssh -i a.pem u@h ls".parse::<Target>().is_err());
    }
}
