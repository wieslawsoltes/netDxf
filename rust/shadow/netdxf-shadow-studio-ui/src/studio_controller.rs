use crate::studio_command_catalog::{ParsedCoordInput, StudioCommandCatalog};
use netdxf::header::DxfVersion;
use netdxf_shadow::{
    Bounds2, IShadowGraphStore, ObjectId, ShadowGraphPatch, ShadowObject, ShadowObjectChange,
    ShadowObjectKind, ShadowSnapshot, ShadowValue, Structure, Vec3,
};
use netdxf_shadow_agents::{AgentOptions, AgentPermissionMode, AgentSession};
use netdxf_shadow_agents_hosting::ExternalAgentProcess;
use netdxf_shadow_exchange_dwg::{DrawingEncoding, DrawingExchange, DwgConverterConfig};
use netdxf_shadow_rendering::{RenderFrame, RenderScene, Viewport};
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
use netdxf_shadow_studio_core::{
    CadBlockBeginRequest, CadBlockFinishRequest, CadHealthRequest, PropertyRequest, Studio,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

/// Top-level Ribbon tabs matching the original Shadow CAD Studio shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RibbonTab {
    #[default]
    Home,
    Insert,
    Annotate,
    View,
    Manage,
    Analyze,
    Modules,
    Agents,
}

impl RibbonTab {
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Insert,
        Self::Annotate,
        Self::View,
        Self::Manage,
        Self::Analyze,
        Self::Modules,
        Self::Agents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Insert => "Insert",
            Self::Annotate => "Annotate",
            Self::View => "View",
            Self::Manage => "Manage",
            Self::Analyze => "Analyze",
            Self::Modules => "Modules",
            Self::Agents => "Agents",
        }
    }
}

/// Ribbon display mode (`ribbon-layout.mjs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RibbonDisplayMode {
    #[default]
    Full,
    Compact,
    TabsOnly,
    Hidden,
}

impl RibbonDisplayMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Full => Self::Compact,
            Self::Compact => Self::TabsOnly,
            Self::TabsOnly => Self::Hidden,
            Self::Hidden => Self::Full,
        }
    }
}

/// Docked Studio palettes covering all panels in the original Shadow CAD Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PaletteId {
    #[default]
    Properties,
    Layers,
    Blocks,
    Symbols,
    Explorer,
    Graph,
    Health,
    Modules,
    Workspaces,
    Agents,
}

impl PaletteId {
    pub const ALL: [Self; 10] = [
        Self::Properties,
        Self::Layers,
        Self::Blocks,
        Self::Symbols,
        Self::Explorer,
        Self::Graph,
        Self::Health,
        Self::Modules,
        Self::Workspaces,
        Self::Agents,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Properties => "PROPERTIES",
            Self::Layers => "LAYERS",
            Self::Blocks => "BLOCKS",
            Self::Symbols => "SYMBOLS",
            Self::Explorer => "EXPLORER",
            Self::Graph => "GRAPH",
            Self::Health => "HEALTH",
            Self::Modules => "MODULES",
            Self::Workspaces => "WORKSPACES",
            Self::Agents => "AGENTS",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Properties => "Props",
            Self::Layers => "Layers",
            Self::Blocks => "Blocks",
            Self::Symbols => "Symbols",
            Self::Explorer => "Explore",
            Self::Graph => "Graph",
            Self::Health => "Health",
            Self::Modules => "Modules",
            Self::Workspaces => "Space",
            Self::Agents => "Agents",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PaletteDockSide {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RenderBackendMode {
    #[default]
    FerroVector,
    SkiaRaster,
    SvgPreview,
}

impl RenderBackendMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FerroVector => "FerroUI Vector",
            Self::SkiaRaster => "Skia Raster",
            Self::SvgPreview => "SVG Vector",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::FerroVector => Self::SkiaRaster,
            Self::SkiaRaster => Self::SvgPreview,
            Self::SvgPreview => Self::FerroVector,
        }
    }
}

/// Active interactive CAD tool in the viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ActiveTool {
    #[default]
    Select,
    Pan,
    ZoomWindow,
    Line,
    Polyline,
    Rectangle,
    Circle,
    Arc,
    Ellipse,
    Text,
    MText,
    DimLinear,
    DimAligned,
    DimRadial,
    DimDiametric,
    Hatch,
    InsertBlock,
    InsertSymbol,
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
    Offset,
    MeasureDistance,
    MeasureArea,
}

impl ActiveTool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "SELECT",
            Self::Pan => "PAN",
            Self::ZoomWindow => "ZOOMWINDOW",
            Self::Line => "LINE",
            Self::Polyline => "PLINE",
            Self::Rectangle => "RECTANG",
            Self::Circle => "CIRCLE",
            Self::Arc => "ARC",
            Self::Ellipse => "ELLIPSE",
            Self::Text => "TEXT",
            Self::MText => "MTEXT",
            Self::DimLinear => "DIMLINEAR",
            Self::DimAligned => "DIMALIGNED",
            Self::DimRadial => "DIMRADIUS",
            Self::DimDiametric => "DIMDIAMETER",
            Self::Hatch => "HATCH",
            Self::InsertBlock => "INSERT",
            Self::InsertSymbol => "INSERTSYMBOL",
            Self::Move => "MOVE",
            Self::Copy => "COPY",
            Self::Rotate => "ROTATE",
            Self::Scale => "SCALE",
            Self::Mirror => "MIRROR",
            Self::Offset => "OFFSET",
            Self::MeasureDistance => "DIST",
            Self::MeasureArea => "AREA",
        }
    }
}

/// Drafting aid toggles matching the original Shadow Studio status bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DraftingAids {
    pub grid: bool,
    pub grid_spacing: f64,
    pub snap: bool,
    pub snap_spacing: f64,
    pub ortho: bool,
    pub polar: bool,
    pub polar_angle_deg: f64,
    pub osnap: bool,
    pub dynamic_input: bool,
    pub lineweight_display: bool,
    pub graph_overlay: bool,
    pub selection_cycling: bool,
}

impl Default for DraftingAids {
    fn default() -> Self {
        Self {
            grid: true,
            grid_spacing: 10.0,
            snap: false,
            snap_spacing: 5.0,
            ortho: false,
            polar: false,
            polar_angle_deg: 45.0,
            osnap: true,
            dynamic_input: true,
            lineweight_display: true,
            graph_overlay: false,
            selection_cycling: false,
        }
    }
}

/// Named UI workspace layout profile (`workspace-profiles.mjs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiWorkspaceProfile {
    pub name: String,
    pub preset: bool,
    pub ribbon_tab: RibbonTab,
    pub ribbon_mode: RibbonDisplayMode,
    pub palette_open: bool,
    pub palette_dock: PaletteDockSide,
    pub active_palette: PaletteId,
    pub command_line_visible: bool,
    pub command_history_open: bool,
    pub graph_overlay: bool,
}

/// Mouse button enum decoupled from GUI backend types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadMouseButton {
    Left,
    Middle,
    Right,
}

/// Active OSNAP hit for HUD & marker rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveSnapHit {
    pub kind: &'static str,
    pub world: Vec3,
    pub screen_x: f64,
    pub screen_y: f64,
}

/// Interactive drag-marquee selection rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarqueeRect {
    pub start_x: f64,
    pub start_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub crossing: bool,
}

/// Complete frame payload passed to the FerroUI `CadViewportControl` renderer.
pub struct ViewportFrameData {
    pub scene: RenderScene,
    pub viewport: Viewport,
    pub background_argb: u32,
    pub selection: BTreeSet<ObjectId>,
    pub grips: Vec<(ObjectId, usize, f64, f64)>,
    pub active_snap: Option<ActiveSnapHit>,
    pub marquee: Option<MarqueeRect>,
    pub preview_segments: Vec<((f64, f64), (f64, f64))>,
    pub preview_circles: Vec<((f64, f64), f64)>,
    pub graph_edges: Vec<((f64, f64), (f64, f64))>,
    pub cursor_screen: Option<(f64, f64)>,
    pub cursor_world: Vec3,
    pub dynamic_hud: Option<String>,
    pub active_layout: String,
    pub block_editor_name: Option<String>,
    pub aids: DraftingAids,
}

/// Single command history log line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandLogEntry {
    pub kind: String,
    pub text: String,
}

/// Single open drawing document tab inside `StudioController`.
pub struct StudioDocumentTab {
    pub id: String,
    pub title: String,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub studio: Studio,
    pub viewport: Viewport,
    pub active_layout: String,
    pub current_layer: String,
    pub current_color_index: i16,
    pub isolated_layers_backup: Option<BTreeMap<String, bool>>,
    pub captured_layer_states: BTreeMap<String, BTreeMap<String, (bool, bool, bool)>>,
    pub undo_stack: Vec<Arc<ShadowSnapshot>>,
    pub redo_stack: Vec<Arc<ShadowSnapshot>>,
    pub cached_scene_revision: i64,
    pub cached_scene_layout: String,
    pub cached_scene: Option<RenderScene>,
}

impl StudioDocumentTab {
    pub fn from_sample(id: impl Into<String>, title: impl Into<String>, sample: &str) -> Self {
        let id = id.into();
        let mut studio = Studio::from_sample(id.clone(), sample);
        let mut viewport = Viewport {
            width: 960.0,
            height: 600.0,
            ..Viewport::default()
        };
        let scene = studio.compile_render_scene("Model");
        fit_viewport_to_bounds(&mut viewport, scene.bounds, 0.12);
        let rev = studio.current_snapshot().revision;
        Self {
            id,
            title: title.into(),
            file_path: None,
            dirty: false,
            studio,
            viewport,
            active_layout: "Model".to_string(),
            current_layer: "0".to_string(),
            current_color_index: 256,
            isolated_layers_backup: None,
            captured_layer_states: BTreeMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cached_scene_revision: rev,
            cached_scene_layout: "Model".to_string(),
            cached_scene: Some(scene),
        }
    }

    pub fn from_dxf_bytes(
        id: impl Into<String>,
        title: impl Into<String>,
        file_path: Option<PathBuf>,
        bytes: &[u8],
    ) -> Result<Self, String> {
        let id = id.into();
        let mut studio =
            Studio::from_dxf_bytes(id.clone(), bytes).map_err(|e| format!("DXF load error: {e}"))?;
        let mut viewport = Viewport {
            width: 960.0,
            height: 600.0,
            ..Viewport::default()
        };
        let scene = studio.compile_render_scene("Model");
        fit_viewport_to_bounds(&mut viewport, scene.bounds, 0.12);
        let rev = studio.current_snapshot().revision;
        Ok(Self {
            id,
            title: title.into(),
            file_path,
            dirty: false,
            studio,
            viewport,
            active_layout: "Model".to_string(),
            current_layer: "0".to_string(),
            current_color_index: 256,
            isolated_layers_backup: None,
            captured_layer_states: BTreeMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cached_scene_revision: rev,
            cached_scene_layout: "Model".to_string(),
            cached_scene: Some(scene),
        })
    }

    /// Commits a batch of upserts/removals onto the active snapshot with full Undo/Redo history.
    pub fn commit_patch_ops(&mut self, upserts: Vec<ShadowObject>, removals: Vec<ObjectId>) -> bool {
        let cur = self.studio.current_snapshot();
        let mut changes = Vec::with_capacity(upserts.len() + removals.len());
        for obj in upserts {
            let before = cur.objects.get(&obj.id).map(|o| (**o).clone());
            changes.push(ShadowObjectChange {
                id: obj.id.clone(),
                before,
                after: Some(obj),
            });
        }
        for id in removals {
            if let Some(existing) = cur.objects.get(&id) {
                changes.push(ShadowObjectChange {
                    id,
                    before: Some((**existing).clone()),
                    after: None,
                });
            }
        }
        if changes.is_empty() {
            return false;
        }
        let patch = ShadowGraphPatch::new(cur.document_id.clone(), cur.revision, changes);
        if self.studio.session.apply_patch(&patch).is_ok() {
            self.undo_stack.push(cur);
            if self.undo_stack.len() > 100 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
            self.invalidate_scene();
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn render_scene(&mut self) -> RenderScene {
        let rev = self.studio.current_snapshot().revision;
        if self.cached_scene_revision == rev && self.cached_scene_layout == self.active_layout {
            if let Some(ref scene) = self.cached_scene {
                return scene.clone();
            }
        }
        let scene = self.studio.compile_render_scene(&self.active_layout);
        self.cached_scene_revision = rev;
        self.cached_scene_layout = self.active_layout.clone();
        self.cached_scene = Some(scene.clone());
        scene
    }

    pub fn invalidate_scene(&mut self) {
        self.cached_scene = None;
    }

    pub fn zoom_extents(&mut self) {
        let scene = self.render_scene();
        fit_viewport_to_bounds(&mut self.viewport, scene.bounds, 0.12);
    }
}

/// Complete headless controller powering the FerroUI CAD Studio desktop & web shells.
pub struct StudioController {
    pub documents: Vec<StudioDocumentTab>,
    pub active_doc_index: usize,
    next_doc_seq: usize,

    // Chrome & Layout state
    pub active_workspace_name: String,
    pub workspace_profiles: Vec<UiWorkspaceProfile>,
    pub ribbon_tab: RibbonTab,
    pub ribbon_mode: RibbonDisplayMode,
    pub palette_open: bool,
    pub palette_dock: PaletteDockSide,
    pub active_palette: PaletteId,
    pub command_line_visible: bool,
    pub command_history_open: bool,
    pub clean_screen: bool,
    pub render_backend: RenderBackendMode,
    pub background_argb: u32,
    pub aids: DraftingAids,

    // Interactive tool & pointer state
    pub active_tool: ActiveTool,
    pub tool_points: Vec<Vec3>,
    pub pending_text: String,
    pub pending_block_name: Option<String>,
    pub pending_symbol_id: Option<String>,
    pub last_command: String,
    pub cursor_screen: Option<(f64, f64)>,
    pub cursor_world: Vec3,
    pub active_snap: Option<ActiveSnapHit>,
    pan_anchor: Option<(f64, f64, Vec3)>,
    marquee: Option<MarqueeRect>,
    dragging_grip: Option<(ObjectId, usize, Vec3)>,
    selection_cycle_candidates: Vec<ObjectId>,
    selection_cycle_index: usize,

    // Command history & toast notifications
    pub command_log: Vec<CommandLogEntry>,
    pub toast_message: Option<String>,

    // Discipline module toggles & caches
    pub enabled_modules: BTreeSet<String>,
    pub last_health_diagnostics: Vec<String>,
    pub last_module_output: Value,
    pub last_graph_output: Value,

    // Embedded Skia backend, Agent session, and optional external child-process RPC host
    pub skia_backend: SkiaRenderBackend,
    pub agent_session: AgentSession,
    pub external_agent: Option<ExternalAgentProcess>,
    pub external_agent_status: String,
    pub last_mcp_result: String,
}

impl Default for StudioController {
    fn default() -> Self {
        Self::new("pid")
    }
}

impl StudioController {
    pub fn new(initial_sample: &str) -> Self {
        let doc = StudioDocumentTab::from_sample("doc-1", format!("Drawing1 ({initial_sample})"), initial_sample);
        let presets = default_workspace_profiles();
        let mut enabled_modules = BTreeSet::new();
        enabled_modules.insert("pid".to_string());
        enabled_modules.insert("electrical".to_string());
        enabled_modules.insert("piping".to_string());

        let agent_opts = AgentOptions {
            permission_mode: AgentPermissionMode::WorkspaceWrite,
            ..Default::default()
        };

        let mut ctrl = Self {
            documents: vec![doc],
            active_doc_index: 0,
            next_doc_seq: 2,
            active_workspace_name: "Drafting & Annotation".to_string(),
            workspace_profiles: presets,
            ribbon_tab: RibbonTab::Home,
            ribbon_mode: RibbonDisplayMode::Full,
            palette_open: true,
            palette_dock: PaletteDockSide::Right,
            active_palette: PaletteId::Properties,
            command_line_visible: true,
            command_history_open: true,
            clean_screen: false,
            render_backend: RenderBackendMode::FerroVector,
            background_argb: 0xFF16_1920,
            aids: DraftingAids::default(),
            active_tool: ActiveTool::Select,
            tool_points: Vec::new(),
            pending_text: "NOTE".to_string(),
            pending_block_name: None,
            pending_symbol_id: None,
            last_command: "LINE".to_string(),
            cursor_screen: None,
            cursor_world: Vec3::ZERO,
            active_snap: None,
            pan_anchor: None,
            marquee: None,
            dragging_grip: None,
            selection_cycle_candidates: Vec::new(),
            selection_cycle_index: 0,
            command_log: Vec::new(),
            toast_message: None,
            enabled_modules,
            last_health_diagnostics: Vec::new(),
            last_module_output: Value::Null,
            last_graph_output: Value::Null,
            skia_backend: SkiaRenderBackend::new(),
            agent_session: AgentSession::new(agent_opts),
            external_agent: None,
            external_agent_status: "Disconnected (local in-process MCP active)".to_string(),
            last_mcp_result: String::new(),
        };
        ctrl.log_info(format!(
            "Shadow CAD Studio ready — opened '{initial_sample}' sample. Type HELP or press Ctrl+K to search commands."
        ));
        ctrl
    }

    pub fn active_doc(&self) -> &StudioDocumentTab {
        &self.documents[self.active_doc_index.min(self.documents.len().saturating_sub(1))]
    }

    pub fn active_doc_mut(&mut self) -> &mut StudioDocumentTab {
        let idx = self.active_doc_index.min(self.documents.len().saturating_sub(1));
        &mut self.documents[idx]
    }

    pub fn log_info(&mut self, msg: impl Into<String>) {
        self.push_log("info", msg.into());
    }

    pub fn log_command(&mut self, msg: impl Into<String>) {
        self.push_log("cmd", msg.into());
    }

    pub fn log_error(&mut self, msg: impl Into<String>) {
        let s = msg.into();
        self.toast_message = Some(s.clone());
        self.push_log("error", s);
    }

    fn push_log(&mut self, kind: &str, text: String) {
        self.command_log.push(CommandLogEntry {
            kind: kind.to_string(),
            text,
        });
        if self.command_log.len() > 250 {
            let drop_n = self.command_log.len() - 250;
            self.command_log.drain(0..drop_n);
        }
    }

    // -------------------------------------------------------------------------
    // Document Tab Management & File I/O
    // -------------------------------------------------------------------------

    pub fn new_blank_document(&mut self) {
        let n = self.next_doc_seq;
        self.next_doc_seq += 1;
        let doc = StudioDocumentTab::from_sample(format!("doc-{n}"), format!("Drawing{n}"), "empty");
        self.documents.push(doc);
        self.active_doc_index = self.documents.len() - 1;
        self.cancel_tool();
        self.log_info(format!("Created blank drawing Drawing{n}."));
    }

    pub fn open_sample_tab(&mut self, sample: &str) {
        let n = self.next_doc_seq;
        self.next_doc_seq += 1;
        let doc =
            StudioDocumentTab::from_sample(format!("doc-{n}"), format!("Sample: {sample}"), sample);
        self.documents.push(doc);
        self.active_doc_index = self.documents.len() - 1;
        self.cancel_tool();
        self.log_info(format!("Opened built-in sample '{sample}'."));
    }

    pub fn switch_document(&mut self, index: usize) {
        if index < self.documents.len() {
            self.active_doc_index = index;
            self.cancel_tool();
            let title = self.active_doc().title.clone();
            self.log_info(format!("Switched to drawing '{title}'."));
        }
    }

    pub fn close_document(&mut self, index: usize) {
        if self.documents.len() <= 1 {
            self.new_blank_document();
            self.documents.remove(0);
            self.active_doc_index = 0;
            return;
        }
        if index < self.documents.len() {
            let removed = self.documents.remove(index);
            if self.active_doc_index >= self.documents.len() {
                self.active_doc_index = self.documents.len() - 1;
            }
            self.log_info(format!("Closed drawing '{}'.", removed.title));
        }
    }

    pub fn close_other_documents(&mut self) {
        let active = self.documents.remove(self.active_doc_index);
        self.documents.clear();
        self.documents.push(active);
        self.active_doc_index = 0;
        self.log_info("Closed all other drawings.");
    }

    pub fn open_file_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
        let dxf_bytes = if DrawingExchange::is_dwg(&bytes) {
            let exchange = DrawingExchange::default();
            let mut doc = exchange
                .convert_dwg_via_cli(&bytes, &DwgConverterConfig::libre_dwg())
                .map_err(|e| e.message)?;
            doc.save_to_bytes(false)
                .map_err(|e| format!("DWG conversion DXF save failed: {e}"))?
        } else {
            bytes
        };
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Opened.dxf")
            .to_string();
        let n = self.next_doc_seq;
        self.next_doc_seq += 1;
        let tab = StudioDocumentTab::from_dxf_bytes(
            format!("doc-{n}"),
            title.clone(),
            Some(path.to_path_buf()),
            &dxf_bytes,
        )?;
        self.documents.push(tab);
        self.active_doc_index = self.documents.len() - 1;
        self.cancel_tool();
        self.log_info(format!("Opened '{}' ({} entities).", title, self.active_doc().studio.current_snapshot().entity_ids.len()));
        Ok(())
    }

    pub fn save_active_file(
        &mut self,
        path: &std::path::Path,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
    ) -> Result<usize, String> {
        let is_binary = matches!(encoding, DrawingEncoding::DxfBinary);
        let bytes = if let Some(ver) = version {
            let raw = self
                .active_doc()
                .studio
                .export_dxf_bytes(false)
                .map_err(|e| e.to_string())?;
            let exchange = DrawingExchange::default();
            let res = exchange
                .convert(&raw, encoding, Some(ver))
                .map_err(|e| e.message)?;
            res.content
        } else {
            self.active_doc()
                .studio
                .export_dxf_bytes(is_binary)
                .map_err(|e| e.to_string())?
        };
        std::fs::write(path, &bytes)
            .map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
        let tab = self.active_doc_mut();
        tab.file_path = Some(path.to_path_buf());
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            tab.title = name.to_string();
        }
        tab.dirty = false;
        self.log_info(format!("Saved {} bytes to '{}'.", bytes.len(), path.display()));
        Ok(bytes.len())
    }

    pub fn export_active_svg(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let svg = self.render_active_svg();
        std::fs::write(path, svg.as_bytes())
            .map_err(|e| format!("Failed to export SVG '{}': {e}", path.display()))?;
        self.log_info(format!("Exported SVG ({} bytes) to '{}'.", svg.len(), path.display()));
        Ok(svg.len())
    }

    pub fn render_active_svg(&mut self) -> String {
        let bg = self.background_argb;
        let (scene, viewport) = {
            let tab = self.active_doc_mut();
            let s = tab.render_scene();
            (s, tab.viewport)
        };
        let frame = RenderFrame {
            viewport,
            background_argb: bg,
            ..RenderFrame::default()
        };
        self.skia_backend.render_svg(&scene, &frame)
    }

    pub fn render_active_rgba8(&mut self, width: u32, height: u32) -> Vec<u8> {
        let bg = self.background_argb;
        let (scene, mut viewport) = {
            let tab = self.active_doc_mut();
            let s = tab.render_scene();
            (s, tab.viewport)
        };
        viewport.width = width.max(1) as f64;
        viewport.height = height.max(1) as f64;
        let frame = RenderFrame {
            viewport,
            background_argb: bg,
            ..RenderFrame::default()
        };
        self.skia_backend.render_pixels(&scene, &frame)
    }

    pub fn load_shx_font_file(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read font '{}': {e}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("custom.shx")
            .to_string();
        self.active_doc_mut().studio.load_font(&name, &bytes);
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!("Loaded SHX font '{name}' ({} bytes).", bytes.len()));
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Workspace Profiles & Chrome Actions
    // -------------------------------------------------------------------------

    pub fn apply_workspace_profile(&mut self, name: &str) -> bool {
        let Some(p) = self
            .workspace_profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return false;
        };
        self.active_workspace_name = p.name;
        self.ribbon_tab = p.ribbon_tab;
        self.ribbon_mode = p.ribbon_mode;
        self.palette_open = p.palette_open;
        self.palette_dock = p.palette_dock;
        self.active_palette = p.active_palette;
        self.command_line_visible = p.command_line_visible;
        self.command_history_open = p.command_history_open;
        self.aids.graph_overlay = p.graph_overlay;
        self.clean_screen = false;
        self.log_info(format!("Activated workspace '{}'.", self.active_workspace_name));
        true
    }

    pub fn save_workspace_profile(&mut self, name: impl Into<String>) {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return;
        }
        let profile = UiWorkspaceProfile {
            name: name.clone(),
            preset: false,
            ribbon_tab: self.ribbon_tab,
            ribbon_mode: self.ribbon_mode,
            palette_open: self.palette_open,
            palette_dock: self.palette_dock,
            active_palette: self.active_palette,
            command_line_visible: self.command_line_visible,
            command_history_open: self.command_history_open,
            graph_overlay: self.aids.graph_overlay,
        };
        if let Some(existing) = self
            .workspace_profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&name) && !p.preset)
        {
            *existing = profile;
        } else {
            self.workspace_profiles.push(profile);
        }
        self.active_workspace_name = name.clone();
        self.log_info(format!("Saved UI workspace '{name}'."));
    }

    pub fn delete_workspace_profile(&mut self, name: &str) -> bool {
        let before = self.workspace_profiles.len();
        self.workspace_profiles
            .retain(|p| p.preset || !p.name.eq_ignore_ascii_case(name));
        self.workspace_profiles.len() != before
    }

    pub fn toggle_clean_screen(&mut self) {
        self.clean_screen = !self.clean_screen;
        if self.clean_screen {
            self.ribbon_mode = RibbonDisplayMode::Hidden;
            self.palette_open = false;
        } else {
            self.ribbon_mode = RibbonDisplayMode::Full;
            self.palette_open = true;
        }
    }

    pub fn open_palette(&mut self, palette: PaletteId) {
        self.active_palette = palette;
        self.palette_open = true;
        self.clean_screen = false;
    }

    pub fn toggle_palette_dock(&mut self) {
        self.palette_dock = match self.palette_dock {
            PaletteDockSide::Left => PaletteDockSide::Right,
            PaletteDockSide::Right => PaletteDockSide::Left,
        };
    }

    pub fn reset_ui(&mut self) {
        self.apply_workspace_profile("Drafting & Annotation");
        self.aids = DraftingAids::default();
        self.render_backend = RenderBackendMode::FerroVector;
        self.log_info("Interface reset to defaults.");
    }

    // -------------------------------------------------------------------------
    // Viewport Navigation & Layout Switching
    // -------------------------------------------------------------------------

    pub fn resize_viewport(&mut self, width: f64, height: f64) {
        let tab = self.active_doc_mut();
        let w = width.max(1.0);
        let h = height.max(1.0);
        if (tab.viewport.width - w).abs() > 0.5 || (tab.viewport.height - h).abs() > 0.5 {
            tab.viewport.width = w;
            tab.viewport.height = h;
        }
    }

    pub fn zoom_by(&mut self, factor: f64) {
        let tab = self.active_doc_mut();
        tab.viewport.zoom = (tab.viewport.zoom * factor).clamp(1e-4, 1e6);
    }

    pub fn zoom_at_screen(&mut self, screen_x: f64, screen_y: f64, factor: f64) {
        let tab = self.active_doc_mut();
        let before = tab.viewport.screen_to_world(Vec3::xy(screen_x, screen_y));
        tab.viewport.zoom = (tab.viewport.zoom * factor).clamp(1e-4, 1e6);
        let after = tab.viewport.screen_to_world(Vec3::xy(screen_x, screen_y));
        tab.viewport.center = Vec3::new(
            tab.viewport.center.x + (before.x - after.x),
            tab.viewport.center.y + (before.y - after.y),
            tab.viewport.center.z,
        );
    }

    pub fn pan_screen(&mut self, dx: f64, dy: f64) {
        let tab = self.active_doc_mut();
        let z = tab.viewport.zoom.max(1e-6);
        tab.viewport.center = Vec3::new(
            tab.viewport.center.x - dx / z,
            tab.viewport.center.y + dy / z,
            tab.viewport.center.z,
        );
    }

    pub fn zoom_extents(&mut self) {
        self.active_doc_mut().zoom_extents();
    }

    pub fn set_active_layout(&mut self, layout: impl Into<String>) {
        let layout = layout.into();
        let tab = self.active_doc_mut();
        tab.active_layout = layout.clone();
        tab.invalidate_scene();
        tab.zoom_extents();
        self.log_info(format!("Switched to layout '{layout}'."));
    }

    // -------------------------------------------------------------------------
    // Tool Activation, Prompting, and Snapping
    // -------------------------------------------------------------------------

    pub fn set_tool(&mut self, tool: ActiveTool) {
        self.active_tool = tool;
        self.tool_points.clear();
        self.marquee = None;
        self.dragging_grip = None;
        if tool != ActiveTool::Select {
            self.last_command = tool.name().to_string();
        }
        let prompt = self.command_prompt();
        self.log_command(format!("{} — {prompt}", tool.name()));
    }

    pub fn cancel_tool(&mut self) {
        self.active_tool = ActiveTool::Select;
        self.tool_points.clear();
        self.marquee = None;
        self.dragging_grip = None;
        self.pan_anchor = None;
        self.active_doc_mut().studio.selection.clear();
    }

    pub fn command_prompt(&self) -> String {
        let n = self.tool_points.len();
        match self.active_tool {
            ActiveTool::Select => "Command:".to_string(),
            ActiveTool::Pan => "PAN — Drag viewport to pan (Esc to exit):".to_string(),
            ActiveTool::ZoomWindow => "ZOOM WINDOW — Drag window corners:".to_string(),
            ActiveTool::Line => {
                if n == 0 {
                    "LINE — Specify first point:".to_string()
                } else {
                    "LINE — Specify next point (Enter/Right-click to finish):".to_string()
                }
            }
            ActiveTool::Polyline => {
                if n == 0 {
                    "PLINE — Specify start point:".to_string()
                } else {
                    "PLINE — Specify next vertex (Enter to finish, C to close):".to_string()
                }
            }
            ActiveTool::Rectangle => {
                if n == 0 {
                    "RECTANG — Specify first corner:".to_string()
                } else {
                    "RECTANG — Specify opposite corner:".to_string()
                }
            }
            ActiveTool::Circle => {
                if n == 0 {
                    "CIRCLE — Specify center point:".to_string()
                } else {
                    "CIRCLE — Specify radius point or enter radius:".to_string()
                }
            }
            ActiveTool::Arc => match n {
                0 => "ARC — Specify start point:".to_string(),
                1 => "ARC — Specify second point on arc:".to_string(),
                _ => "ARC — Specify end point:".to_string(),
            },
            ActiveTool::Ellipse => match n {
                0 => "ELLIPSE — Specify center point:".to_string(),
                1 => "ELLIPSE — Specify major axis endpoint:".to_string(),
                _ => "ELLIPSE — Specify minor axis distance:".to_string(),
            },
            ActiveTool::Text => format!("TEXT ('{}') — Specify insertion point:", self.pending_text),
            ActiveTool::MText => format!("MTEXT ('{}') — Specify corner point:", self.pending_text),
            ActiveTool::DimLinear => match n {
                0 => "DIMLINEAR — Specify first extension origin:".to_string(),
                1 => "DIMLINEAR — Specify second extension origin:".to_string(),
                _ => "DIMLINEAR — Specify dimension line location:".to_string(),
            },
            ActiveTool::DimAligned => match n {
                0 => "DIMALIGNED — Specify first extension origin:".to_string(),
                1 => "DIMALIGNED — Specify second extension origin:".to_string(),
                _ => "DIMALIGNED — Specify dimension line location:".to_string(),
            },
            ActiveTool::DimRadial => match n {
                0 => "DIMRADIUS — Specify circle/arc center:".to_string(),
                _ => "DIMRADIUS — Specify point on circumference:".to_string(),
            },
            ActiveTool::DimDiametric => match n {
                0 => "DIMDIAMETER — Specify first point on diameter:".to_string(),
                _ => "DIMDIAMETER — Specify opposite point on diameter:".to_string(),
            },
            ActiveTool::Hatch => "HATCH — Click to create hatch over selected region:".to_string(),
            ActiveTool::InsertBlock => format!(
                "INSERT ('{}') — Specify insertion point:",
                self.pending_block_name.as_deref().unwrap_or("Block")
            ),
            ActiveTool::InsertSymbol => format!(
                "SYMBOL ('{}') — Specify insertion point:",
                self.pending_symbol_id.as_deref().unwrap_or("Symbol")
            ),
            ActiveTool::Move => {
                if n == 0 {
                    "MOVE — Specify base point:".to_string()
                } else {
                    "MOVE — Specify second point (displacement):".to_string()
                }
            }
            ActiveTool::Copy => {
                if n == 0 {
                    "COPY — Specify base point:".to_string()
                } else {
                    "COPY — Specify destination point:".to_string()
                }
            }
            ActiveTool::Rotate => {
                if n == 0 {
                    "ROTATE — Specify base point:".to_string()
                } else {
                    "ROTATE — Specify rotation angle point or degrees:".to_string()
                }
            }
            ActiveTool::Scale => {
                if n == 0 {
                    "SCALE — Specify base point:".to_string()
                } else {
                    "SCALE — Specify scale factor or reference point:".to_string()
                }
            }
            ActiveTool::Mirror => {
                if n == 0 {
                    "MIRROR — Specify first point of mirror line:".to_string()
                } else {
                    "MIRROR — Specify second point of mirror line:".to_string()
                }
            }
            ActiveTool::Offset => "OFFSET — Enter offset distance or click offset point:".to_string(),
            ActiveTool::MeasureDistance => {
                if n == 0 {
                    "DIST — Specify first point:".to_string()
                } else {
                    "DIST — Specify second point:".to_string()
                }
            }
            ActiveTool::MeasureArea => {
                format!("AREA — Specify vertex {} (Enter to compute):", n + 1)
            }
        }
    }

    fn resolve_world_point(&mut self, screen_x: f64, screen_y: f64) -> Vec3 {
        let mut world = self
            .active_doc()
            .viewport
            .screen_to_world(Vec3::xy(screen_x, screen_y));

        // 1. OSNAP against scene vertices/centers/midpoints
        self.active_snap = None;
        if self.aids.osnap {
            let tol_world = (12.0 / self.active_doc().viewport.zoom.max(1e-6)).max(1e-4);
            let scene = self.active_doc_mut().render_scene();
            let mut best: Option<(f64, &'static str, Vec3)> = None;
            for item in &scene.items {
                for c in item.contours.iter().chain(item.strokes.iter()) {
                    for &pt in &c.points {
                        let d = (pt - world).length();
                        if d <= tol_world && best.map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, "Endpoint", pt));
                        }
                    }
                    for win in c.points.windows(2) {
                        let mid = (win[0] + win[1]) * 0.5;
                        let d = (mid - world).length();
                        if d <= tol_world && best.map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, "Midpoint", mid));
                        }
                    }
                }
                if !item.bounds.is_empty() {
                    let ctr = item.bounds.center();
                    let d = (ctr - world).length();
                    if d <= tol_world && best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d, "Center", ctr));
                    }
                }
            }
            if let Some((_, kind, snapped)) = best {
                let s = self.active_doc().viewport.world_to_screen(snapped);
                self.active_snap = Some(ActiveSnapHit {
                    kind,
                    world: snapped,
                    screen_x: s.x,
                    screen_y: s.y,
                });
                world = snapped;
            }
        }

        // 2. Grid snap if no OSNAP hit
        if self.active_snap.is_none() && self.aids.snap && self.aids.snap_spacing > 1e-6 {
            let step = self.aids.snap_spacing;
            world = Vec3::new(
                (world.x / step).round() * step,
                (world.y / step).round() * step,
                world.z,
            );
            let s = self.active_doc().viewport.world_to_screen(world);
            self.active_snap = Some(ActiveSnapHit {
                kind: "Grid",
                world,
                screen_x: s.x,
                screen_y: s.y,
            });
        }

        // 3. Ortho or Polar constraint relative to last tool point
        if let Some(&anchor) = self.tool_points.last() {
            let delta = world - anchor;
            if self.aids.ortho {
                if delta.x.abs() >= delta.y.abs() {
                    world.y = anchor.y;
                } else {
                    world.x = anchor.x;
                }
            } else if self.aids.polar && self.aids.polar_angle_deg > 1.0 {
                let len = (delta.x * delta.x + delta.y * delta.y).sqrt();
                if len > 1e-6 {
                    let step = self.aids.polar_angle_deg.to_radians();
                    let ang = delta.y.atan2(delta.x);
                    let snapped_ang = (ang / step).round() * step;
                    if (ang - snapped_ang).abs() < 6.0_f64.to_radians() {
                        world = Vec3::new(
                            anchor.x + len * snapped_ang.cos(),
                            anchor.y + len * snapped_ang.sin(),
                            anchor.z,
                        );
                    }
                }
            }
        }

        world
    }

    // -------------------------------------------------------------------------
    // Pointer & Keyboard Interaction
    // -------------------------------------------------------------------------

    pub fn pointer_move(&mut self, screen_x: f64, screen_y: f64) {
        self.cursor_screen = Some((screen_x, screen_y));

        // Active pan drag
        if let Some((ax, ay, orig_center)) = self.pan_anchor {
            let z = self.active_doc().viewport.zoom.max(1e-6);
            self.active_doc_mut().viewport.center = Vec3::new(
                orig_center.x - (screen_x - ax) / z,
                orig_center.y + (screen_y - ay) / z,
                orig_center.z,
            );
            self.cursor_world = self
                .active_doc()
                .viewport
                .screen_to_world(Vec3::xy(screen_x, screen_y));
            return;
        }

        // Active marquee box drag
        if let Some(ref mut m) = self.marquee {
            m.end_x = screen_x;
            m.end_y = screen_y;
            m.crossing = m.end_x < m.start_x;
            self.cursor_world = self
                .active_doc()
                .viewport
                .screen_to_world(Vec3::xy(screen_x, screen_y));
            return;
        }

        let world = self.resolve_world_point(screen_x, screen_y);
        self.cursor_world = world;
    }

    pub fn pointer_down(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: CadMouseButton,
        shift: bool,
    ) {
        self.cursor_screen = Some((screen_x, screen_y));

        // Middle button or Pan tool -> begin panning
        if button == CadMouseButton::Middle
            || (button == CadMouseButton::Left && self.active_tool == ActiveTool::Pan)
        {
            let c = self.active_doc().viewport.center;
            self.pan_anchor = Some((screen_x, screen_y, c));
            return;
        }

        // Right-click -> finish multi-point tool (Polyline/Line/Area) or cancel
        if button == CadMouseButton::Right {
            self.finish_or_cancel_tool();
            return;
        }

        if button != CadMouseButton::Left {
            return;
        }

        if self.active_tool == ActiveTool::ZoomWindow {
            self.marquee = Some(MarqueeRect {
                start_x: screen_x,
                start_y: screen_y,
                end_x: screen_x,
                end_y: screen_y,
                crossing: false,
            });
            return;
        }

        if self.active_tool == ActiveTool::Select {
            // Check grip hit first on currently selected entities
            if let Some((oid, grip_idx, grip_world)) = self.hit_test_grip(screen_x, screen_y, 8.0) {
                self.dragging_grip = Some((oid, grip_idx, grip_world));
                return;
            }
            // Hit-test entities at click point
            let hits = self.hit_test_entities(screen_x, screen_y, 8.0);
            if !hits.is_empty() {
                self.selection_cycle_candidates = hits.clone();
                self.selection_cycle_index = 0;
                let chosen = hits[0].clone();
                let sel = &mut self.active_doc_mut().studio.selection;
                if shift {
                    if let Some(pos) = sel.iter().position(|id| id == &chosen) {
                        sel.remove(pos);
                    } else {
                        sel.push(chosen);
                    }
                } else {
                    *sel = vec![chosen];
                }
            } else {
                // Start marquee box selection
                if !shift {
                    self.active_doc_mut().studio.selection.clear();
                }
                self.marquee = Some(MarqueeRect {
                    start_x: screen_x,
                    start_y: screen_y,
                    end_x: screen_x,
                    end_y: screen_y,
                    crossing: false,
                });
            }
            return;
        }

        // Active drafting/modify tool -> submit snapped world point
        let world = self.resolve_world_point(screen_x, screen_y);
        self.cursor_world = world;
        self.submit_tool_point(world);
    }

    pub fn pointer_up(&mut self, screen_x: f64, screen_y: f64, button: CadMouseButton) {
        if self.pan_anchor.is_some()
            && (button == CadMouseButton::Middle || self.active_tool == ActiveTool::Pan)
        {
            self.pan_anchor = None;
            return;
        }

        if let Some((oid, grip_idx, _orig)) = self.dragging_grip.take() {
            let new_world = self.resolve_world_point(screen_x, screen_y);
            self.apply_grip_move(&oid, grip_idx, new_world);
            return;
        }

        if let Some(m) = self.marquee.take() {
            let dx = (m.end_x - m.start_x).abs();
            let dy = (m.end_y - m.start_y).abs();
            if dx > 4.0 && dy > 4.0 {
                let p0 = self
                    .active_doc()
                    .viewport
                    .screen_to_world(Vec3::xy(m.start_x, m.start_y));
                let p1 = self
                    .active_doc()
                    .viewport
                    .screen_to_world(Vec3::xy(m.end_x, m.end_y));
                let box_bounds = Bounds2 {
                    min_x: p0.x.min(p1.x),
                    min_y: p0.y.min(p1.y),
                    max_x: p0.x.max(p1.x),
                    max_y: p0.y.max(p1.y),
                };
                if self.active_tool == ActiveTool::ZoomWindow {
                    fit_viewport_to_bounds(&mut self.active_doc_mut().viewport, box_bounds, 0.04);
                    self.active_tool = ActiveTool::Select;
                    self.log_info("Zoomed to window.");
                } else {
                    let scene = self.active_doc_mut().render_scene();
                    let mut selected = Vec::new();
                    for item in &scene.items {
                        if item.bounds.is_empty() {
                            continue;
                        }
                        let matched = if m.crossing {
                            bounds_intersects(item.bounds, box_bounds)
                        } else {
                            bounds_contains(box_bounds, item.bounds)
                        };
                        if matched && !selected.contains(&item.entity) {
                            selected.push(item.entity.clone());
                        }
                    }
                    let count = selected.len();
                    self.active_doc_mut().studio.selection = selected;
                    if count > 0 {
                        self.log_info(format!(
                            "Selected {count} object(s) ({}).",
                            if m.crossing { "crossing" } else { "window" }
                        ));
                    }
                }
            }
        }
    }

    pub fn pointer_wheel(&mut self, screen_x: f64, screen_y: f64, delta_y: f64) {
        let factor = if delta_y > 0.0 { 1.18 } else { 1.0 / 1.18 };
        self.zoom_at_screen(screen_x, screen_y, factor);
    }

    pub fn cycle_selection(&mut self) {
        if self.selection_cycle_candidates.len() > 1 {
            self.selection_cycle_index =
                (self.selection_cycle_index + 1) % self.selection_cycle_candidates.len();
            let id = self.selection_cycle_candidates[self.selection_cycle_index].clone();
            self.active_doc_mut().studio.selection = vec![id.clone()];
            self.log_info(format!(
                "Selection cycle [{}/{}]: {}",
                self.selection_cycle_index + 1,
                self.selection_cycle_candidates.len(),
                id.as_str()
            ));
        }
    }

    pub fn handle_key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        match (key, ctrl, shift) {
            ("Escape", false, false) => {
                self.cancel_tool();
                self.log_info("*Cancel*");
                true
            }
            ("Return" | "Enter", false, false) => {
                if self.active_tool != ActiveTool::Select {
                    self.finish_or_cancel_tool();
                } else if !self.last_command.is_empty() {
                    let cmd = self.last_command.clone();
                    self.execute_command_line(&cmd);
                }
                true
            }
            ("Delete" | "BackSpace", false, false) => {
                self.delete_selection();
                true
            }
            ("z" | "Z", true, false) => {
                self.undo();
                true
            }
            ("y" | "Y", true, false) | ("z" | "Z", true, true) => {
                self.redo();
                true
            }
            ("n" | "N", true, false) => {
                self.new_blank_document();
                true
            }
            ("0" | "D0", true, false) => {
                self.toggle_clean_screen();
                true
            }
            ("1" | "D1", true, false) => {
                self.open_palette(PaletteId::Properties);
                true
            }
            ("9" | "D9", true, false) => {
                self.command_line_visible = !self.command_line_visible;
                true
            }
            ("h" | "H", true, true) => {
                self.palette_open = !self.palette_open;
                true
            }
            ("F2", false, false) => {
                self.command_history_open = !self.command_history_open;
                true
            }
            ("F3", false, false) => {
                self.aids.osnap = !self.aids.osnap;
                self.log_info(format!("OSNAP {}", if self.aids.osnap { "ON" } else { "OFF" }));
                true
            }
            ("F7", false, false) => {
                self.aids.grid = !self.aids.grid;
                self.log_info(format!("GRID {}", if self.aids.grid { "ON" } else { "OFF" }));
                true
            }
            ("F8", false, false) => {
                self.aids.ortho = !self.aids.ortho;
                self.log_info(format!("ORTHO {}", if self.aids.ortho { "ON" } else { "OFF" }));
                true
            }
            ("F10", false, false) => {
                self.aids.polar = !self.aids.polar;
                self.log_info(format!("POLAR {}", if self.aids.polar { "ON" } else { "OFF" }));
                true
            }
            ("Space", false, true) => {
                self.cycle_selection();
                true
            }
            _ => false,
        }
    }

    // -------------------------------------------------------------------------
    // Entity Creation, Modification, Grips, Undo/Redo
    // -------------------------------------------------------------------------

    pub fn undo(&mut self) -> bool {
        let tab = self.active_doc_mut();
        let Some(prev) = tab.undo_stack.pop() else {
            self.log_info("Nothing to undo.");
            return false;
        };
        let cur = tab.studio.current_snapshot();
        if let Ok(patch) = ShadowGraphPatch::between(&cur, &prev) {
            if tab.studio.session.apply_patch(&patch).is_ok() {
                tab.redo_stack.push(cur);
                tab.invalidate_scene();
                tab.dirty = true;
                self.log_info("Undo.");
                return true;
            }
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        let tab = self.active_doc_mut();
        let Some(next) = tab.redo_stack.pop() else {
            self.log_info("Nothing to redo.");
            return false;
        };
        let cur = tab.studio.current_snapshot();
        if let Ok(patch) = ShadowGraphPatch::between(&cur, &next) {
            if tab.studio.session.apply_patch(&patch).is_ok() {
                tab.undo_stack.push(cur);
                tab.invalidate_scene();
                tab.dirty = true;
                self.log_info("Redo.");
                return true;
            }
        }
        false
    }

    pub fn delete_selection(&mut self) -> usize {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            return 0;
        }
        let count = ids.len();
        if self.active_doc_mut().commit_patch_ops(Vec::new(), ids) {
            self.active_doc_mut().studio.selection.clear();
            self.log_info(format!("Erased {count} object(s)."));
            count
        } else {
            0
        }
    }

    pub fn finish_or_cancel_tool(&mut self) {
        match self.active_tool {
            ActiveTool::Polyline if self.tool_points.len() >= 2 => {
                let pts = std::mem::take(&mut self.tool_points);
                self.commit_polyline(&pts, false);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::MeasureArea if self.tool_points.len() >= 3 => {
                let pts = std::mem::take(&mut self.tool_points);
                let (area, perim) = polygon_area_and_perimeter(&pts);
                self.log_info(format!("AREA = {area:.4}, Perimeter = {perim:.4}"));
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::Line => {
                self.tool_points.clear();
                self.active_tool = ActiveTool::Select;
            }
            _ => {
                self.tool_points.clear();
                self.active_tool = ActiveTool::Select;
            }
        }
    }

    fn submit_tool_point(&mut self, pt: Vec3) {
        match self.active_tool {
            ActiveTool::Line => {
                if let Some(&prev) = self.tool_points.last() {
                    self.commit_line(prev, pt);
                }
                self.tool_points.push(pt);
            }
            ActiveTool::Polyline => {
                self.tool_points.push(pt);
            }
            ActiveTool::Rectangle => {
                if let Some(&p0) = self.tool_points.first() {
                    let corners = vec![
                        p0,
                        Vec3::new(pt.x, p0.y, p0.z),
                        pt,
                        Vec3::new(p0.x, pt.y, p0.z),
                    ];
                    self.commit_polyline(&corners, true);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Circle => {
                if let Some(&center) = self.tool_points.first() {
                    let radius = (pt - center).length().max(0.1);
                    self.commit_circle(center, radius);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Arc => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (p1, p2, p3) = (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    self.commit_arc_three_point(p1, p2, p3);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::Ellipse => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (center, maj_pt, min_pt) =
                        (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    let maj = (maj_pt - center).length().max(0.5);
                    let min = (min_pt - center).length().clamp(0.1, maj);
                    let rot = (maj_pt.y - center.y)
                        .atan2(maj_pt.x - center.x)
                        .to_degrees();
                    self.commit_ellipse(center, maj * 2.0, min * 2.0, rot);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::Text => {
                let text = self.pending_text.clone();
                self.commit_text(pt, &text, 4.0, false);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::MText => {
                let text = self.pending_text.clone();
                self.commit_text(pt, &text, 4.0, true);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::DimLinear | ActiveTool::DimAligned => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (p1, p2, loc) = (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    let dist = (p2 - p1).length();
                    self.commit_dimension_visual(p1, p2, loc, &format!("{dist:.2}"));
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::DimRadial | ActiveTool::DimDiametric => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 2 {
                    let (p1, p2) = (self.tool_points[0], self.tool_points[1]);
                    let dist = (p2 - p1).length();
                    let label = if self.active_tool == ActiveTool::DimRadial {
                        format!("R{dist:.2}")
                    } else {
                        format!("Ø{dist:.2}")
                    };
                    self.commit_dimension_visual(p1, p2, (p1 + p2) * 0.5, &label);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::Hatch => {
                let layer = self.active_doc().current_layer.clone();
                let id = self
                    .active_doc_mut()
                    .studio
                    .cad_create_hatch(&layer, "ANSI31", 1.0, 45.0);
                self.active_doc_mut().invalidate_scene();
                self.active_doc_mut().dirty = true;
                self.log_info(format!("Created ANSI31 hatch ({id:?})."));
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::InsertBlock => {
                let name = self
                    .pending_block_name
                    .clone()
                    .or_else(|| self.active_doc().studio.blocks().into_iter().next())
                    .unwrap_or_else(|| "Block1".to_string());
                self.insert_block_at(&name, pt, 1.0, 0.0);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::InsertSymbol => {
                let sym = self
                    .pending_symbol_id
                    .clone()
                    .unwrap_or_else(|| "pid.valve.gate".to_string());
                self.insert_symbol_at(&sym, pt);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::Move => {
                if let Some(&base) = self.tool_points.first() {
                    self.transform_selection(pt - base, 0.0, 1.0, false);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Copy => {
                if let Some(&base) = self.tool_points.first() {
                    self.transform_selection(pt - base, 0.0, 1.0, true);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Rotate => {
                if let Some(&base) = self.tool_points.first() {
                    let deg = (pt.y - base.y).atan2(pt.x - base.x).to_degrees();
                    self.rotate_or_scale_selection(base, deg, 1.0);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Scale => {
                if let Some(&base) = self.tool_points.first() {
                    let factor = ((pt - base).length() / 20.0).clamp(0.1, 20.0);
                    self.rotate_or_scale_selection(base, 0.0, factor);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Mirror => {
                if let Some(&p1) = self.tool_points.first() {
                    self.mirror_selection(p1, pt);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Offset => {
                let dist = self
                    .tool_points
                    .first()
                    .map(|&p0| (pt - p0).length())
                    .unwrap_or(5.0)
                    .max(0.5);
                self.offset_selection(dist);
                self.tool_points.clear();
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::MeasureDistance => {
                if let Some(&p0) = self.tool_points.first() {
                    let d = pt - p0;
                    let dist = d.length();
                    let ang = d.y.atan2(d.x).to_degrees();
                    self.log_info(format!(
                        "DIST = {dist:.4}, Angle = {ang:.2}°, dX = {:.4}, dY = {:.4}",
                        d.x, d.y
                    ));
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::MeasureArea => {
                self.tool_points.push(pt);
            }
            ActiveTool::Select | ActiveTool::Pan | ActiveTool::ZoomWindow => {}
        }
    }

    fn next_entity_id(&self) -> ObjectId {
        let snap = self.active_doc().studio.current_snapshot();
        let mut n = snap.objects.len() + 1;
        loop {
            let candidate = ObjectId::new(format!("E:Studio:{n}"));
            if !snap.objects.contains_key(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn base_entity_props(&self) -> BTreeMap<String, ShadowValue> {
        let mut props = BTreeMap::new();
        props.insert(
            "Layer".into(),
            ShadowValue::from_string(self.active_doc().current_layer.clone()),
        );
        props.insert("IsVisible".into(), ShadowValue::from_bool(true));
        let argb = aci_to_argb(self.active_doc().current_color_index);
        props.insert("ColorArgb".into(), ShadowValue::from_f64(argb as f64));
        props.insert("Normal".into(), ShadowValue::from_vec3(Vec3::UNIT_Z, false));
        props
    }

    fn commit_entity(&mut self, _label: &str, type_name: &str, props: BTreeMap<String, ShadowValue>) -> ObjectId {
        let id = self.next_entity_id();
        let mut obj = ShadowObject::new(id.clone(), type_name);
        obj.kind = ShadowObjectKind::ENTITY;
        obj.properties = props;
        self.active_doc_mut().commit_patch_ops(vec![obj], Vec::new());
        id
    }

    pub fn commit_line(&mut self, start: Vec3, end: Vec3) -> ObjectId {
        let mut props = self.base_entity_props();
        props.insert("StartPoint".into(), ShadowValue::from_vec3(start, false));
        props.insert("EndPoint".into(), ShadowValue::from_vec3(end, false));
        let id = self.commit_entity("Draw Line", "netDxf.Entities.Line", props);
        self.log_info(format!(
            "Created Line ({:.2},{:.2}) -> ({:.2},{:.2})",
            start.x, start.y, end.x, end.y
        ));
        id
    }

    pub fn commit_circle(&mut self, center: Vec3, radius: f64) -> ObjectId {
        let mut props = self.base_entity_props();
        props.insert("Center".into(), ShadowValue::from_vec3(center, false));
        props.insert("Radius".into(), ShadowValue::from_f64(radius));
        let id = self.commit_entity("Draw Circle", "netDxf.Entities.Circle", props);
        self.log_info(format!(
            "Created Circle center=({:.2},{:.2}) r={radius:.2}",
            center.x, center.y
        ));
        id
    }

    pub fn commit_arc_three_point(&mut self, p1: Vec3, p2: Vec3, p3: Vec3) -> ObjectId {
        let (center, radius) = circumcircle_2d(p1, p2, p3).unwrap_or(((p1 + p3) * 0.5, (p3 - p1).length() * 0.5));
        let a1 = (p1.y - center.y).atan2(p1.x - center.x).to_degrees().rem_euclid(360.0);
        let a3 = (p3.y - center.y).atan2(p3.x - center.x).to_degrees().rem_euclid(360.0);
        let mut props = self.base_entity_props();
        props.insert("Center".into(), ShadowValue::from_vec3(center, false));
        props.insert("Radius".into(), ShadowValue::from_f64(radius.max(0.1)));
        props.insert("StartAngle".into(), ShadowValue::from_f64(a1));
        props.insert("EndAngle".into(), ShadowValue::from_f64(a3));
        let id = self.commit_entity("Draw Arc", "netDxf.Entities.Arc", props);
        self.log_info(format!("Created Arc r={radius:.2} ({a1:.1}°..{a3:.1}°)"));
        id
    }

    pub fn commit_ellipse(&mut self, center: Vec3, major_axis: f64, minor_axis: f64, rotation: f64) -> ObjectId {
        let mut props = self.base_entity_props();
        props.insert("Center".into(), ShadowValue::from_vec3(center, false));
        props.insert("MajorAxis".into(), ShadowValue::from_f64(major_axis));
        props.insert("MinorAxis".into(), ShadowValue::from_f64(minor_axis));
        props.insert("Rotation".into(), ShadowValue::from_f64(rotation));
        props.insert("StartAngle".into(), ShadowValue::from_f64(0.0));
        props.insert("EndAngle".into(), ShadowValue::from_f64(360.0));
        let id = self.commit_entity("Draw Ellipse", "netDxf.Entities.Ellipse", props);
        self.log_info(format!("Created Ellipse {major_axis:.2}x{minor_axis:.2}"));
        id
    }

    pub fn commit_polyline(&mut self, points: &[Vec3], closed: bool) -> ObjectId {
        let verts: Vec<ShadowValue> = points
            .iter()
            .map(|&v| {
                let mut m = BTreeMap::new();
                m.insert("Position".into(), ShadowValue::from_vec3(Vec3::xy(v.x, v.y), true));
                m.insert("Bulge".into(), ShadowValue::from_f64(0.0));
                ShadowValue::Structure(Structure {
                    type_name: "netDxf.Entities.Polyline2DVertex".into(),
                    fields: m,
                })
            })
            .collect();
        let mut props = self.base_entity_props();
        props.insert("Vertexes".into(), ShadowValue::sequence(verts));
        props.insert("IsClosed".into(), ShadowValue::from_bool(closed));
        props.insert("Elevation".into(), ShadowValue::from_f64(0.0));
        let id = self.commit_entity("Draw Polyline", "netDxf.Entities.Polyline2D", props);
        self.log_info(format!(
            "Created {}Polyline ({} vertices).",
            if closed { "closed " } else { "" },
            points.len()
        ));
        id
    }

    pub fn commit_text(&mut self, pos: Vec3, value: &str, height: f64, multiline: bool) -> ObjectId {
        let mut props = self.base_entity_props();
        props.insert("Value".into(), ShadowValue::from_string(value));
        props.insert("Position".into(), ShadowValue::from_vec3(pos, false));
        props.insert("Height".into(), ShadowValue::from_f64(height));
        props.insert("Rotation".into(), ShadowValue::from_f64(0.0));
        let ty = if multiline {
            "netDxf.Entities.MText"
        } else {
            "netDxf.Entities.Text"
        };
        let id = self.commit_entity("Place Text", ty, props);
        self.log_info(format!("Placed text '{value}' at ({:.2},{:.2}).", pos.x, pos.y));
        id
    }

    fn commit_dimension_visual(&mut self, p1: Vec3, p2: Vec3, loc: Vec3, label: &str) {
        let dir = (p2 - p1).normalized();
        let perp = Vec3::new(-dir.y, dir.x, 0.0);
        let offset = Vec3::dot(loc - p1, perp);
        let d1 = p1 + perp * offset;
        let d2 = p2 + perp * offset;
        self.commit_line(p1, d1);
        self.commit_line(p2, d2);
        self.commit_line(d1, d2);
        self.commit_text((d1 + d2) * 0.5 + perp * 2.0, label, 3.0, false);
        self.log_info(format!("Created dimension '{label}'."));
    }

    fn transform_selection(&mut self, delta: Vec3, _rotation_deg: f64, _scale: f64, copy: bool) {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first.");
            return;
        }
        if !copy {
            let snap = self.active_doc().studio.current_snapshot();
            let mut upserts = Vec::new();
            for id in &ids {
                if let Some(orig) = snap.objects.get(id) {
                    let mut moved_obj = (**orig).clone();
                    translate_object_properties(&mut moved_obj.properties, delta);
                    upserts.push(moved_obj);
                }
            }
            let moved = upserts.len();
            if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
                self.log_info(format!(
                    "Moved {moved} object(s) by ({:.2}, {:.2}).",
                    delta.x, delta.y
                ));
            }
        } else {
            let snap = self.active_doc().studio.current_snapshot();
            let mut upserts = Vec::new();
            for (offset_i, id) in ids.iter().enumerate() {
                if let Some(orig) = snap.objects.get(id) {
                    let mut cloned = (**orig).clone();
                    cloned.id = ObjectId::new(format!(
                        "E:Copy:{}_{}",
                        snap.objects.len() + offset_i + 1,
                        id.as_str()
                    ));
                    translate_object_properties(&mut cloned.properties, delta);
                    upserts.push(cloned);
                }
            }
            let created = upserts.len();
            if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
                self.log_info(format!("Copied {created} object(s)."));
            }
        }
    }

    fn rotate_or_scale_selection(&mut self, pivot: Vec3, angle_deg: f64, scale: f64) {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first.");
            return;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let rad = angle_deg.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let mut upserts = Vec::new();
        for id in &ids {
            if let Some(orig) = snap.objects.get(id) {
                let mut updated = (**orig).clone();
                affine_transform_object_properties(
                    &mut updated.properties,
                    pivot,
                    cos_a,
                    sin_a,
                    scale,
                );
                upserts.push(updated);
            }
        }
        if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!(
                "Transformed {} object(s) (rot={angle_deg:.1}°, scale={scale:.2}).",
                ids.len()
            ));
        }
    }

    fn mirror_selection(&mut self, p1: Vec3, p2: Vec3) {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first.");
            return;
        }
        let dir = (p2 - p1).normalized();
        if dir.length() < 1e-6 {
            return;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if let Some(orig) = snap.objects.get(id) {
                let mut mirrored = (**orig).clone();
                mirrored.id = ObjectId::new(format!(
                    "E:Mirror:{}_{}",
                    snap.objects.len() + i + 1,
                    id.as_str()
                ));
                mirror_object_properties(&mut mirrored.properties, p1, dir);
                upserts.push(mirrored);
            }
        }
        if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Mirrored {} object(s).", ids.len()));
        }
    }

    fn offset_selection(&mut self, distance: f64) {
        let ids = self.active_doc().studio.selection.clone();
        if ids.is_empty() {
            self.log_error("Select entities first.");
            return;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let mut upserts = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if let Some(orig) = snap.objects.get(id) {
                let mut off = (**orig).clone();
                off.id = ObjectId::new(format!(
                    "E:Offset:{}_{}",
                    snap.objects.len() + i + 1,
                    id.as_str()
                ));
                if orig.short_type() == "Circle" {
                    let r = snap.read(id.clone()).field("Radius").number(1.0);
                    off.properties
                        .insert("Radius".into(), ShadowValue::from_f64((r + distance).max(0.1)));
                } else {
                    translate_object_properties(&mut off.properties, Vec3::new(0.0, distance, 0.0));
                }
                upserts.push(off);
            }
        }
        if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Offset {} object(s) by {distance:.2}.", ids.len()));
        }
    }

    fn apply_grip_move(&mut self, oid: &ObjectId, grip_idx: usize, new_pos: Vec3) {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(orig) = snap.objects.get(oid) else {
            return;
        };
        let mut updated = (**orig).clone();
        match orig.short_type() {
            "Line" => {
                let key = if grip_idx == 0 { "StartPoint" } else { "EndPoint" };
                updated
                    .properties
                    .insert(key.into(), ShadowValue::from_vec3(new_pos, false));
            }
            "Circle" | "Arc" | "Ellipse" => {
                if grip_idx == 0 {
                    updated
                        .properties
                        .insert("Center".into(), ShadowValue::from_vec3(new_pos, false));
                } else {
                    let ctr = read_vec3(&updated.properties, "Center").unwrap_or(Vec3::ZERO);
                    updated.properties.insert(
                        "Radius".into(),
                        ShadowValue::from_f64((new_pos - ctr).length().max(0.1)),
                    );
                }
            }
            "Text" | "MText" | "Insert" | "Point" => {
                updated
                    .properties
                    .insert("Position".into(), ShadowValue::from_vec3(new_pos, false));
            }
            _ => return,
        }
        if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
            self.log_info(format!(
                "Grip edited {} -> ({:.2}, {:.2}).",
                oid.as_str(),
                new_pos.x,
                new_pos.y
            ));
        }
    }

    // -------------------------------------------------------------------------
    // AutoCAD Command Line Execution
    // -------------------------------------------------------------------------

    pub fn execute_command_line(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            if self.active_tool != ActiveTool::Select {
                self.finish_or_cancel_tool();
            } else if !self.last_command.is_empty() {
                let cmd = self.last_command.clone();
                self.execute_command_line(&cmd);
            }
            return;
        }

        self.log_command(format!("> {trimmed}"));

        // If a multi-point tool is active, try coordinate/scalar input or sub-options first
        if self.active_tool != ActiveTool::Select {
            if (trimmed.eq_ignore_ascii_case("C") || trimmed.eq_ignore_ascii_case("CLOSE"))
                && self.active_tool == ActiveTool::Polyline
                && self.tool_points.len() >= 3
            {
                let pts = std::mem::take(&mut self.tool_points);
                self.commit_polyline(&pts, true);
                self.active_tool = ActiveTool::Select;
                return;
            }
            if let Some(parsed) =
                StudioCommandCatalog::parse_coordinate(trimmed, self.tool_points.last().copied())
            {
                match parsed {
                    ParsedCoordInput::Point(pt) => {
                        self.submit_tool_point(pt);
                        return;
                    }
                    ParsedCoordInput::Scalar(val) => {
                        if self.active_tool == ActiveTool::Circle && !self.tool_points.is_empty() {
                            let ctr = self.tool_points[0];
                            self.commit_circle(ctr, val.max(0.1));
                            self.tool_points.clear();
                            self.active_tool = ActiveTool::Select;
                            return;
                        }
                        if self.active_tool == ActiveTool::Offset {
                            self.offset_selection(val);
                            self.active_tool = ActiveTool::Select;
                            return;
                        }
                        if self.active_tool == ActiveTool::Rotate && !self.tool_points.is_empty() {
                            let base = self.tool_points[0];
                            self.rotate_or_scale_selection(base, val, 1.0);
                            self.tool_points.clear();
                            self.active_tool = ActiveTool::Select;
                            return;
                        }
                        if self.active_tool == ActiveTool::Scale && !self.tool_points.is_empty() {
                            let base = self.tool_points[0];
                            self.rotate_or_scale_selection(base, 0.0, val.max(0.01));
                            self.tool_points.clear();
                            self.active_tool = ActiveTool::Select;
                            return;
                        }
                    }
                }
            }
        }

        // Split into command token + optional rest argument
        let mut split = trimmed.splitn(2, char::is_whitespace);
        let token = split.next().unwrap_or("");
        let rest = split.next().map(str::trim).unwrap_or("");

        if let Some(entry) = StudioCommandCatalog::resolve(token) {
            self.dispatch_catalog_target(entry.target, rest);
        } else {
            self.log_error(format!(
                "Unknown command '{token}'. Type HELP or press Ctrl+K to search commands."
            ));
        }
    }

    pub fn dispatch_catalog_target(&mut self, target: &str, arg: &str) {
        match target {
            "NEW" => self.new_blank_document(),
            "DEMO" => {
                let sample = if arg.is_empty() { "pid" } else { arg };
                self.open_sample_tab(sample);
            }
            "CLOSE" => self.close_document(self.active_doc_index),
            "CLOSEALLOTHER" => self.close_other_documents(),
            "CLOSEALL" => {
                self.documents.clear();
                self.new_blank_document();
            }
            "UNDO" => {
                self.undo();
            }
            "REDO" => {
                self.redo();
            }
            "ZOOMEXTENTS" => self.zoom_extents(),
            "ZOOMIN" => self.zoom_by(1.25),
            "ZOOMOUT" => self.zoom_by(0.8),
            "ZOOMWINDOW" => self.set_tool(ActiveTool::ZoomWindow),
            "PAN" => self.set_tool(ActiveTool::Pan),
            "REGEN" => {
                self.active_doc_mut().invalidate_scene();
                let _ = self.active_doc_mut().render_scene();
                self.log_info("Regenerated drawing.");
            }
            "SELECT" => self.cancel_tool(),
            "LINE" => self.set_tool(ActiveTool::Line),
            "PLINE" => self.set_tool(ActiveTool::Polyline),
            "RECTANG" => self.set_tool(ActiveTool::Rectangle),
            "CIRCLE" => self.set_tool(ActiveTool::Circle),
            "ARC" => self.set_tool(ActiveTool::Arc),
            "ELLIPSE" => self.set_tool(ActiveTool::Ellipse),
            "HATCH" => self.set_tool(ActiveTool::Hatch),
            "TEXT" => {
                if !arg.is_empty() {
                    self.pending_text = arg.to_string();
                }
                self.set_tool(ActiveTool::Text);
            }
            "MTEXT" => {
                if !arg.is_empty() {
                    self.pending_text = arg.to_string();
                }
                self.set_tool(ActiveTool::MText);
            }
            "DIMLINEAR" => self.set_tool(ActiveTool::DimLinear),
            "DIMALIGNED" => self.set_tool(ActiveTool::DimAligned),
            "DIMRADIUS" => self.set_tool(ActiveTool::DimRadial),
            "DIMDIAMETER" => self.set_tool(ActiveTool::DimDiametric),
            "MOVE" => self.set_tool(ActiveTool::Move),
            "COPY" => self.set_tool(ActiveTool::Copy),
            "ROTATE" => self.set_tool(ActiveTool::Rotate),
            "SCALE" => self.set_tool(ActiveTool::Scale),
            "MIRROR" => self.set_tool(ActiveTool::Mirror),
            "OFFSET" => self.set_tool(ActiveTool::Offset),
            "ERASE" => {
                self.delete_selection();
            }
            "DIST" => self.set_tool(ActiveTool::MeasureDistance),
            "AREA" => self.set_tool(ActiveTool::MeasureArea),
            "LAYER" => self.open_palette(PaletteId::Layers),
            "LAYISO" => self.isolate_selected_layers(),
            "LAYUNISO" => self.unisolate_layers(),
            "LAYERSTATE" => {
                let name = if arg.is_empty() { "State1" } else { arg };
                self.capture_layer_state(name);
            }
            "BLOCKS" => self.open_palette(PaletteId::Blocks),
            "BLOCK" => {
                let name = if arg.is_empty() { "CustomBlock" } else { arg };
                self.create_block_from_selection(name);
            }
            "INSERT" => {
                if !arg.is_empty() {
                    self.pending_block_name = Some(arg.to_string());
                }
                self.set_tool(ActiveTool::InsertBlock);
            }
            "BEDIT" => {
                let name = if !arg.is_empty() {
                    arg.to_string()
                } else {
                    self.active_doc()
                        .studio
                        .blocks()
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| "Block1".to_string())
                };
                self.active_doc_mut()
                    .studio
                    .cad_begin_block(&CadBlockBeginRequest {
                        name: name.clone(),
                        ..Default::default()
                    });
                self.log_info(format!("Opened Block Editor for '{name}'."));
            }
            "BSAVE" => {
                let closed = self
                    .active_doc_mut()
                    .studio
                    .cad_finish_block(&CadBlockFinishRequest {
                        discard: false,
                        ..Default::default()
                    });
                self.log_info(format!("Saved block editor ({closed:?})."));
            }
            "BCLOSE" => {
                let closed = self
                    .active_doc_mut()
                    .studio
                    .cad_finish_block(&CadBlockFinishRequest {
                        discard: true,
                        ..Default::default()
                    });
                self.log_info(format!("Closed block editor ({closed:?})."));
            }
            "ATTSYNC" => {
                let name = if arg.is_empty() { "*" } else { arg };
                let _ = self.active_doc().studio.cad_synchronize_attributes(name);
                self.log_info(format!("Synchronized attributes for '{name}'."));
            }
            "PROPERTIES" => self.open_palette(PaletteId::Properties),
            "EXPLORER" => self.open_palette(PaletteId::Explorer),
            "GRAPH" => self.open_palette(PaletteId::Graph),
            "GRAPHOVERLAY" => {
                self.aids.graph_overlay = !self.aids.graph_overlay;
                self.log_info(format!(
                    "Topology overlay {}.",
                    if self.aids.graph_overlay { "ON" } else { "OFF" }
                ));
            }
            "AUDIT" => {
                self.run_health_audit();
                self.open_palette(PaletteId::Health);
            }
            "PURGE" => {
                let removed = self.purge_unused();
                self.log_info(format!("Purged {removed} unused item(s)."));
            }
            "SYMBOLS" => self.open_palette(PaletteId::Symbols),
            "MODULES" => self.open_palette(PaletteId::Modules),
            "AGENTS" => self.open_palette(PaletteId::Agents),
            "WORKSPACE" => self.open_palette(PaletteId::Workspaces),
            "PALETTES" => self.palette_open = !self.palette_open,
            "DOCK" => self.toggle_palette_dock(),
            "CLEANSCREEN" => self.toggle_clean_screen(),
            "RIBBON" => self.ribbon_mode = self.ribbon_mode.cycle(),
            "COMMANDLINE" => self.command_line_visible = !self.command_line_visible,
            "TEXTSCR" => self.command_history_open = !self.command_history_open,
            "RESETUI" => self.reset_ui(),
            "OPTIONS" => {
                self.aids.osnap = !self.aids.osnap;
                self.log_info(format!("OSNAP={}", self.aids.osnap));
            }
            "HELP" => {
                self.log_info("Commands: LINE (L), PLINE (PL), RECTANG (REC), CIRCLE (C), ARC (A), ELLIPSE (EL), TEXT (T), MTEXT (MT), DIMLINEAR (DLI), HATCH (H), MOVE (M), COPY (CO), ROTATE (RO), SCALE (SC), MIRROR (MI), OFFSET (O), ERASE (E), DIST (DI), AREA (AA), UNDO (U), REDO, ZOOMEXTENTS (ZE), LAYER (LA), BLOCK (B), INSERT (I), AUDIT, GRAPH, AGENTS.");
            }
            other => {
                self.log_info(format!("Action '{other}' triggered."));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Hit Testing & Viewport Frame Data
    // -------------------------------------------------------------------------

    fn hit_test_grip(&self, sx: f64, sy: f64, pixel_tol: f64) -> Option<(ObjectId, usize, Vec3)> {
        let tab = self.active_doc();
        for id in &tab.studio.selection {
            for (idx, g) in tab.studio.cad_grips(id).into_iter().enumerate() {
                let p = tab.viewport.world_to_screen(g);
                if (p.x - sx).hypot(p.y - sy) <= pixel_tol {
                    return Some((id.clone(), idx, g));
                }
            }
        }
        None
    }

    fn hit_test_entities(&mut self, sx: f64, sy: f64, pixel_tol: f64) -> Vec<ObjectId> {
        let world = self
            .active_doc()
            .viewport
            .screen_to_world(Vec3::xy(sx, sy));
        let tol = (pixel_tol / self.active_doc().viewport.zoom.max(1e-6)).max(1e-5);
        let scene = self.active_doc_mut().render_scene();
        let mut scored: Vec<(f64, ObjectId)> = Vec::new();
        for item in &scene.items {
            if item.bounds.is_empty() {
                continue;
            }
            if world.x < item.bounds.min_x - tol
                || world.x > item.bounds.max_x + tol
                || world.y < item.bounds.min_y - tol
                || world.y > item.bounds.max_y + tol
            {
                continue;
            }
            let mut min_d = f64::INFINITY;
            for c in item.contours.iter().chain(item.strokes.iter()) {
                for win in c.points.windows(2) {
                    let d = point_to_segment_dist_2d(world, win[0], win[1]);
                    if d < min_d {
                        min_d = d;
                    }
                }
            }
            if min_d == f64::INFINITY {
                min_d = 0.0;
            }
            if min_d <= tol {
                scored.push((min_d, item.entity.clone()));
            }
        }
        scored.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::new();
        for (_, id) in scored {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Builds all scene geometry + CAD overlays needed to render one frame of the viewport.
    pub fn viewport_frame_data(&mut self, width: f64, height: f64) -> ViewportFrameData {
        self.resize_viewport(width, height);
        let scene = self.active_doc_mut().render_scene();
        let tab = self.active_doc();
        let vp = tab.viewport;
        let selection: BTreeSet<ObjectId> = tab.studio.selection.iter().cloned().collect();

        let mut grips = Vec::new();
        for id in &tab.studio.selection {
            for (idx, g) in tab.studio.cad_grips(id).into_iter().enumerate() {
                let s = vp.world_to_screen(g);
                grips.push((id.clone(), idx, s.x, s.y));
            }
        }

        // Rubber-band drafting preview
        let mut preview_segments = Vec::new();
        let mut preview_circles = Vec::new();
        if !self.tool_points.is_empty() {
            let cur_w = self.cursor_world;
            let cur_s = vp.world_to_screen(cur_w);
            match self.active_tool {
                ActiveTool::Line | ActiveTool::Polyline | ActiveTool::MeasureArea => {
                    for win in self.tool_points.windows(2) {
                        let a = vp.world_to_screen(win[0]);
                        let b = vp.world_to_screen(win[1]);
                        preview_segments.push(((a.x, a.y), (b.x, b.y)));
                    }
                    if let Some(&last) = self.tool_points.last() {
                        let a = vp.world_to_screen(last);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    }
                }
                ActiveTool::Rectangle => {
                    let p0 = self.tool_points[0];
                    let corners = [
                        p0,
                        Vec3::new(cur_w.x, p0.y, p0.z),
                        cur_w,
                        Vec3::new(p0.x, cur_w.y, p0.z),
                    ];
                    for i in 0..4 {
                        let a = vp.world_to_screen(corners[i]);
                        let b = vp.world_to_screen(corners[(i + 1) % 4]);
                        preview_segments.push(((a.x, a.y), (b.x, b.y)));
                    }
                }
                ActiveTool::Circle => {
                    let c = self.tool_points[0];
                    let cs = vp.world_to_screen(c);
                    let r_px = ((cur_w - c).length() * vp.zoom).max(1.0);
                    preview_circles.push(((cs.x, cs.y), r_px));
                    preview_segments.push(((cs.x, cs.y), (cur_s.x, cur_s.y)));
                }
                ActiveTool::Move
                | ActiveTool::Copy
                | ActiveTool::Rotate
                | ActiveTool::Scale
                | ActiveTool::Mirror
                | ActiveTool::MeasureDistance
                | ActiveTool::DimLinear
                | ActiveTool::DimAligned
                | ActiveTool::DimRadial
                | ActiveTool::DimDiametric
                | ActiveTool::Arc
                | ActiveTool::Ellipse => {
                    if let Some(&last) = self.tool_points.last() {
                        let a = vp.world_to_screen(last);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    }
                }
                _ => {}
            }
        }

        // Optional topology graph overlay connecting referencing entity centers
        let mut graph_edges = Vec::new();
        if self.aids.graph_overlay {
            let mut centers: BTreeMap<ObjectId, (f64, f64)> = BTreeMap::new();
            for item in &scene.items {
                if !item.bounds.is_empty() {
                    let s = vp.world_to_screen(item.bounds.center());
                    centers.insert(item.entity.clone(), (s.x, s.y));
                }
            }
            let snap = tab.studio.current_snapshot();
            for (oid, obj) in &snap.objects {
                let Some(&from_pt) = centers.get(oid) else {
                    continue;
                };
                for val in obj.properties.values() {
                    if let ShadowValue::Reference(r) = val {
                        if let Some(&to_pt) = centers.get(&r.id) {
                            graph_edges.push((from_pt, to_pt));
                        }
                    }
                }
            }
        }

        let dynamic_hud = if self.aids.dynamic_input && self.active_tool != ActiveTool::Select {
            if let Some(&anchor) = self.tool_points.last() {
                let d = self.cursor_world - anchor;
                let dist = d.length();
                let ang = d.y.atan2(d.x).to_degrees();
                Some(format!(
                    "{} | L={dist:.2} ∠{ang:.1}° ({:.2}, {:.2})",
                    self.active_tool.name(),
                    self.cursor_world.x,
                    self.cursor_world.y
                ))
            } else {
                Some(format!(
                    "{} ({:.2}, {:.2})",
                    self.active_tool.name(),
                    self.cursor_world.x,
                    self.cursor_world.y
                ))
            }
        } else {
            None
        };

        ViewportFrameData {
            scene,
            viewport: vp,
            background_argb: self.background_argb,
            selection,
            grips,
            active_snap: self.active_snap,
            marquee: self.marquee,
            preview_segments,
            preview_circles,
            graph_edges,
            cursor_screen: self.cursor_screen,
            cursor_world: self.cursor_world,
            dynamic_hud,
            active_layout: tab.active_layout.clone(),
            block_editor_name: tab.studio.active_block.clone(),
            aids: self.aids.clone(),
        }
    }

    pub fn run_health_audit(&mut self) -> Vec<String> {
        let layout = self.active_doc().active_layout.clone();
        let diags = self
            .active_doc_mut()
            .studio
            .cad_health(&CadHealthRequest {
                layout,
                ..Default::default()
            });
        self.last_health_diagnostics = diags.clone();
        self.log_info(format!("Health audit found {} diagnostic(s).", diags.len()));
        diags
    }

    pub fn set_entity_property_value(&mut self, id: &ObjectId, prop: &str, value: Value) -> bool {
        let cur = self.active_doc().studio.current_snapshot();
        let revision = cur.revision;
        let ok = self.active_doc_mut().studio.set_property(&PropertyRequest {
            entity: id.clone(),
            id: id.as_str().to_string(),
            revision,
            property: prop.to_string(),
            value,
        });
        if ok {
            let tab = self.active_doc_mut();
            tab.undo_stack.push(cur);
            tab.redo_stack.clear();
            tab.invalidate_scene();
            tab.dirty = true;
            self.log_info(format!("Updated {}.{prop}.", id.as_str()));
        }
        ok
    }
}

fn default_workspace_profiles() -> Vec<UiWorkspaceProfile> {
    vec![
        UiWorkspaceProfile {
            name: "Drafting & Annotation".into(),
            preset: true,
            ribbon_tab: RibbonTab::Home,
            ribbon_mode: RibbonDisplayMode::Full,
            palette_open: true,
            palette_dock: PaletteDockSide::Right,
            active_palette: PaletteId::Properties,
            command_line_visible: true,
            command_history_open: true,
            graph_overlay: false,
        },
        UiWorkspaceProfile {
            name: "Graph Analysis".into(),
            preset: true,
            ribbon_tab: RibbonTab::Analyze,
            ribbon_mode: RibbonDisplayMode::Full,
            palette_open: true,
            palette_dock: PaletteDockSide::Left,
            active_palette: PaletteId::Graph,
            command_line_visible: true,
            command_history_open: false,
            graph_overlay: true,
        },
        UiWorkspaceProfile {
            name: "Discipline Analysis".into(),
            preset: true,
            ribbon_tab: RibbonTab::Modules,
            ribbon_mode: RibbonDisplayMode::Full,
            palette_open: true,
            palette_dock: PaletteDockSide::Right,
            active_palette: PaletteId::Modules,
            command_line_visible: true,
            command_history_open: false,
            graph_overlay: false,
        },
        UiWorkspaceProfile {
            name: "Agents & Automation".into(),
            preset: true,
            ribbon_tab: RibbonTab::Agents,
            ribbon_mode: RibbonDisplayMode::Full,
            palette_open: true,
            palette_dock: PaletteDockSide::Right,
            active_palette: PaletteId::Agents,
            command_line_visible: true,
            command_history_open: true,
            graph_overlay: false,
        },
    ]
}

pub(crate) fn fit_viewport_to_bounds(viewport: &mut Viewport, bounds: Bounds2, margin_ratio: f64) {
    if bounds.is_empty() {
        viewport.center = Vec3::ZERO;
        viewport.zoom = 4.0;
        return;
    }
    viewport.center = bounds.center();
    let w = bounds.width().max(1e-3);
    let h = bounds.height().max(1e-3);
    let scale = (1.0 - margin_ratio.clamp(0.0, 0.4)).max(0.1);
    let zx = (viewport.width.max(1.0) * scale) / w;
    let zy = (viewport.height.max(1.0) * scale) / h;
    viewport.zoom = zx.min(zy).clamp(1e-4, 1e6);
}

fn bounds_intersects(a: Bounds2, b: Bounds2) -> bool {
    a.min_x <= b.max_x && a.max_x >= b.min_x && a.min_y <= b.max_y && a.max_y >= b.min_y
}

fn bounds_contains(outer: Bounds2, inner: Bounds2) -> bool {
    inner.min_x >= outer.min_x
        && inner.max_x <= outer.max_x
        && inner.min_y >= outer.min_y
        && inner.max_y <= outer.max_y
}

fn point_to_segment_dist_2d(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        return (p.x - a.x).hypot(p.y - a.y);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    let px = a.x + t * abx;
    let py = a.y + t * aby;
    (p.x - px).hypot(p.y - py)
}

fn circumcircle_2d(p1: Vec3, p2: Vec3, p3: Vec3) -> Option<(Vec3, f64)> {
    let d = 2.0 * (p1.x * (p2.y - p3.y) + p2.x * (p3.y - p1.y) + p3.x * (p1.y - p2.y));
    if d.abs() < 1e-9 {
        return None;
    }
    let p1s = p1.x * p1.x + p1.y * p1.y;
    let p2s = p2.x * p2.x + p2.y * p2.y;
    let p3s = p3.x * p3.x + p3.y * p3.y;
    let ux = (p1s * (p2.y - p3.y) + p2s * (p3.y - p1.y) + p3s * (p1.y - p2.y)) / d;
    let uy = (p1s * (p3.x - p2.x) + p2s * (p1.x - p3.x) + p3s * (p2.x - p1.x)) / d;
    let center = Vec3::new(ux, uy, p1.z);
    Some((center, (p1 - center).length()))
}

fn polygon_area_and_perimeter(pts: &[Vec3]) -> (f64, f64) {
    let mut area = 0.0;
    let mut perim = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        area += a.x * b.y - b.x * a.y;
        perim += (b - a).length();
    }
    (0.5 * area.abs(), perim)
}

pub(crate) fn aci_to_argb(index: i16) -> u32 {
    let c = netdxf::AciColor::from_cad_index(index);
    let [r, g, b] = c.to_rgb();
    0xFF00_0000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn read_vec3(props: &BTreeMap<String, ShadowValue>, key: &str) -> Option<Vec3> {
    let ShadowValue::Structure(st) = props.get(key)? else {
        return None;
    };
    let get = |k: &str| match st.fields.get(k)? {
        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
        _ => None,
    };
    Some(Vec3::new(get("X")?, get("Y")?, get("Z").unwrap_or(0.0)))
}

fn translate_object_properties(props: &mut BTreeMap<String, ShadowValue>, delta: Vec3) {
    for key in ["StartPoint", "EndPoint", "Center", "Position"] {
        if let Some(v) = read_vec3(props, key) {
            props.insert(key.into(), ShadowValue::from_vec3(v + delta, false));
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = props.get_mut("Vertexes") {
        for item in &mut seq.items {
            if let ShadowValue::Structure(st) = item {
                if let Some(v) = read_vec3(&st.fields, "Position") {
                    st.fields.insert(
                        "Position".into(),
                        ShadowValue::from_vec3(v + delta, true),
                    );
                }
            }
        }
    }
}

fn affine_transform_object_properties(
    props: &mut BTreeMap<String, ShadowValue>,
    pivot: Vec3,
    cos_a: f64,
    sin_a: f64,
    scale: f64,
) {
    let xform = |v: Vec3| -> Vec3 {
        let dx = (v.x - pivot.x) * scale;
        let dy = (v.y - pivot.y) * scale;
        Vec3::new(
            pivot.x + dx * cos_a - dy * sin_a,
            pivot.y + dx * sin_a + dy * cos_a,
            v.z,
        )
    };
    for key in ["StartPoint", "EndPoint", "Center", "Position"] {
        if let Some(v) = read_vec3(props, key) {
            props.insert(key.into(), ShadowValue::from_vec3(xform(v), false));
        }
    }
    if let Some(ShadowValue::Atom(a)) = props.get("Radius") {
        if let Ok(r) = a.text.parse::<f64>() {
            props.insert("Radius".into(), ShadowValue::from_f64((r * scale).max(0.01)));
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = props.get_mut("Vertexes") {
        for item in &mut seq.items {
            if let ShadowValue::Structure(st) = item {
                if let Some(v) = read_vec3(&st.fields, "Position") {
                    st.fields
                        .insert("Position".into(), ShadowValue::from_vec3(xform(v), true));
                }
            }
        }
    }
}

fn mirror_object_properties(props: &mut BTreeMap<String, ShadowValue>, p1: Vec3, dir: Vec3) {
    let reflect = |v: Vec3| -> Vec3 {
        let rel = v - p1;
        let proj = dir * Vec3::dot(rel, dir);
        p1 + proj * 2.0 - rel
    };
    for key in ["StartPoint", "EndPoint", "Center", "Position"] {
        if let Some(v) = read_vec3(props, key) {
            props.insert(key.into(), ShadowValue::from_vec3(reflect(v), false));
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = props.get_mut("Vertexes") {
        for item in &mut seq.items {
            if let ShadowValue::Structure(st) = item {
                if let Some(v) = read_vec3(&st.fields, "Position") {
                    st.fields
                        .insert("Position".into(), ShadowValue::from_vec3(reflect(v), true));
                }
            }
        }
    }
}
