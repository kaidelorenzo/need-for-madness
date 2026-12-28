//! Shared menu and HUD colors. Only text with a matching surface opts in.
use bevy::prelude::*;

#[derive(Clone, Copy, Default, PartialEq, Eq, Resource)]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Default, PartialEq, Eq, Resource)]
pub(crate) struct SystemTheme(pub(super) Theme);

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
    text: Color::BLACK,
    accent: Color::srgb(0.52, 0.34, 0.04),
    button: Color::srgb(0.87, 0.9, 0.94),
    hovered: Color::srgb(0.78, 0.84, 0.91),
    focused: Color::srgb(1.0, 0.83, 0.46),
    pressed: Color::srgb(0.91, 0.70, 0.33),
    disabled: Color::srgb(0.73, 0.74, 0.76),
    disabled_text: Color::BLACK,
};

impl Theme {
    pub(crate) fn ink(self, dark: Color) -> Color {
        match self {
            Self::Dark => dark,
            Self::Light => Color::BLACK,
        }
    }

    /// Apply animation opacity after choosing the readable base surface.
    pub(crate) fn surface(self, dark: Color) -> Color {
        match self {
            Self::Dark => dark,
            Self::Light => LIGHT.panel.with_alpha(dark.alpha().max(0.82)),
        }
    }

    pub(crate) fn shadow(self, dark: Color) -> Color {
        match self {
            Self::Dark => dark,
            Self::Light => Color::NONE,
        }
    }

    pub(super) fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &DARK,
            Self::Light => &LIGHT,
        }
    }
}

#[derive(Component)]
struct OverlayText(Color);
#[derive(Component)]
struct OverlayPanel(Color);

pub(crate) fn text(dark: Color) -> impl Bundle {
    (OverlayText(dark), TextColor(dark))
}

pub(crate) fn panel(dark: Color) -> impl Bundle {
    (OverlayPanel(dark), BackgroundColor(dark))
}

fn style_overlays(
    theme: Res<Theme>,
    mut labels: Query<(Ref<OverlayText>, &mut TextColor)>,
    mut panels: Query<(Ref<OverlayPanel>, &mut BackgroundColor)>,
) {
    for (dark, mut color) in &mut labels {
        if theme.is_changed() || dark.is_added() {
            color.set_if_neq(TextColor(theme.ink(dark.0)));
        }
    }
    for (dark, mut color) in &mut panels {
        if theme.is_changed() || dark.is_added() {
            color.set_if_neq(BackgroundColor(theme.surface(dark.0)));
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Theme>()
        .init_resource::<SystemTheme>()
        .add_systems(
            PostUpdate,
            style_overlays.before(bevy::ui::UiSystems::Prepare),
        );
    #[cfg(target_os = "linux")]
    portal::install(app);
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    app.add_message::<bevy::window::WindowThemeChanged>()
        .add_systems(PreUpdate, window_theme);
}

pub(crate) fn apply(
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
        match settings
            .call::<_, _, OwnedVariant>("Read", &(APPEARANCE, COLOR_SCHEME))
            .await
        {
            Ok(value) => {
                let _ = sender.try_send(color_scheme(&value));
            }
            Err(error) => debug!(%error, "Could not read the initial desktop color scheme"),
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
        // GNOME's default light appearance reports 0 (no preference).
        // The portal specifies that unknown numeric values also mean 0.
        match value {
            Variant::U32(1) => Theme::Dark,
            Variant::U32(_) => Theme::Light,
            _ => Theme::default(),
        }
    }

    #[test]
    fn portal_read_and_change_signals_use_the_same_theme() {
        for (scheme, expected) in [
            (0, Theme::Light),
            (1, Theme::Dark),
            (2, Theme::Light),
            (99, Theme::Light),
        ] {
            let value = Variant::U32(scheme);
            assert!(color_scheme(&value) == expected);
            assert!(color_scheme(&Variant::Variant(Box::new(value))) == expected);
        }
    }

    #[test]
    #[ignore = "requires a Linux desktop portal set to the default or light appearance"]
    fn system_theme_on_light_desktop() {
        let mut app = App::new();
        app.insert_resource(bevy::winit::WinitSettings::game())
            .insert_resource(crate::menu::settings::Values::new(
                nfm_config::Settings::default(),
            ))
            .add_systems(Update, super::apply);
        super::install(&mut app);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            app.update();
            if *app.world().resource::<Theme>() == Theme::Light {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "System theme stayed dark"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_restyles_fps_and_music_and_restores_original_colors() {
        let mut app = App::new();
        install(&mut app);
        app.add_systems(Startup, crate::display::status_hud);
        app.update();
        let mut text = app
            .world_mut()
            .query_filtered::<&TextColor, With<OverlayText>>();
        let mut panels = app
            .world_mut()
            .query_filtered::<&BackgroundColor, With<OverlayPanel>>();
        let original = text.iter(app.world()).copied().collect::<Vec<_>>();
        assert_eq!(original.len(), 3);
        assert_eq!(panels.iter(app.world()).count(), 2);
        app.insert_resource(Theme::Light);
        app.update();
        assert!(text.iter(app.world()).all(|color| color.0 == Color::BLACK));
        assert!(
            panels
                .iter(app.world())
                .all(|color| color.0 == LIGHT.panel.with_alpha(0.82))
        );
        app.insert_resource(Theme::Dark);
        app.update();
        assert!(text.iter(app.world()).copied().eq(original));
        assert!(
            panels
                .iter(app.world())
                .all(|color| color.0 == Color::srgba(0.02, 0.03, 0.04, 0.65))
        );
    }
}
