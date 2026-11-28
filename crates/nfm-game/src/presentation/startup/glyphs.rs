//! Prepare the first race HUD glyphs while the menu camera descends.

use super::super::navigation;
use crate::{
    input::{InputIconFonts, PromptAction, Prompts},
    menu::Page,
};
use bevy::{
    ecs::system::RunSystemOnce,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    text::{
        ComputedTextBlock, FontAtlasSet, FontCx, FontSource, LayoutCx, ScaleCx, TextBounds,
        TextElement, TextLayoutInfo, TextPipeline, load_font_assets_into_font_collection,
    },
    ui::UiScale,
};

pub(in crate::presentation) const COUNTDOWN_SIZE: f32 = 96.0;
pub(in crate::presentation) const COUNTER_SIZE: f32 = 24.0;
pub(in crate::presentation) const HINTING: FontHinting = FontHinting::Enabled;

struct Prepared {
    atlases: FontAtlasSet,
    images: Assets<Image>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct GlyphKey {
    font: u64,
    scale: u32,
    icon: Option<u64>,
    controller: bool,
}

#[derive(Default)]
struct Warmup {
    completed: Option<GlyphKey>,
    pending: Option<(GlyphKey, Task<Result<Prepared, TextError>>)>,
}

pub(super) fn install(app: &mut App) {
    if app.is_plugin_added::<bevy::text::TextPlugin>() {
        app.add_systems(Update, warmup.run_if(loading_or_just_left));
    }
}

fn loading_or_just_left(page: Option<Res<Page>>, mut was_loading: Local<bool>) -> bool {
    let loading = page.is_some_and(|page| *page == Page::Starting);
    let should_run = loading || *was_loading;
    *was_loading = loading;
    should_run
}

fn warmup(
    page: Option<Res<Page>>,
    cameras: Query<&Camera, With<super::super::RaceCamera>>,
    ui_scale: Res<UiScale>,
    fonts: Res<Assets<Font>>,
    (prompts, icon_fonts): (Option<Res<Prompts>>, Option<Res<InputIconFonts>>),
    mut state: Local<Warmup>,
    (mut images, mut atlases): (ResMut<Assets<Image>>, ResMut<FontAtlasSet>),
) {
    if !page.is_some_and(|page| *page == Page::Starting) {
        state.pending = None;
        return;
    }
    let Some(scale) = cameras
        .single()
        .ok()
        .and_then(Camera::target_scaling_factor)
        .map(|scale| scale * ui_scale.0)
    else {
        return;
    };
    let Some(font) = fonts.get(AssetId::default()) else {
        return;
    };
    let prompts = prompts.as_deref().copied().unwrap_or_default();
    let icon = icon_fonts
        .as_deref()
        .and_then(|fonts| fonts.current(prompts))
        .and_then(|handle| fonts.get(handle));
    let key = GlyphKey {
        font: font.data.id(),
        scale: scale.to_bits(),
        icon: icon.map(|font| font.data.id()),
        controller: prompts.controller(),
    };
    if state.completed == Some(key) {
        state.pending = None;
        return;
    }
    if state
        .pending
        .as_ref()
        .is_none_or(|(pending, _)| *pending != key)
    {
        let font = font.clone();
        let icon = icon.cloned();
        let binding = prompts.action(PromptAction::Navigation);
        let task = AsyncComputeTaskPool::get()
            .spawn(async move { rasterize(font, scale, icon, &binding) });
        state.pending = Some((key, task));
    }

    let Some(result) = state
        .pending
        .as_mut()
        .and_then(|(_, task)| check_ready(task))
    else {
        return;
    };
    state.pending = None;
    // A failed warmup leaves Bevy's normal on-demand glyph preparation in place.
    state.completed = Some(key);
    let mut prepared = match result {
        Ok(prepared) => prepared,
        Err(error) => {
            debug!(%error, "Could not warm race HUD glyphs");
            return;
        }
    };
    let started = bevy::platform::time::Instant::now();
    let mut installed = 0;
    for (key, parts) in prepared.atlases.drain() {
        let existing = atlases.entry(key).or_default();
        for mut atlas in parts {
            let complete = atlas
                .glyph_to_atlas_index
                .keys()
                .all(|glyph| existing.iter().any(|atlas| atlas.has_glyph(*glyph)));
            if complete {
                continue;
            }
            // Atlas IDs belong to the worker's asset collection until installed.
            let image = prepared
                .images
                .remove(&atlas.texture)
                .expect("prepared atlas image");
            atlas.texture = images.add(image);
            existing.push(atlas);
            installed += 1;
        }
    }
    debug!(
        controller = key.controller,
        atlases = installed,
        install_ms = started.elapsed().as_secs_f64() * 1000.0,
        "Installed prepared race HUD glyphs"
    );
}

fn rasterize(
    font: Font,
    scale: f32,
    icon: Option<Font>,
    binding: &str,
) -> Result<Prepared, TextError> {
    let mut world = World::new();
    world.init_resource::<Assets<Font>>();
    world.init_resource::<FontCx>();
    world
        .resource_mut::<Assets<Font>>()
        .insert(AssetId::default(), font)
        .expect("empty font assets");
    let caption_font = icon.map_or_else(FontSource::default, |icon| {
        let handle = world.resource_mut::<Assets<Font>>().add(icon);
        FontSource::list([FontSource::default(), FontSource::from(handle)])
    });
    // Register the exact font faces used by Bevy's UI, preserving their blob IDs.
    world
        .run_system_once(load_font_assets_into_font_collection)
        .expect("font collection resources");
    let mut font_cx = world.remove_resource::<FontCx>().expect("font collection");
    let fonts = world.resource::<Assets<Font>>();
    let mut prepared = Prepared {
        atlases: FontAtlasSet::default(),
        images: Assets::default(),
    };
    let mut layout = LayoutCx::default();
    let mut pipeline = TextPipeline::default();
    let mut scale_cx = ScaleCx::default();
    let caption = navigation::caption_glyphs(binding);
    for (size, glyphs, source) in [
        (COUNTDOWN_SIZE, "321GO!", FontSource::default()),
        (
            COUNTER_SIZE,
            "POSITION LAP WASTED 0123456789/",
            FontSource::default(),
        ),
        (navigation::CAPTION_SIZE, caption.as_str(), caption_font),
    ] {
        let mut computed = ComputedTextBlock::default();
        let mut font = TextFont::from_font_size(size);
        font.font = source;
        let text = TextElement::Text {
            text: glyphs,
            font: &font,
            color: Color::WHITE,
            line_height: default(),
            letter_spacing: default(),
        };
        pipeline.update_buffer(
            fonts,
            [(Entity::PLACEHOLDER, 0, text)].into_iter(),
            LineBreak::NoWrap,
            Justify::Left,
            TextBounds::UNBOUNDED,
            scale,
            &mut computed,
            &mut font_cx,
            &mut layout,
            Vec2::ZERO,
            default(),
        )?;
        pipeline.update_text_layout_info(
            &mut TextLayoutInfo::default(),
            &mut prepared.atlases,
            &mut prepared.images,
            &mut computed,
            &mut scale_cx,
            TextBounds::UNBOUNDED,
            Justify::Left,
            HINTING,
        )?;
    }
    Ok(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_checks_once_after_cancellation_or_menu_exit() {
        #[derive(Resource, Default)]
        struct Checks(usize);

        let mut app = App::new();
        app.init_resource::<Checks>().add_systems(
            Update,
            (|mut checks: ResMut<Checks>| checks.0 += 1).run_if(loading_or_just_left),
        );
        for (page, expected) in [
            (Some(Page::Cars), 0),
            (Some(Page::Starting), 1),
            (Some(Page::Starting), 2),
            (Some(Page::Cars), 3),
            (Some(Page::Cars), 3),
            (Some(Page::Starting), 4),
            (None, 5),
            (None, 5),
        ] {
            if let Some(page) = page {
                app.insert_resource(page);
            } else {
                app.world_mut().remove_resource::<Page>();
            }
            app.update();
            assert_eq!(app.world().resource::<Checks>().0, expected);
        }
    }

    #[test]
    fn builds_atlases_for_the_live_font_and_ui_scale() {
        let font = Font::from_bytes(bevy::text::DEFAULT_FONT_DATA.to_vec());
        let font_id = font.data.id();
        let scale = 1.5;
        let prepared = rasterize(font, scale, None, "Tab").unwrap();

        for size in [COUNTDOWN_SIZE, COUNTER_SIZE, navigation::CAPTION_SIZE] {
            let (_, parts) = prepared
                .atlases
                .iter()
                .find(|(key, _)| {
                    u64::from(key.id) == font_id
                        && key.font_size_bits == (size * scale).to_bits()
                        && key.hinting == HINTING
                })
                .expect("the worker prepared the same atlas key as the HUD");
            assert!(parts.iter().any(|atlas| {
                !atlas.glyph_to_atlas_index.is_empty() && prepared.images.contains(&atlas.texture)
            }));
        }
    }
}
