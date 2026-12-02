//! Bridges async network work (tokio + reqwest) and GPUI views.
//! GPUI's executor is not tokio, so IO runs on a tokio runtime and the result is handed back on the UI thread.
use gpui::{App, Context, Task};
use std::{future::Future, sync::OnceLock, time::Duration};

pub fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("tokio runtime"))
}

/// Runs `fut` on tokio; `done` gets the result on the UI thread with the view, then the view re-renders.
/// Dropping the returned task cancels the hand-back (the network call itself finishes in the background).
pub fn load<V: 'static, T: Send + 'static>(
    cx: &mut Context<V>,
    fut: impl Future<Output = Result<T, String>> + Send + 'static,
    done: impl FnOnce(&mut V, Result<T, String>, &mut Context<V>) + 'static,
) -> Task<()> {
    let h = rt().spawn(fut);
    cx.spawn(async move |this, cx| {
        let r = h.await.unwrap_or_else(|e| Err(e.to_string()));
        this.update(cx, |v, cx| { done(v, r, cx); cx.notify(); }).ok();
    })
}

/// Same as `load`, for app-level jobs with no view.
pub fn load_app<T: Send + 'static>(
    cx: &mut App,
    fut: impl Future<Output = Result<T, String>> + Send + 'static,
    done: impl FnOnce(Result<T, String>, &mut App) + 'static,
) -> Task<()> {
    let h = rt().spawn(fut);
    cx.spawn(async move |cx| {
        let r = h.await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| done(r, cx));
    })
}

/// Calls `tick` now and then every `period` while the view is alive. Keep the returned task in the view.
pub fn every<V: 'static>(cx: &mut Context<V>, period: Duration, tick: impl Fn(&mut V, &mut Context<V>) + 'static) -> Task<()> {
    cx.spawn(async move |this, cx| loop {
        if this.update(cx, |v, cx| tick(v, cx)).is_err() { break; }
        cx.background_executor().timer(period).await;
    })
}

/// Data a view is waiting for.
#[derive(Clone, Debug, Default)]
pub enum Remote<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Remote<T> {
    pub fn ready(&self) -> Option<&T> { if let Remote::Ready(t) = self { Some(t) } else { None } }
    pub fn is_loading(&self) -> bool { matches!(self, Remote::Loading) }
    /// Keeps the previous value on screen while a refresh fails.
    pub fn set(&mut self, r: Result<T, String>) {
        match r {
            Ok(v) => *self = Remote::Ready(v),
            Err(e) if !matches!(self, Remote::Ready(_)) => *self = Remote::Failed(e),
            Err(_) => {}
        }
    }
}
