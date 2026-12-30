//! What was copied, in the way that `winit` wants it.

use std::{
    cell::RefCell,
    io::{self, Cursor},
    sync::Arc,
};

use veyvox_java::{Question, bridge};
use winit_core::{
    application::ApplicationHandler,
    data_transfer::{
        DataTransferId, DataTransferSend, SendData, TransferType, TypeHint, TypedData,
    },
    error::TransferError,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, AsyncRequestSerial},
};

use super::WINDOW;

/// There is one clipboard.
pub(super) const ID: DataTransferId = DataTransferId::from_raw(0);

/// Who wants to know what was copied.
#[derive(Debug, Default)]
pub(super) struct Clipboard(RefCell<Vec<AsyncRequestSerial>>);

impl Clipboard {
    pub(super) fn ask(&self) -> AsyncRequestSerial {
        let serial = AsyncRequestSerial::get();
        self.0.borrow_mut().push(serial);
        serial
    }

    /// Answers everybody who asked.
    pub(super) fn deliver(&self, target: &dyn ActiveEventLoop, app: &mut impl ApplicationHandler) {
        for serial in self.0.take() {
            let value = Arc::new(Text(bridge::ask(&Question::Copied).unwrap_or_default()));
            app.window_event(
                target,
                WINDOW,
                WindowEvent::DataTransferReceived {
                    id: ID,
                    serial,
                    value,
                },
            );
        }
    }
}

pub(super) fn set(data: &dyn DataTransferSend) -> Result<(), TransferError> {
    let Some(SendData::String(text)) = data.data_for_type(&TypeHint::Plaintext) else {
        return Err(TransferError::Failed);
    };
    bridge::order(&Question::Copy { text: &text });
    Ok(())
}

#[derive(Debug)]
struct Text(String);

impl TypedData for Text {
    fn type_(&self) -> &dyn TransferType {
        &TypeHint::Plaintext
    }

    fn try_read(&self) -> Option<Box<dyn io::BufRead>> {
        Some(Box::new(Cursor::new(self.0.clone())))
    }

    fn try_as_uris(&self) -> io::Result<Vec<String>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn try_as_string(&self) -> io::Result<String> {
        Ok(self.0.clone())
    }
}
