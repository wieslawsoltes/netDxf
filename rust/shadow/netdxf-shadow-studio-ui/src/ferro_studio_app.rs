#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{ObjectId, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_rendering::{IRenderBackend, RenderFrame, RenderImage, Viewport};
#[allow(unused_imports)]
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
#[allow(unused_imports)]
use netdxf_shadow_studio_core::Studio;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};

/// Interactive commands dispatched from a FerroUI window or browser shell into [`FerroStudioApp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FerroStudioCommand {
    Pan { dx: f64, dy: f64 },
    ZoomBy { factor: f64 },
    ZoomToFit { layout: String, margin_ratio: f64 },
    Pick { layout: String, screen_x: f64, screen_y: f64, pixel_tolerance: f64 },
    Select { ids: Vec<ObjectId> },
    ClearSelection,
    TogglePanel { panel: FerroStudioPanel },
    SetLayout { layout: String },
    OpenSample { sample_name: String },
    Undo,
    Redo,
}

/// Serializable FerroUI view-model snapshot for rendering panels, status bars, and toolbars.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FerroStudioViewState {
    pub title: String,
    pub document_id: String,
    pub active_layout: String,
    pub revision: i64,
    pub entity_count: usize,
    pub layers: Vec<String>,
    pub blocks: Vec<String>,
    pub layouts: Vec<String>,
    pub selection: Vec<ObjectId>,
    pub active_panels: Vec<FerroStudioPanel>,
    pub viewport: Viewport,
    pub background_argb: u32,
}

/// FerroUI Studio view-model state driving viewport pan/zoom, panels, commands, and Skia rendering.
pub struct FerroStudioApp {
    pub studio: Studio,
    pub active_layout: String,
    pub viewport: Viewport,
    pub background_argb: u32,
    pub active_panels: Vec<FerroStudioPanel>,
    pub backend: SkiaRenderBackend,
}

impl FerroStudioApp {
    pub fn new(sample_name: &str) -> Self {
        Self {
            studio: Studio::from_sample("doc-1", sample_name),
            active_layout: "Model".to_string(),
            viewport: Viewport::default(),
            background_argb: 0xFF18_1A1F,
            active_panels: vec![
                FerroStudioPanel::Viewport,
                FerroStudioPanel::Layers,
                FerroStudioPanel::Properties,
                FerroStudioPanel::AgentChat,
            ],
            backend: SkiaRenderBackend::new(),
        }
    }

    pub fn from_dxf_bytes(document_id: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        let studio = Studio::from_dxf_bytes(document_id, bytes).map_err(|e| e.to_string())?;
        Ok(Self {
            studio,
            active_layout: "Model".to_string(),
            viewport: Viewport::default(),
            background_argb: 0xFF18_1A1F,
            active_panels: vec![
                FerroStudioPanel::Viewport,
                FerroStudioPanel::Layers,
                FerroStudioPanel::Properties,
                FerroStudioPanel::AgentChat,
            ],
            backend: SkiaRenderBackend::new(),
        })
    }

    /// Dispatches a FerroUI command and returns the updated serializable view state.
    pub fn dispatch(&mut self, command: FerroStudioCommand) -> Result<FerroStudioViewState, String> {
        match command {
            FerroStudioCommand::Pan { dx, dy } => self.pan(dx, dy),
            FerroStudioCommand::ZoomBy { factor } => self.zoom_by(factor),
            FerroStudioCommand::ZoomToFit {
                layout,
                margin_ratio,
            } => {
                self.active_layout = layout.clone();
                self.zoom_to_fit(&layout, margin_ratio);
            }
            FerroStudioCommand::Pick {
                layout,
                screen_x,
                screen_y,
                pixel_tolerance,
            } => {
                let hits = self.pick(&layout, screen_x, screen_y, pixel_tolerance);
                self.select(hits);
            }
            FerroStudioCommand::Select { ids } => self.select(ids),
            FerroStudioCommand::ClearSelection => self.clear_selection(),
            FerroStudioCommand::TogglePanel { panel } => self.toggle_panel(panel),
            FerroStudioCommand::SetLayout { layout } => {
                self.active_layout = layout;
            }
            FerroStudioCommand::OpenSample { sample_name } => {
                self.studio = Studio::from_sample(self.studio.document_id.clone(), &sample_name);
                self.active_layout = "Model".to_string();
                self.zoom_to_fit("Model", 0.08);
            }
            FerroStudioCommand::Undo => {
                let _ = self.studio.cad_undo();
            }
            FerroStudioCommand::Redo => {
                let _ = self.studio.cad_redo();
            }
        }
        Ok(self.view_state())
    }

    /// Builds a serializable FerroUI view-model snapshot of the current Studio shell.
    pub fn view_state(&self) -> FerroStudioViewState {
        let snap = self.studio.current_snapshot();
        FerroStudioViewState {
            title: StudioWebAssets::APP_TITLE.to_string(),
            document_id: self.studio.document_id.clone(),
            active_layout: self.active_layout.clone(),
            revision: snap.revision,
            entity_count: snap.objects.len(),
            layers: self.layers(),
            blocks: self.blocks(),
            layouts: self.layouts(),
            selection: self.studio.selection.clone(),
            active_panels: self.active_panels.clone(),
            viewport: self.viewport,
            background_argb: self.background_argb,
        }
    }

    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.viewport.center = Vec3::xy(
            self.viewport.center.x - dx / self.viewport.zoom,
            self.viewport.center.y + dy / self.viewport.zoom,
        );
    }

    pub fn zoom_by(&mut self, factor: f64) {
        self.viewport.zoom = (self.viewport.zoom * factor).clamp(1e-4, 1e6);
    }

    pub fn zoom_to_fit(&mut self, layout: &str, margin_ratio: f64) {
        let scene = self.studio.build_cad_scene(layout);
        if scene.bounds.is_empty() {
            return;
        }
        self.viewport.center = scene.bounds.center();
        let w = scene.bounds.width().max(1e-6);
        let h = scene.bounds.height().max(1e-6);
        let scale = (1.0 - margin_ratio.clamp(0.0, 0.4)).max(0.1);
        let zx = (self.viewport.width * scale) / w;
        let zy = (self.viewport.height * scale) / h;
        self.viewport.zoom = zx.min(zy).clamp(1e-4, 1e6);
    }

    pub fn pick(
        &mut self,
        layout: &str,
        screen_x: f64,
        screen_y: f64,
        pixel_tolerance: f64,
    ) -> Vec<ObjectId> {
        let world = self.viewport.screen_to_world(Vec3::xy(screen_x, screen_y));
        let world_tol = (pixel_tolerance / self.viewport.zoom.max(1e-6)).max(1e-6);
        let render_scene = self.studio.compile_render_scene(layout);
        netdxf_shadow_rendering::RenderHitTesting::hit_test(&render_scene, world, world_tol)
    }

    pub fn export_dxf_bytes(&self) -> Result<Vec<u8>, String> {
        self.studio
            .export_dxf_bytes(false)
            .map_err(|e| e.to_string())
    }

    pub fn toggle_panel(&mut self, panel: FerroStudioPanel) {
        if let Some(pos) = self.active_panels.iter().position(|p| *p == panel) {
            self.active_panels.remove(pos);
        } else {
            self.active_panels.push(panel);
        }
    }

    pub fn layers(&self) -> Vec<String> {
        self.studio.layers()
    }

    pub fn blocks(&self) -> Vec<String> {
        self.studio.blocks()
    }

    pub fn layouts(&self) -> Vec<String> {
        self.studio.layouts()
    }

    pub fn select(&mut self, ids: Vec<ObjectId>) {
        self.studio.selection = ids;
    }

    pub fn clear_selection(&mut self) {
        self.studio.selection.clear();
    }

    pub fn current_snapshot(&self) -> std::sync::Arc<netdxf_shadow::ShadowSnapshot> {
        self.studio.current_snapshot()
    }

    pub fn render_svg(&mut self, layout: &str) -> String {
        let scene = self.studio.compile_render_scene(layout);
        let frame = RenderFrame {
            viewport: self.viewport,
            background_argb: self.background_argb,
            device_pixel_ratio: 1.0,
            ..Default::default()
        };
        self.backend.render_svg(&scene, &frame)
    }

    pub fn render_viewport(&mut self, layout: &str) -> Result<RenderImage, String> {
        let scene = self.studio.compile_render_scene(layout);
        let frame = RenderFrame {
            viewport: self.viewport,
            background_argb: self.background_argb,
            device_pixel_ratio: 1.0,
            ..Default::default()
        };
        self.backend.render(&scene, &frame)
    }
}
