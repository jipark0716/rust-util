# AGENTS.md

## 동시성

- 병목 지점에 우선순위를 주지 않는다. 라이브락이 걱정된다고 특정 worker에 전용 스레드나 전용 런타임을 붙이지 말고, 모든 worker가 같은 런타임에서 서로 양보하게 작성한다.
- 팀은 .NET 이벤트 루프에 익숙하다. 무거운 루프에는 각자 양보를 넣는다고 전제한다.
- `await`가 있어도 대부분 바로 끝나서 실제로는 양보하지 않는 루프에는 `tokio::task::consume_budget().await`를 넣는다. `recv_many`처럼 이미 양보하는 호출이 있는 루프에는 중복해서 넣지 않는다.
- sync 코드에서 future를 기다릴 때는 polling loop를 새로 만들지 말고 `util::BlockExt`의 `.block()`을 쓴다.
