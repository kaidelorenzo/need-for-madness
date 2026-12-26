//! System colors for opaque menu controls and settings surfaces.
use bevy::prelude::*;

#[derive(Clone, Copy, Default, PartialEq, Eq, Resource)]
pub(super) enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Default, PartialEq, Eq, Resource)]
pub(super) struct SystemTheme(pub(super) Theme);

pub(super) struct Palette {
    pub panel: Color,
    pub text: Color,
    pub accent: Color,
    pub button: Color,
    pub hovered: Color,
    pub focused: Color,
    pub pressed: Color,
    pub disabled: Color,
    pub disabled_text: Color,
}

const DARK: Palette = Palette {
    panel: Color::srgb(0.015, 0.02, 0.03),
    text: Color::WHITE,
    accent: Color::srgb(1.0, 0.78, 0.23),
    button: Color::srgb(0.07, 0.09, 0.13),
    hovered: Color::srgb(0.13, 0.17, 0.23),
    focused: Color::srgb(0.3, 0.22, 0.07),
    pressed: Color::srgb(0.45, 0.3, 0.06),
    disabled: Color::srgb(0.05, 0.06, 0.08),
    disabled_text: Color::srgb(0.4, 0.43, 0.47),
};

const LIGHT: Palette = Palette {
    panel: Color::srgb(0.96, 0.97, 0.98),
    text: Color::srgb(0.10, 0.13, 0.19),
    accent: Color::srgb(0.52, 0.34, 0.04),
    button: Color::srgb(0.87, 0.9, 0.94),
    hovered: Color::srgb(0.78, 0.84, 0.91),
    focused: Color::srgb(1.0, 0.83, 0.46),
    pressed: Color::srgb(0.91, 0.70, 0.33),
    disabled: Color::srgb(0.91, 0.92, 0.93),
    disabled_text: Color::srgb(0.38, 0.41, 0.46),
};

impl Theme {
    pub(super) fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Theme>().init_resource::<SystemTheme>();
    #[cfg(target_os = "linux")]
    portal::install(app);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    app.add_message::<bevy::window::WindowThemeChanged>()
        .add_systems(PreUpdate, window_theme);
}

pub(super) fn apply(
    values: Res<super::settings::Values>,
    system: Res<SystemTheme>,
    mut theme: ResMut<Theme>,
) {
    use nfm_config::ThemePreference;
    theme.set_if_neq(match values.display.theme {
        ThemePreference::System => system.0,
        ThemePreference::Light => Theme::Light,
        ThemePreference::Dark => Theme::Dark,
    });
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn window_theme(
    windows: Query<(Entity, &Window), With<bevy::window::PrimaryWindow>>,
    mut events: MessageReader<bevy::window::WindowThemeChanged>,
    mut initialized: Local<bool>,
    mut system: ResMut<SystemTheme>,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let latest = events
        .read()
        .filter(|event| event.window == entity)
        .map(|event| event.theme)
        .last();
    let initial = if *initialized {
        None
    } else {
        window.window_theme
    };
    if let Some(value) = latest.or(initial) {
        *initialized = true;
        system.set_if_neq(SystemTheme(match value {
            bevy::window::WindowTheme::Dark => Theme::Dark,
            bevy::window::WindowTheme::Light => Theme::Light,
        }));
    }
}

#[cfg(target_os = "linux")]
mod portal {
    use super::{SystemTheme, Theme};
    use bevy::prelude::*;
    use futures::StreamExt;
    use zbus::{OwnedVariant, Variant};

    const APPEARANCE: &str = "org.freedesktop.appearance";
    const COLOR_SCHEME: &str = "color-scheme";

    #[derive(Resource)]
    struct Watch {
        updates: async_channel::Receiver<Theme>,
        _task: nfm_runtime::Task<()>,
    }

    pub(super) fn install(app: &mut App) {
        if app
            .world()
            .contains_resource::<bevy::winit::WinitSettings>()
        {
            app.add_systems(Startup, start).add_systems(PreUpdate, poll);
        }
    }

    fn start(mut commands: Commands) {
        let (sender, updates) = async_channel::unbounded();
        match nfm_runtime::spawn(async move {
            if let Err(error) = watch(&sender).await {
                debug!(%error, "Desktop color scheme unavailable");
            }
        }) {
            Ok(task) => commands.insert_resource(Watch {
                updates,
                _task: task,
            }),
            Err(error) => debug!(%error, "Could not start desktop color scheme watcher"),
        }
    }

    fn poll(watch: Option<Res<Watch>>, mut system: ResMut<SystemTheme>) {
        if let Some(watch) = watch {
            while let Ok(value) = watch.updates.try_recv() {
                system.set_if_neq(SystemTheme(value));
            }
        }
    }

    async fn watch(sender: &async_channel::Sender<Theme>) -> zbus::Result<()> {
        let bus = zbus::Connection::session().await?;
        let settings = zbus::Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .await?;
        let mut changes = settings.receive_signal("SettingChanged").await?;
        // Read is supported by older portals and returns a nested variant.
        if let Ok(value) = settings
            .call::<_, _, OwnedVariant>("Read", &(APPEARANCE, COLOR_SCHEME))
            .await
        {
            let _ = sender.try_send(color_scheme(&value));
        }
        while let Some(change) = changes.next().await {
            let body = change.body();
            let (namespace, key, value): (&str, &str, Variant<'_>) = body.deserialize()?;
            if namespace == APPEARANCE
                && key == COLOR_SCHEME
                && sender.try_send(color_scheme(&value)).is_err()
            {
                break;
            }
        }
        Ok(())
    }

    fn color_scheme(mut value: &Variant<'_>) -> Theme {
        while let Variant::Variant(inner) = value {
            value = inner;
        }
        if matches!(value, Variant::U32(2)) {
            Theme::Light
        } else {
            Theme::Dark
        }
    }
}
