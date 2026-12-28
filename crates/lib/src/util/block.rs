use std::pin::{pin, Pin};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::task::{block_in_place, unconstrained};

const POLL_INTERVAL: Duration = Duration::from_millis(1);

pub trait BlockExt: Future + Sized {
    fn block(self) -> Self::Output {
        let mut future = pin!(self);

        if let Poll::Ready(output) = poll(future.as_mut()) {
            return output;
        }

        match Handle::try_current().map(|handle| handle.runtime_flavor()) {
            Ok(RuntimeFlavor::MultiThread) => block_in_place(|| wait(future)),
            // 양보할 수 없는 런타임에서는 coop 예산이 다시 채워지지 않는다.
            _ => wait(pin!(unconstrained(future))),
        }
    }
}

impl<F: Future> BlockExt for F {}

fn poll<F: Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    future.poll(&mut Context::from_waker(Waker::noop()))
}

fn wait<F: Future>(mut future: Pin<&mut F>) -> F::Output {
    loop {
        if let Poll::Ready(output) = poll(future.as_mut()) {
            return output;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
