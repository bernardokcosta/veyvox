//! How apps shall look on Linux. The portal of the desktop knows the settings of each.

use std::time::Duration;

use tokio::time::timeout;
use zbus::{Connection, OwnedVariant, Variant, proxy};

use crate::looks::Looks;

/// Somebody waits for how the app looks.
const ANSWER: Duration = Duration::from_secs(2);

#[proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Settings {
    fn read(&self, namespace: &str, key: &str) -> zbus::Result<OwnedVariant>;
}

pub(crate) async fn read() -> Looks {
    let asked = timeout(ANSWER, async {
        let connection = Connection::session().await?;
        let settings = SettingsProxy::new(&connection).await?;
        Ok::<_, zbus::Error>(wants_less_motion(&settings).await)
    });
    let less_motion = match asked.await {
        Ok(Ok(less_motion)) => less_motion,
        Ok(Err(error)) => {
            tracing::debug!(%error, "nobody knows how apps shall look");
            false
        }
        Err(_) => false,
    };
    Looks {
        less_motion,
        less_glass: false,
    }
}

/// The setting that is for all desktops, else that of GNOME and those like it, else KDE's.
async fn wants_less_motion(settings: &SettingsProxy<'_>) -> bool {
    let everywhere = settings.read("org.freedesktop.appearance", "reduced-motion");
    if let Ok(answer) = everywhere.await {
        return means_less(&answer);
    }
    let gnome = settings.read("org.gnome.desktop.interface", "enable-animations");
    if let Ok(answer) = gnome.await {
        return means_less(&answer);
    }
    let kde = settings.read("org.kde.kdeglobals.KDE", "AnimationDurationFactor");
    kde.await.is_ok_and(|answer| means_less(&answer))
}

/// A number is the choice of less, `false` stands for no animations, and a text is how long
/// they take. The portal wraps what it says once more than it has to.
fn means_less(answer: &Variant<'_>) -> bool {
    match answer {
        Variant::Variant(inner) => means_less(inner),
        Variant::U32(choice) => *choice == 1,
        Variant::Bool(is_animated) => !is_animated,
        Variant::Str(factor) => factor.parse::<f64>().is_ok_and(|factor| factor <= 0.0),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(Variant::U32(1), true)]
    #[case(Variant::U32(0), false)]
    #[case(Variant::Bool(false), true)]
    #[case(Variant::Bool(true), false)]
    #[case(Variant::from("0"), true)]
    #[case(Variant::from("0.5"), false)]
    #[case(Variant::from("fast"), false)]
    #[case(Variant::Variant(Box::new(Variant::Bool(false))), true)]
    fn each_desktop_says_it_in_its_own_way(#[case] answer: Variant<'_>, #[case] is_less: bool) {
        assert_eq!(means_less(&answer), is_less);
    }
}
