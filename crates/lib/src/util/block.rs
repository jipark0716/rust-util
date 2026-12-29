use std::pin::{pin, Pin};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::task::{block_in_place, unconstrained};

const POLL_INTERVAL: Duration = Duration::from_millis(1);

pub trait BlockExt: Future {
    fn block(self) -> Self::Output;
}

impl<F: Future> BlockExt for F {
    fn block(self) -> F::Output {
        let mut future = pin!(self);

        if let Poll::Ready(output) = poll(future.as_mut()) {
            return output;
        }

        match Handle::try_current().map(|handle| handle.runtime_flavor()) {
            Ok(RuntimeFlavor::MultiThread) => block_in_place(|| wait(future)),
            _ => wait(pin!(unconstrained(future))),
        }
    }
}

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
