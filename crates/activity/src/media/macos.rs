//! What plays on macOS, from what Spotify and Apple Music tell every program.

#![expect(
    unsafe_code,
    reason = "macOS tells it only through its Objective-C interface"
)]

use std::{cell::Cell, ptr::NonNull, rc::Rc};

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNumber, NSString,
};
use tokio::{runtime::Handle, sync::watch};

use super::{
    News,
    notice::{Notice, Teller, news},
};

/// Listens to players until it is dropped. macOS tells on the main thread, where this has
/// to stay.
pub(crate) struct Listening {
    center: Retained<NSDistributedNotificationCenter>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Drop for Listening {
    fn drop(&mut self) {
        for observer in &self.observers {
            // SAFETY: It is what the center gave for a block.
            unsafe { self.center.removeObserver(observer.as_ref()) };
        }
    }
}

/// Tells what plays. The player of `NetEase` cannot be asked here, so its processes do not
/// matter.
pub(crate) fn listen(
    _runtime: &Handle,
    _netease: watch::Receiver<Vec<u32>>,
    tell: impl Fn(News) + Send + Sync + 'static,
) -> Listening {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let tell = Rc::new(tell);
    let playing = Rc::new(Cell::new(None));

    let observers = Teller::ALL.map(|teller| {
        let (tell, playing) = (Rc::clone(&tell), Rc::clone(&playing));
        let block = RcBlock::new(move |notice: NonNull<NSNotification>| {
            // SAFETY: macOS keeps it for as long as this runs.
            let about = unsafe { notice.as_ref() }.userInfo();
            let news = about.and_then(|about| news(teller, &About(about), playing.get()));
            if let Some(news) = news {
                playing.set(matches!(news, News::Plays(_)).then_some(teller));
                tell(news);
            }
        });
        let name = NSString::from_str(teller.notice());
        // SAFETY: Both are told on the main thread, the one this is on, so what the blocks
        // share is never used by two at once.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block)
        }
    });

    Listening {
        center,
        observers: observers.into(),
    }
}

struct About(Retained<NSDictionary>);

impl About {
    fn get(&self, name: &str) -> Option<Retained<AnyObject>> {
        self.0.objectForKey(&NSString::from_str(name))
    }
}

impl Notice for About {
    fn text(&self, name: &str) -> Option<String> {
        Some(self.get(name)?.downcast_ref::<NSString>()?.to_string())
    }

    fn number(&self, name: &str) -> Option<f64> {
        Some(self.get(name)?.downcast_ref::<NSNumber>()?.as_f64())
    }
}
