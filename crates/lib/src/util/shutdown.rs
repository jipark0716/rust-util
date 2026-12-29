use tokio::task::JoinError;

#[async_trait::async_trait]
pub trait Shutdown {
    async fn shutdown(self) -> Result<(), JoinError>;
}
