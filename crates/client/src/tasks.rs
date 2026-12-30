//! Work that goes on by itself: on the threads of a runtime, or between two events of a page.

/// What can be done elsewhere: on a computer it has to be allowed to go to another thread.
/// A page has only one.
#[cfg(not(target_arch = "wasm32"))]
pub trait Movable: Send + 'static {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + 'static> Movable for T {}

/// What can be done elsewhere: on a computer it has to be allowed to go to another thread.
/// A page has only one.
#[cfg(target_arch = "wasm32")]
pub trait Movable: 'static {}
#[cfg(target_arch = "wasm32")]
impl<T: 'static> Movable for T {}

/// Begins something that nobody waits for. Needs a tokio runtime on a computer.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn begin(task: impl Future<Output = ()> + Movable) {
    tokio::spawn(task);
}

/// Begins something that nobody waits for.
#[cfg(target_arch = "wasm32")]
pub(crate) fn begin(task: impl Future<Output = ()> + Movable) {
    wasm_bindgen_futures::spawn_local(task);
}

/// Several things that are done at once. They end when this is dropped.
#[derive(Debug)]
pub(crate) struct Tasks<T>(Running<T>);

#[cfg(not(target_arch = "wasm32"))]
type Running<T> = tokio::task::JoinSet<T>;
#[cfg(target_arch = "wasm32")]
type Running<T> =
    futures_util::stream::FuturesUnordered<std::pin::Pin<Box<dyn Future<Output = T>>>>;

impl<T: Movable> Tasks<T> {
    pub(crate) fn new() -> Self {
        Self(Running::new())
    }

    pub(crate) fn begin(&mut self, task: impl Future<Output = T> + Movable) {
        #[cfg(not(target_arch = "wasm32"))]
        self.0.spawn(task);
        #[cfg(target_arch = "wasm32")]
        self.0.push(Box::pin(task));
    }

    /// The next one that is done. `None` if there is none. Nothing is lost if it is not
    /// waited for to the end.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) async fn next(&mut self) -> Option<T> {
        loop {
            match self.0.join_next().await? {
                Ok(done) => return Some(done),
                Err(error) => tracing::error!(%error, "a task ended early"),
            }
        }
    }

    /// The next one that is done. `None` if there is none. Nothing is lost if it is not
    /// waited for to the end.
    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn next(&mut self) -> Option<T> {
        futures_util::StreamExt::next(&mut self.0).await
    }
}
