//! Answers for the page of our own around that of others, see [`Own`].

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use cef::{
    Callback, CefString, ImplRequest as _, ImplResourceHandler, ImplResponse as _, Request,
    ResourceHandler, ResourceReadCallback, Response, WrapResourceHandler, rc::Rc as _,
    wrap_resource_handler,
};
use veyvox_pages::own::Own;

/// What answers a request for it.
pub(crate) fn answer(own: Arc<Own>) -> ResourceHandler {
    OwnHandler::new(own, Arc::new(AtomicUsize::new(0)))
}

wrap_resource_handler! {
    struct OwnHandler {
        own: Arc<Own>,
        written: Arc<AtomicUsize>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            request: Option<&mut Request>,
            handle_request: Option<&mut std::ffi::c_int>,
            _callback: Option<&mut Callback>,
        ) -> std::ffi::c_int {
            if let Some(handle_request) = handle_request {
                *handle_request = 1;
            }
            i32::from(request.is_some_and(|it| crate::text::read(&it.method()) == "GET"))
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            response_length: Option<&mut i64>,
            _redirect_url: Option<&mut CefString>,
        ) {
            if let (Some(response), Some(length)) = (response, response_length) {
                response.set_status(200);
                response.set_mime_type(Some(&"text/html".into()));
                response.set_charset(Some(&"utf-8".into()));
                for (name, value) in [
                    ("Content-Security-Policy", self.own.policy.as_str()),
                    ("Cache-Control", "no-store"),
                    ("X-Content-Type-Options", "nosniff"),
                ] {
                    response.set_header_by_name(Some(&name.into()), Some(&value.into()), 1);
                }
                *length = i64::try_from(self.own.body.len()).unwrap_or(-1);
            }
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: std::ffi::c_int,
            bytes_read: Option<&mut std::ffi::c_int>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> std::ffi::c_int {
            let from = self.written.load(Ordering::Relaxed);
            let rest = self.own.body.as_bytes().get(from..).unwrap_or_default();
            let length = rest.len().min(usize::try_from(bytes_to_read).unwrap_or(0));
            if let Some(bytes_read) = bytes_read {
                *bytes_read = i32::try_from(length).unwrap_or(0);
            }
            if length == 0 || data_out.is_null() {
                return 0;
            }
            copy(&rest[..length], data_out);
            self.written.store(from + length, Ordering::Relaxed);
            1
        }
    }
}

#[expect(unsafe_code, reason = "CEF gives the place as a pointer")]
fn copy(from: &[u8], to: *mut u8) {
    // SAFETY: CEF has room for as many bytes as it asks for, and `from` is never longer.
    unsafe { std::ptr::copy_nonoverlapping(from.as_ptr(), to, from.len()) };
}
