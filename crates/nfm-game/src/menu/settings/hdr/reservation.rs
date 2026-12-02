//! Keeps the initial HDR view's other MSAA attachments in the scene caches.
use super::{DepthTarget, Request, SceneView};
use bevy::{
    camera::CameraMainTextureUsages,
    core_pipeline::{core_3d::CORE_3D_DEPTH_FORMAT, prepass::DepthPrepass},
    prelude::*,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        renderer::{RenderAdapter, RenderDevice},
    },
};

#[derive(Default)]
pub(super) enum Reservation {
    #[default]
    Pending,
    Ready {
        device: RenderDevice,
        view: View,
    },
    Unavailable,
}

#[derive(Clone, Copy)]
pub(super) struct View {
    pub(super) color_format: TextureFormat,
    color_usage: TextureUsages,
    depth: DepthTarget,
}

impl View {
    pub(super) fn extract(world: &World, entity: Entity, scene: SceneView) -> Option<Self> {
        let camera = world.get::<Camera3d>(entity)?;
        let color_usage = world.get::<CameraMainTextureUsages>(entity)?.0;
        let depth = DepthTarget::new(
            camera,
            world.get::<DepthPrepass>(entity).is_some(),
            scene.size?,
            scene.samples,
        );
        Self::new(scene, color_usage, depth)
    }

    fn new(scene: SceneView, color_usage: TextureUsages, depth: DepthTarget) -> Option<Self> {
        // Bound the extra color and depth memory by the measured native panel size.
        const MAX_PIXELS: u64 = 2880 * 1920;
        let size = scene.size?;
        (scene.hdr
            && alternate(scene.samples).is_some()
            && size.min_element() > 0
            && u64::from(size.x) * u64::from(size.y) <= MAX_PIXELS)
            .then_some(Self {
                color_format: scene.format,
                color_usage,
                depth,
            })
    }

    pub(super) fn size(self) -> UVec2 {
        self.depth.size
    }

    fn same_targets(self, other: Self) -> bool {
        self.color_format == other.color_format
            && self.color_usage == other.color_usage
            && self.matches_depth(other.depth)
    }

    fn matches_depth(self, depth: DepthTarget) -> bool {
        self.depth.size == depth.size && self.depth.usage == depth.usage
    }

    fn matches_request(self, request: &Request) -> bool {
        request.hdr && request.size == self.size() && alternate(request.samples).is_some()
    }

    fn supported_by(self, adapter: &RenderAdapter) -> bool {
        [
            (self.color_format, TextureUsages::RENDER_ATTACHMENT),
            (CORE_3D_DEPTH_FORMAT, self.depth.usage),
        ]
        .into_iter()
        .all(|(format, usage)| {
            let features = adapter.get_texture_format_features(format);
            features.allowed_usages.contains(usage)
                && features.flags.sample_count_supported(2)
                && features.flags.sample_count_supported(4)
        })
    }
}

impl Reservation {
    pub(super) fn observe(
        &mut self,
        world: &World,
        device: &RenderDevice,
        view: Option<View>,
        request: Option<&Request>,
    ) {
        match self {
            Self::Pending => {
                *self = if let Some(view) = view
                    && view.supported_by(world.resource::<RenderAdapter>())
                {
                    debug!(size = ?view.size(), "Reserving alternate HDR MSAA attachments");
                    Self::Ready {
                        device: device.clone(),
                        view,
                    }
                } else {
                    Self::Unavailable
                };
            }
            Self::Ready {
                device: owner,
                view: original,
            } if owner.wgpu_device() != device.wgpu_device()
                || view.is_none_or(|view| !original.same_targets(view))
                || request.is_some_and(|request| !original.matches_request(request)) =>
            {
                *self = Self::Unavailable;
            }
            _ => {}
        }
    }

    pub(super) fn inactive_samples(&self, view: View) -> Option<Msaa> {
        // Refresh the unused descriptor before Bevy ages the private cache.
        let Self::Ready { .. } = self else {
            return None;
        };
        alternate(view.depth.samples)
    }

    pub(super) fn inactive_depth(&mut self, depth: DepthTarget) -> Option<DepthTarget> {
        let Self::Ready { view, .. } = self else {
            return None;
        };
        if !view.matches_depth(depth) {
            *self = Self::Unavailable;
            return None;
        }
        Some(DepthTarget {
            samples: alternate(depth.samples)?,
            ..depth
        })
    }

    pub(super) fn supports_switch(
        &self,
        depth: DepthTarget,
        active: Msaa,
        request: &Request,
    ) -> bool {
        matches!(self, Self::Ready { view, .. }
            if view.matches_depth(depth) && view.matches_request(request)
                && alternate(active) == Some(request.samples))
    }
}

fn alternate(samples: Msaa) -> Option<Msaa> {
    match samples {
        Msaa::Sample2 => Some(Msaa::Sample4),
        Msaa::Sample4 => Some(Msaa::Sample2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr_view(size: UVec2, samples: Msaa) -> Option<View> {
        View::new(
            SceneView {
                hdr: true,
                size: Some(size),
                format: TextureFormat::Rgba16Float,
                samples,
            },
            TextureUsages::RENDER_ATTACHMENT,
            DepthTarget {
                size,
                samples,
                usage: TextureUsages::RENDER_ATTACHMENT,
            },
        )
    }

    #[test]
    fn reservation_limits_size_and_reuses_only_the_hdr_sample_pair() {
        let native = UVec2::new(2880, 1920);
        let view = hdr_view(native, Msaa::Sample2).unwrap();
        assert!(view.same_targets(hdr_view(native, Msaa::Sample4).unwrap()));
        assert!(!view.same_targets(View {
            color_format: TextureFormat::Rg11b10Ufloat,
            ..view
        }));
        assert!(view.matches_request(&Request::new(true, native, Msaa::Sample4)));
        assert!(!view.matches_request(&Request::new(false, native, Msaa::Sample4)));
        assert!(!view.matches_request(&Request::new(true, native, Msaa::Off)));
        assert!(!view.matches_request(&Request::new(true, native - UVec2::ONE, Msaa::Sample4)));
        assert!(hdr_view(UVec2::new(3840, 2160), Msaa::Sample2).is_none());
    }
}
