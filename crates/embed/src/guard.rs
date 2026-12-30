//! What pages of others may do. The rules are in [`Fence`]; here CEF asks for them.
//!
//! CEF asks on several threads, so nothing here knows more than what never changes.

use std::{ffi::c_int, sync::Arc};

use cef::{
    AuthCallback, Browser, BrowserSettings, Callback, CefString, Client, ContextMenuHandler,
    ContextMenuParams, DialogHandler, DictionaryValue, DownloadHandler, FileDialogCallback,
    FileDialogMode, Frame, ImplContextMenuHandler, ImplDialogHandler, ImplDownloadHandler,
    ImplFrame as _, ImplJsdialogHandler, ImplLifeSpanHandler, ImplMediaAccessCallback as _,
    ImplMenuModel as _, ImplPermissionHandler, ImplPermissionPromptCallback as _, ImplRequest as _,
    ImplRequestHandler, ImplResourceRequestHandler, JsdialogCallback, JsdialogHandler,
    JsdialogType, LifeSpanHandler, MediaAccessCallback, MenuModel, PermissionHandler,
    PermissionPromptCallback, PermissionRequestResult, PopupFeatures, Request, RequestHandler,
    ResourceHandler, ResourceRequestHandler, Response, ReturnValue, TerminationStatus, WindowInfo,
    WindowOpenDisposition, WrapContextMenuHandler, WrapDialogHandler, WrapDownloadHandler,
    WrapJsdialogHandler, WrapLifeSpanHandler, WrapPermissionHandler, WrapRequestHandler,
    WrapResourceRequestHandler, rc::Rc as _, wrap_context_menu_handler, wrap_dialog_handler,
    wrap_download_handler, wrap_jsdialog_handler, wrap_life_span_handler, wrap_permission_handler,
    wrap_request_handler, wrap_resource_request_handler,
};
use veyvox_pages::{
    engine::{PageId, PageNews},
    fence::{Depth, Fence},
    own::Own,
};

use crate::{
    link::News,
    own, pages,
    text::{read, seen},
};

/// What a request is answered with that may not be made.
const NOWHERE: &str = "about:blank#blocked";

/// Everything about a page that decides what it may do.
pub(crate) struct Guard {
    pub(crate) id: PageId,
    pub(crate) fence: Fence,
    pub(crate) own: Arc<Own>,
    pub(crate) news: News,
}

impl Guard {
    /// Opens what a page wanted in a window of its own in the browser of the system, if
    /// somebody clicked and it may lead out.
    fn lead_out(&self, address: &str, is_clicked: bool) {
        if is_clicked && let Some(address) = self.fence.leads_out(address) {
            self.news.tell(PageNews::Link(self.id, address));
        }
    }
}

fn depth(frame: Option<&mut Frame>) -> Depth {
    let Some(frame) = frame else {
        return Depth::Deeper;
    };
    if frame.is_main() == 1 {
        Depth::Own
    } else if frame.parent().is_some_and(|parent| parent.is_main() == 1) {
        Depth::Guest
    } else {
        Depth::Deeper
    }
}

fn address(request: Option<&mut Request>) -> String {
    request.map_or_else(String::new, |it| read(&it.url()))
}

wrap_request_handler! {
    pub(crate) struct Requests {
        guard: Arc<Guard>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            let address = address(request);
            let is_allowed = self.guard.fence.may_go(depth(frame), &address);
            if !is_allowed {
                tracing::info!("a page may not go there");
                self.guard.lead_out(&address, user_gesture == 1);
            }
            i32::from(!is_allowed)
        }

        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
        ) -> c_int {
            self.guard.lead_out(&seen(target_url), user_gesture == 1);
            1
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: c_int,
            _is_download: c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(Loads::new(self.guard.clone()))
        }

        fn auth_credentials(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            _is_proxy: c_int,
            _host: Option<&CefString>,
            _port: c_int,
            _realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            _callback: Option<&mut AuthCallback>,
        ) -> c_int {
            // Nobody signs in here.
            0
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: c_int,
            _error_string: Option<&CefString>,
        ) {
            tracing::warn!(?status, error_code, "a page failed");
            self.guard.news.tell(PageNews::Failed(self.guard.id));
        }
    }
}

wrap_resource_request_handler! {
    struct Loads {
        guard: Arc<Guard>,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if self.guard.fence.may_load(&address(request)) {
                ReturnValue::CONTINUE
            } else {
                ReturnValue::CANCEL
            }
        }

        fn resource_handler(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let is_own = self.guard.fence.is_own(&address(request)) && depth(frame) == Depth::Own;
            is_own.then(|| own::answer(self.guard.own.clone()))
        }

        fn on_resource_redirect(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _response: Option<&mut Response>,
            new_url: Option<&mut CefString>,
        ) {
            if let Some(address) = new_url
                && !self.guard.fence.may_load(&address.to_string())
            {
                address.try_set(NOWHERE);
            }
        }

        fn on_protocol_execution(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            allow_os_execution: Option<&mut c_int>,
        ) {
            if let Some(allow) = allow_os_execution {
                *allow = 0;
            }
        }
    }
}

wrap_life_span_handler! {
    pub(crate) struct Life {
        guard: Arc<Guard>,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            self.guard.lead_out(&seen(target_url), user_gesture == 1);
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                pages::created(self.guard.id, browser);
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            tracing::debug!(page = self.guard.id.0, "a page is closed");
        }
    }
}

wrap_permission_handler! {
    pub(crate) struct Permissions;

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            _requesting_origin: Option<&CefString>,
            _requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> c_int {
            if let Some(callback) = callback {
                callback.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}

wrap_download_handler! {
    pub(crate) struct Downloads;

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> c_int {
            0
        }
    }
}

wrap_dialog_handler! {
    pub(crate) struct Files;

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _mode: FileDialogMode,
            _title: Option<&CefString>,
            _default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut cef::CefStringList>,
            _accept_extensions: Option<&mut cef::CefStringList>,
            _accept_descriptions: Option<&mut cef::CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> c_int {
            use cef::ImplFileDialogCallback as _;

            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
    }
}

wrap_jsdialog_handler! {
    pub(crate) struct Dialogs;

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            _dialog_type: JsdialogType,
            _message_text: Option<&CefString>,
            _default_prompt_text: Option<&CefString>,
            _callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut c_int>,
        ) -> c_int {
            if let Some(suppress) = suppress_message {
                *suppress = 1;
            }
            0
        }

        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> c_int {
            use cef::ImplJsdialogCallback as _;

            // A page that is closed is asked nothing.
            if let Some(callback) = callback {
                callback.cont(1, None);
            }
            1
        }
    }
}

wrap_context_menu_handler! {
    pub(crate) struct Menus;

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            // An empty one is not shown.
            if let Some(model) = model {
                model.clear();
            }
        }
    }
}
