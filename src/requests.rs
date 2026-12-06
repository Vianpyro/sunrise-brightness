use eframe::egui;
#[cfg(target_os = "linux")]
use std::sync::Condvar;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    OpenSettings,
    Quit,
}

/// What the tray and the stop signals ask of the UI thread.
///
/// They arrive on other threads, with or without a window open, so a request is
/// parked here and wakes whichever of the two the UI thread is waiting on: the
/// window's event loop, or `wait`.
#[derive(Default)]
pub struct Requests {
    pending: Mutex<Pending>,
    #[cfg(target_os = "linux")]
    posted: Condvar,
}

#[derive(Default)]
struct Pending {
    request: Option<Request>,
    window: Option<egui::Context>,
}

impl Pending {
    /// Quit stays in place: every later reader must see it too.
    fn take(&mut self) -> Option<Request> {
        match self.request {
            Some(Request::Quit) => Some(Request::Quit),
            _ => self.request.take(),
        }
    }
}

impl Requests {
    pub fn post(&self, request: Request) {
        let mut pending = self.pending.lock().unwrap();
        if pending.request != Some(Request::Quit) {
            pending.request = Some(request);
        }
        let window = pending.window.clone();
        drop(pending);

        #[cfg(target_os = "linux")]
        self.posted.notify_one();
        if let Some(window) = window {
            window.request_repaint();
        }
    }

    pub fn take(&self) -> Option<Request> {
        self.pending.lock().unwrap().take()
    }

    pub fn window_opened(&self, ctx: egui::Context) {
        self.pending.lock().unwrap().window = Some(ctx);
    }

    /// Blocks until a request comes in, once the window is closed.
    #[cfg(target_os = "linux")]
    pub fn wait(&self) -> Request {
        let mut pending = self.pending.lock().unwrap();
        pending.window = None;
        loop {
            if let Some(request) = pending.take() {
                return request;
            }
            pending = self.posted.wait(pending).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_settings_is_taken_once() {
        let requests = Requests::default();
        requests.post(Request::OpenSettings);
        assert_eq!(requests.take(), Some(Request::OpenSettings));
        assert_eq!(requests.take(), None);
    }

    #[test]
    fn quit_is_final() {
        let requests = Requests::default();
        requests.post(Request::Quit);
        requests.post(Request::OpenSettings);
        assert_eq!(requests.take(), Some(Request::Quit));
        assert_eq!(requests.take(), Some(Request::Quit));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn wait_wakes_on_a_request_from_another_thread() {
        let requests = Requests::default();
        std::thread::scope(|s| {
            let waiter = s.spawn(|| requests.wait());
            requests.post(Request::OpenSettings);
            assert_eq!(waiter.join().unwrap(), Request::OpenSettings);
        });
    }
}
