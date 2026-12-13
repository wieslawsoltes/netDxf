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
use netdxf_shadow_rendering_progpu::ProGpuRenderBackend;
use netdxf_shadow_rendering_skia::SkiaRenderBackend;
use netdxf_shadow_studio_core::{
    CadBlockBeginRequest, CadBlockFinishRequest, CadHealthRequest, PropertyRequest, Studio,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// Top-level Ribbon tabs matching the original Shadow CAD Studio shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RibbonTab {
    #[default]
    Home,
    Insert,
    Annotate,
    Analyze,
    View,
    Manage,
    Output,
    Modules,
    Agents,
}

impl RibbonTab {
    pub const ALL: [Self; 9] = [
        Self::Home,
        Self::Insert,
        Self::Annotate,
        Self::Analyze,
        Self::View,
        Self::Manage,
        Self::Output,
        Self::Modules,
        Self::Agents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Insert => "Insert",
            Self::Annotate => "Annotate",
            Self::Analyze => "Graph",
            Self::View => "View",
            Self::Manage => "Manage",
            Self::Output => "Output",
            Self::Modules => "Modules",
            Self::Agents => "Agents",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Insert => "insert",
            Self::Annotate => "annotate",
            Self::Analyze => "graph",
            Self::View => "view",
            Self::Manage => "manage",
            Self::Output => "output",
            Self::Modules => "modules",
            Self::Agents => "agents",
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

/// Docked Studio palettes covering all 14 panels in the original Shadow CAD Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PaletteId {
    #[default]
    Properties,
    Layers,
    Blocks,
    Symbols,
    Explorer,
    Graph,
    References,
    Health,
    Modules,
    Workspaces,
    EditPreviews,
    Workflows,
    Diagnostics,
    Agents,
}

impl PaletteId {
    pub const ALL: [Self; 14] = [
        Self::Properties,
        Self::Layers,
        Self::Blocks,
        Self::Symbols,
        Self::Explorer,
        Self::Graph,
        Self::References,
        Self::Health,
        Self::Modules,
        Self::Workspaces,
        Self::EditPreviews,
        Self::Workflows,
        Self::Diagnostics,
        Self::Agents,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Properties => "PROPERTIES",
            Self::Layers => "LAYERS",
            Self::Blocks => "BLOCKS",
            Self::Symbols => "SYMBOLS",
            Self::Explorer => "EXPLORER & RESOURCES",
            Self::Graph => "TOPOLOGY GRAPH",
            Self::References => "REFERENCE GRAPH",
            Self::Health => "HEALTH & PURGE",
            Self::Modules => "DISCIPLINE MODULES",
            Self::Workspaces => "WORKSPACES & BRANCHES",
            Self::EditPreviews => "EDIT PREVIEWS",
            Self::Workflows => "WORKFLOWS",
            Self::Diagnostics => "DIAGNOSTICS",
            Self::Agents => "SHADOW AGENTS & MCP",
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
            Self::References => "Refs",
            Self::Health => "Health",
            Self::Modules => "Modules",
            Self::Workspaces => "Space",
            Self::EditPreviews => "Diffs",
            Self::Workflows => "Flow",
            Self::Diagnostics => "Diag",
            Self::Agents => "Agents",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PaletteDockSide {
    Left,
    #[default]
    Right,
    Dual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ViewportProjectionMode {
    #[default]
    Top2D,
    Isometric,
    Perspective,
}

impl ViewportProjectionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Top2D => "Top",
            Self::Isometric => "SE Iso",
            Self::Perspective => "Perspective",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Top2D => Self::Isometric,
            Self::Isometric => Self::Perspective,
            Self::Perspective => Self::Top2D,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RenderBackendMode {
    #[default]
    FerroVector,
    ProGpuRaster,
    SkiaRaster,
    SvgPreview,
}

impl RenderBackendMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FerroVector => "FerroUI Vector",
            Self::ProGpuRaster => "ProGPU Raster",
            Self::SkiaRaster => "Skia Raster",
            Self::SvgPreview => "SVG Vector",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::FerroVector => Self::ProGpuRaster,
            Self::ProGpuRaster => Self::SkiaRaster,
            Self::SkiaRaster => Self::SvgPreview,
            Self::SvgPreview => Self::FerroVector,
        }
    }
}

/// Real-time viewport rendering and geometry batching telemetry populated by the host CAD viewport.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ViewportRenderStats {
    pub last_frame_ms: f64,
    pub avg_frame_ms: f64,
    pub total_frames: u64,
    pub scene_items: usize,
    pub visible_items: usize,
    pub culled_items: usize,
    pub stroke_batches: usize,
    pub fill_batches: usize,
    pub dot_instances: usize,
    pub text_runs: usize,
    pub cache_hits: u64,
    pub cache_rebuilds: u64,
    pub oversized_fills_clipped: usize,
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
    Polygon,
    Circle,
    Arc,
    Ellipse,
    Spline,
    Point,
    Text,
    MText,
    DimLinear,
    DimAligned,
    DimAngular,
    DimRadial,
    DimDiametric,
    Hatch,
    HatchPoly,
    InsertBlock,
    InsertSymbol,
    Move,
    Copy,
    Stretch,
    Rotate,
    Scale,
    Mirror,
    Offset,
    Trim,
    Extend,
    Fillet,
    Chamfer,
    Break,
    BreakAtPoint,
    ArrayRect,
    ArrayPolar,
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
            Self::Polygon => "POLYGON",
            Self::Circle => "CIRCLE",
            Self::Arc => "ARC",
            Self::Ellipse => "ELLIPSE",
            Self::Spline => "SPLINE",
            Self::Point => "POINT",
            Self::Text => "TEXT",
            Self::MText => "MTEXT",
            Self::DimLinear => "DIMLINEAR",
            Self::DimAligned => "DIMALIGNED",
            Self::DimAngular => "DIMANGULAR",
            Self::DimRadial => "DIMRADIUS",
            Self::DimDiametric => "DIMDIAMETER",
            Self::Hatch => "HATCH",
            Self::HatchPoly => "HATCHPOLY",
            Self::InsertBlock => "INSERT",
            Self::InsertSymbol => "INSERTSYMBOL",
            Self::Move => "MOVE",
            Self::Copy => "COPY",
            Self::Stretch => "STRETCH",
            Self::Rotate => "ROTATE",
            Self::Scale => "SCALE",
            Self::Mirror => "MIRROR",
            Self::Offset => "OFFSET",
            Self::Trim => "TRIM",
            Self::Extend => "EXTEND",
            Self::Fillet => "FILLET",
            Self::Chamfer => "CHAMFER",
            Self::Break => "BREAK",
            Self::BreakAtPoint => "BREAKATPOINT",
            Self::ArrayRect => "ARRAY",
            Self::ArrayPolar => "ARRAYPOLAR",
            Self::MeasureDistance => "DIST",
            Self::MeasureArea => "AREA",
        }
    }
}

/// All 9 geometric running OSNAP modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsnapModes {
    pub endpoint: bool,
    pub midpoint: bool,
    pub center: bool,
    pub quadrant: bool,
    pub intersection: bool,
    pub perpendicular: bool,
    pub nearest: bool,
    pub insertion: bool,
    pub tangent: bool,
}

impl Default for OsnapModes {
    fn default() -> Self {
        Self {
            endpoint: true,
            midpoint: true,
            center: true,
            quadrant: true,
            intersection: true,
            perpendicular: true,
            nearest: false,
            insertion: true,
            tangent: false,
        }
    }
}

/// Drafting aid toggles & authoring parameters matching the original Shadow Studio.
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
    pub osnap_modes: OsnapModes,
    pub otrack: bool,
    pub dynamic_input: bool,
    pub lineweight_display: bool,
    #[serde(default = "default_true_aid")]
    pub transparency_display: bool,
    pub graph_overlay: bool,
    pub selection_cycling: bool,
    pub lock_ui: bool,
    pub show_menu_bar: bool,
    pub ws_autosave: bool,
    pub attreq: bool,
    pub layer_isolation_lock: bool,
    pub fillet_radius: f64,
    pub chamfer_dist1: f64,
    pub chamfer_dist2: f64,
    pub polygon_sides: usize,
    pub array_rows: usize,
    pub array_cols: usize,
    pub array_dx: f64,
    pub array_dy: f64,
    pub array_polar_count: usize,
    pub hatch_pattern: String,
    pub hatch_scale: f64,
    pub hatch_angle_deg: f64,
    pub text_height: f64,
    pub text_rotation_deg: f64,
    pub insert_scale: f64,
    pub insert_rotation_deg: f64,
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
            osnap_modes: OsnapModes::default(),
            otrack: true,
            dynamic_input: true,
            lineweight_display: true,
            transparency_display: true,
            graph_overlay: false,
            selection_cycling: true,
            lock_ui: false,
            show_menu_bar: false,
            ws_autosave: true,
            attreq: true,
            layer_isolation_lock: false,
            fillet_radius: 2.0,
            chamfer_dist1: 2.0,
            chamfer_dist2: 2.0,
            polygon_sides: 6,
            array_rows: 2,
            array_cols: 3,
            array_dx: 25.0,
            array_dy: 25.0,
            array_polar_count: 6,
            hatch_pattern: "ANSI31".to_string(),
            hatch_scale: 1.0,
            hatch_angle_deg: 45.0,
            text_height: 4.0,
            text_rotation_deg: 0.0,
            insert_scale: 1.0,
            insert_rotation_deg: 0.0,
        }
    }
}

/// Candidate item shown in the Selection Cycling floating popup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionCandidateRow {
    pub id: ObjectId,
    pub short_type: String,
    pub layer: String,
}

/// Active pending edit preview with visual diff classification for the viewport & Edit Previews palette.
#[derive(Debug, Clone)]
pub struct ActiveEditPreview {
    pub token: String,
    pub label: String,
    pub patch: ShadowGraphPatch,
    pub added_ids: BTreeSet<ObjectId>,
    pub changed_ids: BTreeSet<ObjectId>,
    pub removed_ids: BTreeSet<ObjectId>,
    pub summary_json: Value,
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

/// Polar or Ortho tracking infinite ray + angle/distance readout for viewport rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PolarGuideRay {
    pub origin: (f64, f64),
    pub end: (f64, f64),
    pub angle_deg: f64,
    pub distance: f64,
    pub is_ortho: bool,
}

fn default_true_aid() -> bool {
    true
}

/// Complete frame payload passed to the FerroUI `CadViewportControl` renderer.
pub struct ViewportFrameData {
    pub scene: Arc<RenderScene>,
    pub viewport: Viewport,
    pub background_argb: u32,
    pub selection: Arc<BTreeSet<ObjectId>>,
    pub grips: Vec<(ObjectId, usize, f64, f64)>,
    pub grip_kinds: Vec<&'static str>,
    pub active_snap: Option<ActiveSnapHit>,
    pub marquee: Option<MarqueeRect>,
    pub preview_segments: Vec<((f64, f64), (f64, f64))>,
    pub preview_circles: Vec<((f64, f64), f64)>,
    pub preview_ghost_segments: Vec<((f64, f64), (f64, f64))>,
    pub preview_labels: Vec<((f64, f64), String)>,
    pub otrack_guides: Vec<((f64, f64), (f64, f64))>,
    pub otrack_markers: Vec<(f64, f64)>,
    pub polar_guide: Option<PolarGuideRay>,
    pub grip_drag_preview: Option<((f64, f64), (f64, f64))>,
    pub graph_edges: Vec<((f64, f64), (f64, f64))>,
    pub diff_added: BTreeSet<ObjectId>,
    pub diff_changed: BTreeSet<ObjectId>,
    pub diff_removed: BTreeSet<ObjectId>,
    pub hover_highlight_id: Option<ObjectId>,
    pub hover_overlap_count: usize,
    pub cursor_screen: Option<(f64, f64)>,
    pub cursor_world: Vec3,
    pub dynamic_hud: Option<String>,
    pub active_layout: String,
    pub block_editor_name: Option<String>,
    pub projection_mode: ViewportProjectionMode,
    pub readonly_snapshot_rev: Option<i64>,
    pub aids: DraftingAids,
}

/// Single command history log line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandLogEntry {
    pub kind: String,
    pub text: String,
}

/// UI action requested by headless command execution, drained by desktop/web shells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingUiAction {
    OpenDialog(&'static str),
    FileOpen(Option<String>),
    FileSave {
        path: Option<String>,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
        save_as: bool,
    },
    ExportDwg(Option<String>),
    ExportSvg(Option<String>),
    ExportPng(Option<String>),
    ExportJson(Option<String>),
    LoadFont(Option<String>),
    ResetDockLayout,
    ToggleViewCube,
    ToggleNavBar,
    ToggleUcsIcon,
    ToggleQuickProperties,
}

/// Interactive grip editing mode cycled via Spacebar while dragging a grip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GripEditMode {
    #[default]
    Stretch,
    Move,
    Rotate,
    Scale,
    Mirror,
}

impl GripEditMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Stretch => Self::Move,
            Self::Move => Self::Rotate,
            Self::Rotate => Self::Scale,
            Self::Scale => Self::Mirror,
            Self::Mirror => Self::Stretch,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stretch => "STRETCH",
            Self::Move => "MOVE",
            Self::Rotate => "ROTATE",
            Self::Scale => "SCALE",
            Self::Mirror => "MIRROR",
        }
    }
}

/// In-memory CAD entity clipboard supporting COPYCLIP / CUTCLIP / COPYBASE / PASTECLIP.
#[derive(Debug, Clone)]
pub struct StudioClipboard {
    pub base_point: Vec3,
    pub objects: Vec<ShadowObject>,
}

/// Drawing document metadata (`DWGPROPS`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawingProperties {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub keywords: String,
    pub comments: String,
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
    pub cached_scene: Option<Arc<RenderScene>>,
    cached_entity_items: HashMap<ObjectId, Vec<usize>>,
    cached_spatial_grid: SceneSpatialGrid,
    cached_selection_vec: Vec<ObjectId>,
    cached_selection_set: Arc<BTreeSet<ObjectId>>,
    cached_world_grips_key: Option<(String, i64, u64)>,
    cached_world_grips: Vec<(ObjectId, usize, &'static str, Vec3)>,
    cached_graph_edges_key: Option<(String, i64, String)>,
    cached_graph_edges: Vec<(Vec3, Vec3)>,
}

/// Lightweight uniform 2D spatial grid over `RenderScene::items` bounds for O(1) OSNAP & pickbox queries.
struct SceneSpatialGrid {
    bounds: Bounds2,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<usize>>,
    overflow: Vec<usize>,
    active: bool,
}

impl SceneSpatialGrid {
    fn empty() -> Self {
        Self {
            bounds: Bounds2::EMPTY,
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            overflow: Vec::new(),
            active: false,
        }
    }

    fn build(scene: &RenderScene, snap: &ShadowSnapshot) -> Self {
        let n = scene.items.len();
        if n < 64 || scene.bounds.is_empty() {
            return Self::empty();
        }
        let w = scene.bounds.width();
        let h = scene.bounds.height();
        if !w.is_finite() || !h.is_finite() || w <= 1e-9 || h <= 1e-9 {
            return Self::empty();
        }
        let side = if n >= 8192 { 32 } else if n >= 1024 { 16 } else { 8 };
        let mut cells: Vec<Vec<usize>> = (0..(side * side)).map(|_| Vec::new()).collect();
        let mut overflow = Vec::new();
        let inv_w = (side as f64) / w;
        let inv_h = (side as f64) / h;
        for (idx, item) in scene.items.iter().enumerate() {
            if item.bounds.is_empty() {
                overflow.push(idx);
                continue;
            }
            let x0 = ((item.bounds.min_x - scene.bounds.min_x) * inv_w).floor().clamp(0.0, (side - 1) as f64) as usize;
            let x1 = ((item.bounds.max_x - scene.bounds.min_x) * inv_w).floor().clamp(0.0, (side - 1) as f64) as usize;
            let y0 = ((item.bounds.min_y - scene.bounds.min_y) * inv_h).floor().clamp(0.0, (side - 1) as f64) as usize;
            let y1 = ((item.bounds.max_y - scene.bounds.min_y) * inv_h).floor().clamp(0.0, (side - 1) as f64) as usize;
            let span = (x1 - x0 + 1) * (y1 - y0 + 1);
            let mut in_overflow = false;
            if span > 16 {
                overflow.push(idx);
                in_overflow = true;
            } else {
                for cy in y0..=y1 {
                    let row = cy * side;
                    for cx in x0..=x1 {
                        cells[row + cx].push(idx);
                    }
                }
            }
            // For Arc/Circle/Ellipse entities, Center OSNAP can lie outside the curve's AABB
            // (and even outside `scene.bounds`), so also register the center cell or overflow.
            if !in_overflow {
                if let Some(obj) = snap.objects.get(&item.entity) {
                    if matches!(obj.short_type(), "Arc" | "Circle" | "Ellipse") {
                        if let Some(ctr) = read_vec3(&obj.properties, "Center") {
                            if ctr.x.is_finite() && ctr.y.is_finite() {
                                if ctr.x >= scene.bounds.min_x
                                    && ctr.x <= scene.bounds.max_x
                                    && ctr.y >= scene.bounds.min_y
                                    && ctr.y <= scene.bounds.max_y
                                {
                                    let ccx = ((ctr.x - scene.bounds.min_x) * inv_w)
                                        .floor()
                                        .clamp(0.0, (side - 1) as f64)
                                        as usize;
                                    let ccy = ((ctr.y - scene.bounds.min_y) * inv_h)
                                        .floor()
                                        .clamp(0.0, (side - 1) as f64)
                                        as usize;
                                    if ccx < x0 || ccx > x1 || ccy < y0 || ccy > y1 {
                                        cells[ccy * side + ccx].push(idx);
                                    }
                                } else {
                                    overflow.push(idx);
                                }
                            }
                        }
                    }
                }
            }
        }
        Self {
            bounds: scene.bounds,
            cols: side,
            rows: side,
            cells,
            overflow,
            active: true,
        }
    }

    fn query(&self, query_bounds: Bounds2, total_items: usize, out: &mut Vec<usize>) {
        out.clear();
        if !self.active {
            out.extend(0..total_items);
            return;
        }
        let mut collected_cells = false;
        if bounds_intersects(self.bounds, query_bounds) {
            let inv_w = (self.cols as f64) / self.bounds.width();
            let inv_h = (self.rows as f64) / self.bounds.height();
            let x0 = ((query_bounds.min_x - self.bounds.min_x) * inv_w).floor().clamp(0.0, (self.cols - 1) as f64) as usize;
            let x1 = ((query_bounds.max_x - self.bounds.min_x) * inv_w).floor().clamp(0.0, (self.cols - 1) as f64) as usize;
            let y0 = ((query_bounds.min_y - self.bounds.min_y) * inv_h).floor().clamp(0.0, (self.rows - 1) as f64) as usize;
            let y1 = ((query_bounds.max_y - self.bounds.min_y) * inv_h).floor().clamp(0.0, (self.rows - 1) as f64) as usize;
            for cy in y0..=y1 {
                let row = cy * self.cols;
                for cx in x0..=x1 {
                    out.extend_from_slice(&self.cells[row + cx]);
                }
            }
            collected_cells = x1 > x0 || y1 > y0 || !self.overflow.is_empty();
        }
        out.extend_from_slice(&self.overflow);
        if collected_cells && out.len() > 1 {
            out.sort_unstable();
            out.dedup();
        }
    }
}

fn hash_object_ids(ids: &[ObjectId]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    ids.len().hash(&mut h);
    for id in ids {
        id.hash(&mut h);
    }
    h.finish()
}

fn build_entity_item_index(scene: &RenderScene) -> HashMap<ObjectId, Vec<usize>> {
    let mut map: HashMap<ObjectId, Vec<usize>> = HashMap::with_capacity(scene.items.len());
    for (idx, item) in scene.items.iter().enumerate() {
        map.entry(item.entity.clone()).or_default().push(idx);
    }
    map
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
        let scene = Arc::new(studio.compile_render_scene("Model"));
        let snap = studio.current_snapshot();
        let entity_index = build_entity_item_index(&scene);
        let spatial_grid = SceneSpatialGrid::build(&scene, &snap);
        fit_viewport_to_bounds(&mut viewport, scene.bounds, 0.12);
        let rev = snap.revision;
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
            cached_entity_items: entity_index,
            cached_spatial_grid: spatial_grid,
            cached_selection_vec: Vec::new(),
            cached_selection_set: Arc::new(BTreeSet::new()),
            cached_world_grips_key: None,
            cached_world_grips: Vec::new(),
            cached_graph_edges_key: None,
            cached_graph_edges: Vec::new(),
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
        let scene = Arc::new(studio.compile_render_scene("Model"));
        let snap = studio.current_snapshot();
        let entity_index = build_entity_item_index(&scene);
        let spatial_grid = SceneSpatialGrid::build(&scene, &snap);
        fit_viewport_to_bounds(&mut viewport, scene.bounds, 0.12);
        let rev = snap.revision;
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
            cached_entity_items: entity_index,
            cached_spatial_grid: spatial_grid,
            cached_selection_vec: Vec::new(),
            cached_selection_set: Arc::new(BTreeSet::new()),
            cached_world_grips_key: None,
            cached_world_grips: Vec::new(),
            cached_graph_edges_key: None,
            cached_graph_edges: Vec::new(),
        })
    }

    /// Returns a cached `Arc<BTreeSet<ObjectId>>` of the current selection, rebuilding only when
    /// `studio.selection` changes (O(1) `Arc::clone` during pan/zoom!).
    pub fn selection_set(&mut self) -> Arc<BTreeSet<ObjectId>> {
        if self.cached_selection_vec != self.studio.selection {
            self.cached_selection_vec = self.studio.selection.clone();
            self.cached_selection_set = Arc::new(self.studio.selection.iter().cloned().collect());
        }
        Arc::clone(&self.cached_selection_set)
    }

    /// Returns cached world-space typed grips for the active selection, keyed by
    /// `(doc_id, revision, selection_hash)` so pan/zoom frames only project cached world points.
    fn world_typed_grips(&mut self) -> &[(ObjectId, usize, &'static str, Vec3)] {
        if self.studio.selection.is_empty() {
            if !self.cached_world_grips.is_empty() || self.cached_world_grips_key.is_some() {
                self.cached_world_grips.clear();
                self.cached_world_grips_key = None;
            }
            return &[];
        }
        let rev = self.studio.current_snapshot().revision;
        let sel_hash = hash_object_ids(&self.studio.selection);
        let hit = match self.cached_world_grips_key {
            Some((ref doc_id, cached_rev, cached_hash)) => {
                cached_rev == rev && cached_hash == sel_hash && doc_id == &self.id
            }
            None => false,
        };
        if !hit {
            self.cached_world_grips.clear();
            for id in &self.studio.selection {
                for (idx, (kind, g)) in self.studio.cad_typed_grips(id).into_iter().enumerate() {
                    self.cached_world_grips.push((id.clone(), idx, kind, g));
                }
            }
            self.cached_world_grips_key = Some((self.id.clone(), rev, sel_hash));
        }
        &self.cached_world_grips
    }

    /// Returns cached world-space topology graph reference edges keyed by
    /// `(doc_id, revision, active_layout)` instead of scanning `snap.objects` every render frame.
    fn world_graph_edges(&mut self, scene: &RenderScene) -> &[(Vec3, Vec3)] {
        let rev = self.studio.current_snapshot().revision;
        let hit = match self.cached_graph_edges_key {
            Some((ref doc_id, cached_rev, ref layout)) => {
                cached_rev == rev && doc_id == &self.id && layout == &self.active_layout
            }
            None => false,
        };
        if !hit {
            self.cached_graph_edges.clear();
            let mut centers: HashMap<&ObjectId, Vec3> = HashMap::with_capacity(scene.items.len());
            for item in &scene.items {
                if !item.bounds.is_empty() {
                    centers.insert(&item.entity, item.bounds.center());
                }
            }
            let snap = self.studio.current_snapshot();
            for (oid, obj) in &snap.objects {
                let Some(&from_pt) = centers.get(oid) else {
                    continue;
                };
                for val in obj.properties.values() {
                    if let ShadowValue::Reference(r) = val {
                        if let Some(&to_pt) = centers.get(&r.id) {
                            self.cached_graph_edges.push((from_pt, to_pt));
                        }
                    }
                }
            }
            self.cached_graph_edges_key = Some((self.id.clone(), rev, self.active_layout.clone()));
        }
        &self.cached_graph_edges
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

    pub fn render_scene(&mut self) -> Arc<RenderScene> {
        let rev = self.studio.current_snapshot().revision;
        if self.cached_scene_revision == rev && self.cached_scene_layout == self.active_layout {
            if let Some(ref scene) = self.cached_scene {
                return Arc::clone(scene);
            }
        }
        let scene = Arc::new(self.studio.compile_render_scene(&self.active_layout));
        let snap = self.studio.current_snapshot();
        self.cached_entity_items = build_entity_item_index(&scene);
        self.cached_spatial_grid = SceneSpatialGrid::build(&scene, &snap);
        self.cached_scene_revision = rev;
        self.cached_scene_layout = self.active_layout.clone();
        self.cached_scene = Some(Arc::clone(&scene));
        scene
    }

    pub fn invalidate_scene(&mut self) {
        self.cached_scene = None;
        self.cached_entity_items.clear();
        self.cached_spatial_grid = SceneSpatialGrid::empty();
        self.cached_world_grips_key = None;
        self.cached_world_grips.clear();
        self.cached_graph_edges_key = None;
        self.cached_graph_edges.clear();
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
    pub secondary_palette: PaletteId,
    pub palette_width: f64,
    pub command_line_visible: bool,
    pub command_history_open: bool,
    pub clean_screen: bool,
    pub render_backend: RenderBackendMode,
    pub background_argb: u32,
    pub viewport_projection: ViewportProjectionMode,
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
    pub one_shot_osnap: Option<&'static str>,
    pan_anchor: Option<(f64, f64, Vec3)>,
    marquee: Option<MarqueeRect>,
    dragging_grip: Option<(ObjectId, usize, Vec3)>,
    selection_cycle_candidates: Vec<ObjectId>,
    selection_cycle_index: usize,
    pub selection_cycling_popup: Option<((f64, f64), Vec<SelectionCandidateRow>)>,
    pub context_menu_pos: Option<(f64, f64)>,
    pub hover_highlight_entity: Option<ObjectId>,
    pub hover_overlap_count: usize,
    pub otrack_points: Vec<Vec3>,
    pub polar_guide_world: Option<(Vec3, Vec3, f64, f64)>,
    pub active_edit_preview: Option<ActiveEditPreview>,
    pub readonly_snapshot_rev: Option<i64>,
    pub readonly_live_backup: Option<Arc<ShadowSnapshot>>,
    pub workflow_recording: bool,
    pub workflow_name: String,
    pub recorded_workflow_steps: Vec<Value>,
    pub agent_virtual_files: BTreeMap<String, String>,

    // Command history, input recall & toast notifications
    pub command_log: Vec<CommandLogEntry>,
    pub command_input_history: Vec<String>,
    pub command_history_cursor: Option<usize>,
    pub toast_message: Option<String>,

    // Discipline module toggles, palette states & caches
    pub enabled_modules: BTreeSet<String>,
    pub active_module_id: String,
    pub active_module_subtab: String,
    pub active_agent_subtab: String,
    pub active_graph_operation: String,
    pub active_ref_operation: String,
    pub health_severity_filter: String,
    pub last_health_diagnostics: Vec<String>,
    pub last_module_output: Value,
    pub last_graph_output: Value,
    pub last_reference_graph_output: Value,
    pub last_workflow_status: Value,
    pub last_diagnostics_report: Vec<String>,
    pub attached_agent_references: Vec<ObjectId>,
    pub ribbon_state_json: Option<String>,
    pub recent_files: Vec<String>,

    // Embedded ProGPU + Skia backends, active host renderer info, Agent session, and RPC host
    pub progpu_backend: ProGpuRenderBackend,
    pub skia_backend: SkiaRenderBackend,
    pub host_renderer_name: String,
    pub viewport_render_stats: ViewportRenderStats,
    pub agent_session: AgentSession,
    pub external_agent: Option<ExternalAgentProcess>,
    pub external_agent_status: String,
    pub last_mcp_result: String,

    // Unified UI action queue, sysvars, scripting, clipboard & interactive mode state
    pub pending_ui_actions: Vec<PendingUiAction>,
    pub pending_sysvar_prompt: Option<String>,
    pub pending_tool_option_prompt: Option<String>,
    pub script_session: Option<crate::studio_script::ScriptSession>,
    pub last_erased_objects: Vec<ShadowObject>,
    pub clipboard: Option<StudioClipboard>,
    pub grip_edit_mode: GripEditMode,
    pub line_committed_ids: Vec<ObjectId>,
    pub circle_diameter_mode: bool,
    pub copy_base_pending: bool,
    pub paste_clip_pending: bool,
    pub offset_distance: f64,
    pub prev_viewport_state: Option<(Vec3, f64)>,

    // Standard CAD system variable backing fields
    pub linetype_scale: f64,
    pub annotation_scale: f64,
    pub dim_scale: f64,
    pub dim_text_height: f64,
    pub dim_arrow_size: f64,
    pub lock_ui_mask: u8,
    pub coords_mode: u8,
    pub units_format: String,
    pub units_precision: u8,
    pub quick_props_enabled: bool,
    pub pickbox_size: u8,
    pub aperture_size: u8,
    pub current_linetype: String,
    pub fill_mode: bool,
    pub mirr_text: bool,
    pub ins_units: u16,
    pub pd_mode: i16,
    pub pd_size: f64,
    pub filedia: bool,
    pub drawing_props: DrawingProperties,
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
            palette_dock: PaletteDockSide::Left,
            active_palette: PaletteId::Properties,
            secondary_palette: PaletteId::Explorer,
            palette_width: 300.0,
            command_line_visible: true,
            command_history_open: true,
            clean_screen: false,
            render_backend: RenderBackendMode::FerroVector,
            background_argb: 0xFF16_1920,
            viewport_projection: ViewportProjectionMode::Top2D,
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
            one_shot_osnap: None,
            pan_anchor: None,
            marquee: None,
            dragging_grip: None,
            selection_cycle_candidates: Vec::new(),
            selection_cycle_index: 0,
            selection_cycling_popup: None,
            context_menu_pos: None,
            hover_highlight_entity: None,
            hover_overlap_count: 0,
            otrack_points: Vec::new(),
            polar_guide_world: None,
            active_edit_preview: None,
            readonly_snapshot_rev: None,
            readonly_live_backup: None,
            workflow_recording: false,
            workflow_name: "Session1".to_string(),
            recorded_workflow_steps: Vec::new(),
            agent_virtual_files: {
                let mut m = BTreeMap::new();
                m.insert(
                    "notes/drawing-checklist.md".to_string(),
                    "# CAD Review Checklist\n- Verify layer standards and linetypes\n- Check orphan/health diagnostics\n- Validate block attributes (ATTSYNC)\n".to_string(),
                );
                m
            },
            command_log: Vec::new(),
            command_input_history: Vec::new(),
            command_history_cursor: None,
            toast_message: None,
            enabled_modules,
            active_module_id: "pid".to_string(),
            active_module_subtab: "schedules".to_string(),
            active_agent_subtab: "conversation".to_string(),
            active_graph_operation: "summary".to_string(),
            active_ref_operation: "explore".to_string(),
            health_severity_filter: "all".to_string(),
            last_health_diagnostics: Vec::new(),
            last_module_output: Value::Null,
            last_graph_output: Value::Null,
            last_reference_graph_output: Value::Null,
            last_workflow_status: Value::Null,
            last_diagnostics_report: Vec::new(),
            attached_agent_references: Vec::new(),
            ribbon_state_json: None,
            recent_files: Vec::new(),
            progpu_backend: ProGpuRenderBackend::new(),
            skia_backend: SkiaRenderBackend::new(),
            host_renderer_name: "ProGPU".to_string(),
            viewport_render_stats: ViewportRenderStats::default(),
            agent_session: AgentSession::new(agent_opts),
            external_agent: None,
            external_agent_status: "Disconnected (local in-process MCP active)".to_string(),
            last_mcp_result: String::new(),
            pending_ui_actions: Vec::new(),
            pending_sysvar_prompt: None,
            pending_tool_option_prompt: None,
            script_session: None,
            last_erased_objects: Vec::new(),
            clipboard: None,
            grip_edit_mode: GripEditMode::Stretch,
            line_committed_ids: Vec::new(),
            circle_diameter_mode: false,
            copy_base_pending: false,
            paste_clip_pending: false,
            offset_distance: 5.0,
            prev_viewport_state: None,
            linetype_scale: 1.0,
            annotation_scale: 1.0,
            dim_scale: 1.0,
            dim_text_height: 2.5,
            dim_arrow_size: 2.5,
            lock_ui_mask: 0,
            coords_mode: 1,
            units_format: "Decimal".to_string(),
            units_precision: 4,
            quick_props_enabled: false,
            pickbox_size: 6,
            aperture_size: 12,
            current_linetype: "ByLayer".to_string(),
            fill_mode: true,
            mirr_text: false,
            ins_units: 4,
            pd_mode: 0,
            pd_size: 0.0,
            filedia: true,
            drawing_props: DrawingProperties::default(),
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

    pub fn open_file_bytes(&mut self, title: &str, bytes: &[u8]) -> Result<(), String> {
        let dxf_bytes = if DrawingExchange::is_dwg(bytes) {
            let exchange = DrawingExchange::default();
            let mut doc = exchange
                .convert_dwg_via_cli(bytes, &DwgConverterConfig::libre_dwg())
                .map_err(|e| e.message)?;
            doc.save_to_bytes(false)
                .map_err(|e| format!("DWG conversion DXF save failed: {e}"))?
        } else {
            bytes.to_vec()
        };
        let n = self.next_doc_seq;
        self.next_doc_seq += 1;
        let tab = StudioDocumentTab::from_dxf_bytes(
            format!("doc-{n}"),
            title.to_string(),
            None,
            &dxf_bytes,
        )?;
        self.documents.push(tab);
        self.active_doc_index = self.documents.len() - 1;
        self.cancel_tool();
        self.log_info(format!(
            "Opened '{}' ({} entities).",
            title,
            self.active_doc().studio.current_snapshot().entity_ids.len()
        ));
        Ok(())
    }

    pub fn open_file_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
        let title = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Opened.dxf")
            .to_string();
        self.open_file_bytes(&title, &bytes)?;
        self.active_doc_mut().file_path = Some(path.to_path_buf());
        Ok(())
    }

    pub fn encode_active_file_bytes(
        &self,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
    ) -> Result<Vec<u8>, String> {
        let is_binary = matches!(encoding, DrawingEncoding::DxfBinary);
        if let Some(ver) = version {
            let raw = self
                .active_doc()
                .studio
                .export_dxf_bytes(false)
                .map_err(|e| e.to_string())?;
            let exchange = DrawingExchange::default();
            let res = exchange
                .convert(&raw, encoding, Some(ver))
                .map_err(|e| e.message)?;
            Ok(res.content)
        } else {
            self.active_doc()
                .studio
                .export_dxf_bytes(is_binary)
                .map_err(|e| e.to_string())
        }
    }

    pub fn save_active_file(
        &mut self,
        path: &std::path::Path,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
    ) -> Result<usize, String> {
        let bytes = self.encode_active_file_bytes(encoding, version)?;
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
        match self.render_backend {
            RenderBackendMode::ProGpuRaster => self.progpu_backend.render_pixels(&scene, &frame),
            RenderBackendMode::SkiaRaster => self.skia_backend.render_pixels(&scene, &frame),
            RenderBackendMode::FerroVector | RenderBackendMode::SvgPreview => {
                if self.host_renderer_name.to_ascii_lowercase().contains("progpu") {
                    self.progpu_backend.render_pixels(&scene, &frame)
                } else {
                    self.skia_backend.render_pixels(&scene, &frame)
                }
            }
        }
    }

    pub fn load_shx_font_bytes(&mut self, name: &str, bytes: &[u8]) {
        self.active_doc_mut().studio.load_font(name, bytes);
        self.active_doc_mut().invalidate_scene();
        self.log_info(format!("Loaded SHX font '{name}' ({} bytes).", bytes.len()));
    }

    pub fn load_shx_font_file(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read font '{}': {e}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("custom.shx")
            .to_string();
        self.load_shx_font_bytes(&name, &bytes);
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
            PaletteDockSide::Right => PaletteDockSide::Left,
            PaletteDockSide::Left => PaletteDockSide::Dual,
            PaletteDockSide::Dual => PaletteDockSide::Right,
        };
    }

    pub fn dismiss_toast(&mut self) {
        self.toast_message = None;
    }

    pub fn recall_command_history(&mut self, older: bool) -> Option<String> {
        if self.command_input_history.is_empty() {
            return None;
        }
        let len = self.command_input_history.len();
        let next = match (self.command_history_cursor, older) {
            (None, true) => Some(len - 1),
            (None, false) => None,
            (Some(0), true) => Some(0),
            (Some(i), true) => Some(i - 1),
            (Some(i), false) if i + 1 < len => Some(i + 1),
            (Some(_), false) => None,
        };
        self.command_history_cursor = next;
        match next {
            Some(i) => self.command_input_history.get(i).cloned(),
            None => Some(String::new()),
        }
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

    pub fn take_pending_ui_actions(&mut self) -> Vec<PendingUiAction> {
        std::mem::take(&mut self.pending_ui_actions)
    }

    pub fn push_ui_action(&mut self, action: PendingUiAction) {
        self.pending_ui_actions.push(action);
    }

    pub fn dragging_grip_active(&self) -> bool {
        self.dragging_grip.is_some()
    }

    pub fn grip_edit_mode_label(&self) -> Option<&'static str> {
        self.dragging_grip.as_ref().map(|_| self.grip_edit_mode.label())
    }

    pub fn cycle_grip_edit_mode(&mut self) -> GripEditMode {
        self.grip_edit_mode = self.grip_edit_mode.cycle();
        self.log_info(format!("Grip edit mode: {}", self.grip_edit_mode.label()));
        self.grip_edit_mode
    }

    pub fn save_prev_viewport_state(&mut self) {
        let vp = self.active_doc().viewport;
        self.prev_viewport_state = Some((vp.center, vp.zoom));
    }

    pub fn set_tool(&mut self, tool: ActiveTool) {
        self.active_tool = tool;
        self.tool_points.clear();
        self.line_committed_ids.clear();
        self.circle_diameter_mode = false;
        self.copy_base_pending = false;
        self.paste_clip_pending = false;
        self.pending_sysvar_prompt = None;
        self.pending_tool_option_prompt = None;
        self.marquee = None;
        self.dragging_grip = None;
        self.grip_edit_mode = GripEditMode::Stretch;
        if tool != ActiveTool::Select {
            self.last_command = tool.name().to_string();
        }
        let prompt = self.command_prompt();
        self.log_command(format!("{} — {prompt}", tool.name()));
    }

    pub fn cancel_tool(&mut self) {
        self.active_tool = ActiveTool::Select;
        self.tool_points.clear();
        self.line_committed_ids.clear();
        self.circle_diameter_mode = false;
        self.copy_base_pending = false;
        self.paste_clip_pending = false;
        self.pending_sysvar_prompt = None;
        self.pending_tool_option_prompt = None;
        self.otrack_points.clear();
        self.polar_guide_world = None;
        self.marquee = None;
        self.dragging_grip = None;
        self.grip_edit_mode = GripEditMode::Stretch;
        self.pan_anchor = None;
        self.one_shot_osnap = None;
        self.selection_cycling_popup = None;
        self.context_menu_pos = None;
        self.hover_highlight_entity = None;
        self.active_doc_mut().studio.selection.clear();
    }

    pub fn command_prompt(&self) -> String {
        if let Some(ref sv) = self.pending_sysvar_prompt {
            let cur = self
                .get_sysvar(sv)
                .map(|v| v.to_string())
                .unwrap_or_default();
            return format!("SETVAR — Enter new value for {sv} <{cur}>:");
        }
        if let Some(ref opt) = self.pending_tool_option_prompt {
            return match opt.as_str() {
                "FILLET_RADIUS" => format!(
                    "FILLET — Specify fillet radius <{:.2}>:",
                    self.aids.fillet_radius
                ),
                "CHAMFER_D1" => format!(
                    "CHAMFER — Specify first chamfer distance <{:.2}>:",
                    self.aids.chamfer_dist1
                ),
                "CHAMFER_D2" => format!(
                    "CHAMFER — Specify second chamfer distance <{:.2}>:",
                    self.aids.chamfer_dist2
                ),
                "OFFSET_DIST" => format!(
                    "OFFSET — Specify offset distance <{:.2}> [Through(T)]:",
                    self.offset_distance
                ),
                "POLYGON_SIDES" => format!(
                    "POLYGON — Enter number of sides <{}>:",
                    self.aids.polygon_sides
                ),
                "ZOOM_SUB" => {
                    "ZOOM — Specify option [All(A)/Extents(E)/Previous(P)/Window(W)/In(I)/Out(O)] or scale factor:"
                        .to_string()
                }
                _ => format!("Enter value for {opt}:"),
            };
        }
        if self.copy_base_pending {
            return "COPYBASE — Specify base point:".to_string();
        }
        if self.paste_clip_pending {
            return "PASTECLIP — Specify insertion point:".to_string();
        }
        let n = self.tool_points.len();
        let sel_len = self.active_doc().studio.selection.len();
        match self.active_tool {
            ActiveTool::Select => "Command:".to_string(),
            ActiveTool::Pan => "PAN — Drag viewport to pan (Esc to exit):".to_string(),
            ActiveTool::ZoomWindow => "ZOOM WINDOW — Drag window corners:".to_string(),
            ActiveTool::Line => {
                if n == 0 {
                    "LINE — Specify first point:".to_string()
                } else if n >= 3 {
                    "LINE — Specify next point [Close(C)/Undo(U)] (Enter to finish):".to_string()
                } else {
                    "LINE — Specify next point [Undo(U)] (Enter to finish):".to_string()
                }
            }
            ActiveTool::Polyline => {
                if n == 0 {
                    "PLINE — Specify start point:".to_string()
                } else {
                    "PLINE — Specify next vertex [Close(C)/Undo(U)] (Enter to finish):".to_string()
                }
            }
            ActiveTool::Rectangle => {
                if n == 0 {
                    "RECTANG — Specify first corner:".to_string()
                } else {
                    "RECTANG — Specify opposite corner:".to_string()
                }
            }
            ActiveTool::Polygon => {
                if n == 0 {
                    format!(
                        "POLYGON ({} sides) — Specify center point [Sides(S)]:",
                        self.aids.polygon_sides
                    )
                } else {
                    "POLYGON — Specify radius point or enter radius:".to_string()
                }
            }
            ActiveTool::Circle => {
                if n == 0 {
                    "CIRCLE — Specify center point:".to_string()
                } else if self.circle_diameter_mode {
                    "CIRCLE — Specify diameter of circle:".to_string()
                } else {
                    "CIRCLE — Specify radius point or enter radius [Diameter(D)]:".to_string()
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
            ActiveTool::Spline => {
                if n == 0 {
                    "SPLINE — Specify first fit point:".to_string()
                } else {
                    "SPLINE — Specify next fit point [Undo(U)] (Enter to finish):".to_string()
                }
            }
            ActiveTool::Point => "POINT — Specify point location (Esc to exit):".to_string(),
            ActiveTool::Text => format!(
                "TEXT ('{}', H={:.1}) — Specify insertion point:",
                self.pending_text, self.aids.text_height
            ),
            ActiveTool::MText => format!(
                "MTEXT ('{}', H={:.1}) — Specify corner point:",
                self.pending_text, self.aids.text_height
            ),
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
            ActiveTool::DimAngular => match n {
                0 => "DIMANGULAR — Specify vertex point:".to_string(),
                1 => "DIMANGULAR — Specify first leg point:".to_string(),
                _ => "DIMANGULAR — Specify second leg point:".to_string(),
            },
            ActiveTool::DimRadial => match n {
                0 => "DIMRADIUS — Specify circle/arc center:".to_string(),
                _ => "DIMRADIUS — Specify point on circumference:".to_string(),
            },
            ActiveTool::DimDiametric => match n {
                0 => "DIMDIAMETER — Specify first point on diameter:".to_string(),
                _ => "DIMDIAMETER — Specify opposite point on diameter:".to_string(),
            },
            ActiveTool::Hatch => format!(
                "HATCH ({}, S={:.2}, ∠{:.0}°) — Click region to hatch:",
                self.aids.hatch_pattern, self.aids.hatch_scale, self.aids.hatch_angle_deg
            ),
            ActiveTool::HatchPoly => format!(
                "HATCHPOLY ({}) — Specify boundary vertex {} [Close(C)/Undo(U)] (Enter to fill):",
                self.aids.hatch_pattern,
                n + 1
            ),
            ActiveTool::InsertBlock => format!(
                "INSERT ('{}', S={:.2}, ∠{:.0}°) — Specify insertion point:",
                self.pending_block_name.as_deref().unwrap_or("Block"),
                self.aids.insert_scale,
                self.aids.insert_rotation_deg
            ),
            ActiveTool::InsertSymbol => format!(
                "SYMBOL ('{}', S={:.2}, ∠{:.0}°) — Specify insertion point:",
                self.pending_symbol_id.as_deref().unwrap_or("Symbol"),
                self.aids.insert_scale,
                self.aids.insert_rotation_deg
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
                    "COPY — Specify destination point (Enter to finish):".to_string()
                }
            }
            ActiveTool::Stretch => match n {
                0 => "STRETCH — Specify first crossing-window corner:".to_string(),
                1 => "STRETCH — Specify opposite crossing-window corner:".to_string(),
                2 => "STRETCH — Specify base point:".to_string(),
                _ => "STRETCH — Specify displacement target:".to_string(),
            },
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
                    "SCALE — Specify scale factor or drag reference point:".to_string()
                }
            }
            ActiveTool::Mirror => {
                if n == 0 {
                    "MIRROR — Specify first point of mirror line:".to_string()
                } else {
                    "MIRROR — Specify second point of mirror line:".to_string()
                }
            }
            ActiveTool::Offset => {
                if self.offset_distance < 0.0 {
                    "OFFSET (Through) — Click point to offset through [Distance(D)]:".to_string()
                } else {
                    format!(
                        "OFFSET (D={:.2}) — Enter distance or click side point [Through(T)]:",
                        self.offset_distance
                    )
                }
            }
            ActiveTool::Trim => {
                "TRIM — Click line segment side to trim to nearest intersection:".to_string()
            }
            ActiveTool::Extend => {
                "EXTEND — Click line end to extend to nearest boundary:".to_string()
            }
            ActiveTool::Fillet => {
                let pick_hint = match sel_len {
                    0 => "Select first line",
                    1 => "Select second line",
                    _ => "Click to apply fillet",
                };
                format!(
                    "FILLET (R={:.2}) — {pick_hint} [Radius(R)]:",
                    self.aids.fillet_radius
                )
            }
            ActiveTool::Chamfer => {
                let pick_hint = match sel_len {
                    0 => "Select first line",
                    1 => "Select second line",
                    _ => "Click to apply chamfer",
                };
                format!(
                    "CHAMFER (D1={:.2}, D2={:.2}) — {pick_hint} [Distance(D)]:",
                    self.aids.chamfer_dist1, self.aids.chamfer_dist2
                )
            }
            ActiveTool::Break => {
                if n == 0 {
                    "BREAK — Specify first break point on selected line:".to_string()
                } else {
                    "BREAK — Specify second break point on selected line:".to_string()
                }
            }
            ActiveTool::BreakAtPoint => {
                "BREAKATPOINT — Specify split point on selected line:".to_string()
            }
            ActiveTool::ArrayRect => format!(
                "ARRAY RECT ({}x{}, dX={:.1}, dY={:.1}) — Click to apply:",
                self.aids.array_rows,
                self.aids.array_cols,
                self.aids.array_dx,
                self.aids.array_dy
            ),
            ActiveTool::ArrayPolar => format!(
                "ARRAY POLAR (count={}) — Specify center of polar array:",
                self.aids.array_polar_count
            ),
            ActiveTool::MeasureDistance => {
                if n == 0 {
                    "DIST — Specify first point:".to_string()
                } else {
                    "DIST — Specify second point:".to_string()
                }
            }
            ActiveTool::MeasureArea => {
                format!(
                    "AREA — Specify vertex {} [Undo(U)] (Enter to compute):",
                    n + 1
                )
            }
        }
    }

    fn resolve_world_point(&mut self, screen_x: f64, screen_y: f64) -> Vec3 {
        let mut world = self
            .active_doc()
            .viewport
            .screen_to_world(Vec3::xy(screen_x, screen_y));

        // 1. All 9 OSNAP modes (plus one-shot override)
        self.active_snap = None;
        let allow_osnap = self.one_shot_osnap != Some("NONE")
            && (self.aids.osnap || self.one_shot_osnap.is_some());
        if allow_osnap {
            let ap_px = (self.aperture_size as f64).clamp(4.0, 50.0);
            let tol_world = (ap_px / self.active_doc().viewport.zoom.max(1e-6)).max(1e-4);
            let scene = self.active_doc_mut().render_scene();
            let anchor = self
                .tool_points
                .last()
                .copied()
                .or_else(|| self.dragging_grip.as_ref().map(|(_, _, orig)| *orig));
            let modes = self.aids.osnap_modes.clone();
            let ov = self.one_shot_osnap;
            let want = |name: &str, flag: bool| -> bool {
                match ov {
                    Some(req) => req.eq_ignore_ascii_case(name),
                    None => flag,
                }
            };

            let mut best: Option<(f64, &'static str, Vec3)> = None;
            let mut consider = |d: f64, kind: &'static str, pt: Vec3| {
                if d <= tol_world && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, kind, pt));
                }
            };

            let snap_doc = self.active_doc().studio.current_snapshot();
            let aperture_bounds = Bounds2 {
                min_x: world.x - tol_world * 1.6,
                min_y: world.y - tol_world * 1.6,
                max_x: world.x + tol_world * 1.6,
                max_y: world.y + tol_world * 1.6,
            };
            let mut all_segments: Vec<(Vec3, Vec3)> = Vec::new();
            let mut candidates: Vec<usize> = Vec::new();
            self.active_doc()
                .cached_spatial_grid
                .query(aperture_bounds, scene.items.len(), &mut candidates);
            for &idx in &candidates {
                let item = &scene.items[idx];
                let obj_opt = snap_doc.objects.get(&item.entity);
                let short_ty = obj_opt.map(|o| o.short_type()).unwrap_or("");
                if !item.bounds.is_empty() && !bounds_intersects(item.bounds, aperture_bounds) {
                    let ctr_in_aperture = matches!(short_ty, "Circle" | "Arc" | "Ellipse")
                        && obj_opt
                            .and_then(|o| read_vec3(&o.properties, "Center"))
                            .is_some_and(|ctr| {
                                ctr.x >= aperture_bounds.min_x
                                    && ctr.x <= aperture_bounds.max_x
                                    && ctr.y >= aperture_bounds.min_y
                                    && ctr.y <= aperture_bounds.max_y
                            });
                    if !ctr_in_aperture {
                        continue;
                    }
                }

                // True Center / Quadrant / Tangent snaps from entity properties for Circle, Arc, Ellipse
                if matches!(short_ty, "Circle" | "Arc" | "Ellipse") {
                    if let Some(obj) = obj_opt {
                        let ctr = read_vec3(&obj.properties, "Center")
                            .unwrap_or_else(|| item.bounds.center());
                        if want("Center", modes.center) {
                            consider((ctr - world).length(), "Center", ctr);
                        }
                        if short_ty == "Ellipse" {
                            let maj = snap_doc.read(item.entity.clone()).field("MajorAxis").number(0.0) * 0.5;
                            let min = snap_doc.read(item.entity.clone()).field("MinorAxis").number(0.0) * 0.5;
                            let rot = snap_doc.read(item.entity.clone()).field("Rotation").number(0.0).to_radians();
                            let (sr, cr) = rot.sin_cos();
                            if want("Quadrant", modes.quadrant) && maj > 1e-6 && min > 1e-6 {
                                let quads = [
                                    Vec3::new(ctr.x + maj * cr, ctr.y + maj * sr, ctr.z),
                                    Vec3::new(ctr.x - maj * cr, ctr.y - maj * sr, ctr.z),
                                    Vec3::new(ctr.x - min * sr, ctr.y + min * cr, ctr.z),
                                    Vec3::new(ctr.x + min * sr, ctr.y - min * cr, ctr.z),
                                ];
                                for q in quads {
                                    consider((q - world).length(), "Quadrant", q);
                                }
                            }
                        } else {
                            let r = snap_doc
                                .read(item.entity.clone())
                                .field("Radius")
                                .number((item.bounds.width() * 0.5).max(0.01))
                                .max(0.01);
                            if want("Quadrant", modes.quadrant) {
                                let (sa, sweep) = if short_ty == "Arc" {
                                    let s = snap_doc.read(item.entity.clone()).field("StartAngle").number(0.0).rem_euclid(360.0);
                                    let e = snap_doc.read(item.entity.clone()).field("EndAngle").number(360.0).rem_euclid(360.0);
                                    let mut sw = (e - s).rem_euclid(360.0);
                                    if sw < 1e-4 {
                                        sw = 360.0;
                                    }
                                    (s, sw)
                                } else {
                                    (0.0, 360.0)
                                };
                                for q_deg in [0.0_f64, 90.0, 180.0, 270.0] {
                                    let rel = (q_deg - sa).rem_euclid(360.0);
                                    if short_ty == "Circle" || rel <= sweep + 1e-3 {
                                        let rad = q_deg.to_radians();
                                        let q = Vec3::new(ctr.x + r * rad.cos(), ctr.y + r * rad.sin(), ctr.z);
                                        consider((q - world).length(), "Quadrant", q);
                                    }
                                }
                            }
                            if want("Tangent", modes.tangent) {
                                if let Some(a) = anchor {
                                    let d_vec = a - ctr;
                                    let d_len = d_vec.length();
                                    if d_len > r + 1e-4 {
                                        let base_ang = d_vec.y.atan2(d_vec.x);
                                        let alpha = (r / d_len).acos();
                                        for sign in [-1.0, 1.0] {
                                            let t_ang = base_ang + sign * alpha;
                                            let t_pt = Vec3::new(
                                                ctr.x + r * t_ang.cos(),
                                                ctr.y + r * t_ang.sin(),
                                                ctr.z,
                                            );
                                            consider((t_pt - world).length(), "Tangent", t_pt);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if !item.bounds.is_empty() && !bounds_intersects(item.bounds, aperture_bounds) {
                    continue;
                }
                for c in item.contours.iter().chain(item.strokes.iter()) {
                    if want("Endpoint", modes.endpoint) {
                        for &pt in &c.points {
                            consider((pt - world).length(), "Endpoint", pt);
                        }
                    }
                    for win in c.points.windows(2) {
                        let seg_b = Bounds2 {
                            min_x: win[0].x.min(win[1].x),
                            min_y: win[0].y.min(win[1].y),
                            max_x: win[0].x.max(win[1].x),
                            max_y: win[0].y.max(win[1].y),
                        };
                        if bounds_intersects(seg_b, aperture_bounds) && all_segments.len() < 160 {
                            all_segments.push((win[0], win[1]));
                        }
                        if want("Midpoint", modes.midpoint) {
                            let mid = (win[0] + win[1]) * 0.5;
                            consider((mid - world).length(), "Midpoint", mid);
                        }
                        if want("Nearest", modes.nearest) {
                            let near = closest_point_on_segment_2d(world, win[0], win[1]);
                            consider((near - world).length() + tol_world * 0.35, "Nearest", near);
                        }
                        if want("Perpendicular", modes.perpendicular) {
                            if let Some(a) = anchor {
                                let foot = closest_point_on_segment_2d(a, win[0], win[1]);
                                consider((foot - world).length(), "Perpendicular", foot);
                            }
                        }
                    }
                }
                if !item.bounds.is_empty()
                    && matches!(short_ty, "Insert" | "Text" | "MText" | "Point")
                    && want("Insertion", modes.insertion)
                {
                    let ins = snap_doc
                        .read(item.entity.clone())
                        .field("Position")
                        .vector(Vec3::xy(item.bounds.min_x, item.bounds.min_y));
                    consider((ins - world).length(), "Insertion", ins);
                }
            }
            if want("Intersection", modes.intersection) && all_segments.len() >= 2 {
                let lim = all_segments.len().min(160);
                for i in 0..lim {
                    for j in (i + 1)..lim {
                        if let Some(ip) = segment_intersection_2d(
                            all_segments[i].0,
                            all_segments[i].1,
                            all_segments[j].0,
                            all_segments[j].1,
                        ) {
                            consider((ip - world).length(), "Intersection", ip);
                        }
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

        // 2b. OTRACK acquisition & alignment snap to hovered OSNAP points or last tool point
        self.polar_guide_world = None;
        if self.aids.otrack {
            if let Some(hit) = self.active_snap {
                let already = self
                    .otrack_points
                    .iter()
                    .any(|p| (*p - hit.world).length() < 1e-3);
                if !already {
                    if self.otrack_points.len() >= 4 {
                        self.otrack_points.remove(0);
                    }
                    self.otrack_points.push(hit.world);
                }
            } else if self.active_tool != ActiveTool::Select || self.dragging_grip.is_some() {
                let vp = self.active_doc().viewport;
                let mut candidates = self.otrack_points.clone();
                if let Some(&last) = self.tool_points.last() {
                    candidates.push(last);
                }
                if let Some((_, _, orig)) = self.dragging_grip {
                    candidates.push(orig);
                }
                for anchor in candidates {
                    let a_scr = vp.world_to_screen(anchor);
                    if (screen_y - a_scr.y).abs() < 8.0 {
                        world.y = anchor.y;
                    }
                    if (screen_x - a_scr.x).abs() < 8.0 {
                        world.x = anchor.x;
                    }
                }
            }
        } else if !self.otrack_points.is_empty() {
            self.otrack_points.clear();
        }

        // 3. Ortho or Polar constraint relative to last tool point or active grip origin
        let constraint_anchor = self
            .tool_points
            .last()
            .copied()
            .or_else(|| self.dragging_grip.as_ref().map(|(_, _, orig)| *orig));
        if let Some(anchor) = constraint_anchor {
            let before_constraint = world;
            let delta = world - anchor;
            if self.aids.ortho {
                let (deg, len) = if delta.x.abs() >= delta.y.abs() {
                    world.y = anchor.y;
                    let deg = if delta.x >= 0.0 { 0.0 } else { 180.0 };
                    (deg, delta.x.abs())
                } else {
                    world.x = anchor.x;
                    let deg = if delta.y >= 0.0 { 90.0 } else { 270.0 };
                    (deg, delta.y.abs())
                };
                if len > 1e-4 {
                    self.polar_guide_world = Some((anchor, world, deg, len));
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
                        let deg = snapped_ang.to_degrees().rem_euclid(360.0);
                        self.polar_guide_world = Some((anchor, world, deg, len));
                    }
                }
            }
            // Clear stale OSNAP badge if Ortho/Polar moved the point away from the snapped target
            if (world - before_constraint).length() > 1e-4 {
                self.active_snap = None;
            }
        }

        world
    }

    // -------------------------------------------------------------------------
    // Pointer & Keyboard Interaction
    // -------------------------------------------------------------------------

    pub fn is_panning(&self) -> bool {
        self.pan_anchor.is_some()
    }

    pub fn is_awaiting_pick_object(&self) -> bool {
        match self.active_tool {
            ActiveTool::Trim
            | ActiveTool::Extend
            | ActiveTool::Fillet
            | ActiveTool::Chamfer
            | ActiveTool::Break
            | ActiveTool::BreakAtPoint
            | ActiveTool::Offset => true,
            ActiveTool::Move
            | ActiveTool::Copy
            | ActiveTool::Stretch
            | ActiveTool::Rotate
            | ActiveTool::Scale
            | ActiveTool::Mirror
            | ActiveTool::ArrayRect
            | ActiveTool::ArrayPolar => {
                self.active_doc().studio.selection.is_empty() && self.tool_points.is_empty()
            }
            _ => false,
        }
    }

    pub fn pointer_leave(&mut self) {
        self.cursor_screen = None;
        self.active_snap = None;
        self.hover_highlight_entity = None;
        self.hover_overlap_count = 0;
    }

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
            self.hover_highlight_entity = None;
            self.hover_overlap_count = 0;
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
            self.hover_highlight_entity = None;
            self.hover_overlap_count = 0;
            return;
        }

        // Skip the 9-mode OSNAP scan when idle in Select with no grip drag or active pick prompt.
        let idle_select = self.active_tool == ActiveTool::Select
            && self.dragging_grip.is_none()
            && !self.copy_base_pending
            && !self.paste_clip_pending
            && self.pending_sysvar_prompt.is_none()
            && self.pending_tool_option_prompt.is_none()
            && self.one_shot_osnap.is_none()
            && self.tool_points.is_empty()
            && !self.is_awaiting_pick_object();
        if idle_select {
            self.cursor_world = self
                .active_doc()
                .viewport
                .screen_to_world(Vec3::xy(screen_x, screen_y));
            self.active_snap = None;
            self.polar_guide_world = None;
        } else {
            let world = self.resolve_world_point(screen_x, screen_y);
            self.cursor_world = world;
        }

        // Live hover entity highlight, rollover tooltip target & selection-cycling overlap badge
        if (self.active_tool == ActiveTool::Select || self.is_awaiting_pick_object())
            && self.dragging_grip.is_none()
            && self.selection_cycling_popup.is_none()
        {
            let pick_px = (self.pickbox_size as f64).clamp(4.0, 24.0) + 1.0;
            let hits = self.hit_test_entities(screen_x, screen_y, pick_px);
            self.hover_overlap_count = hits.len();
            self.hover_highlight_entity = hits.into_iter().next();
        } else if self.selection_cycling_popup.is_none() {
            self.hover_highlight_entity = None;
            self.hover_overlap_count = 0;
        }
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

        // Right-click -> open context menu (both idle & active tool; UI offers Enter/Cancel/Options when active)
        if button == CadMouseButton::Right {
            self.selection_cycling_popup = None;
            if self.active_tool == ActiveTool::Select
                && self.active_doc().studio.selection.is_empty()
            {
                let hits = self.hit_test_entities(screen_x, screen_y, 8.0);
                if let Some(first) = hits.into_iter().next() {
                    self.active_doc_mut().studio.selection = vec![first];
                }
            }
            self.context_menu_pos = Some((screen_x, screen_y));
            return;
        }

        if button != CadMouseButton::Left {
            return;
        }
        self.context_menu_pos = None;
        self.selection_cycling_popup = None;

        // Pending COPYBASE or PASTECLIP point pick
        if self.copy_base_pending {
            let world = self.resolve_world_point(screen_x, screen_y);
            self.copy_base_pending = false;
            self.copy_selection_to_clipboard(Some(world));
            return;
        }
        if self.paste_clip_pending {
            let world = self.resolve_world_point(screen_x, screen_y);
            self.paste_clip_pending = false;
            self.paste_clipboard_at(world);
            return;
        }

        if self.active_tool == ActiveTool::ZoomWindow {
            self.save_prev_viewport_state();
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
                self.grip_edit_mode = GripEditMode::Stretch;
                self.dragging_grip = Some((oid, grip_idx, grip_world));
                return;
            }
            // Hit-test entities at click point
            let pick_px = (self.pickbox_size as f64).clamp(4.0, 24.0) + 2.0;
            let hits = self.hit_test_entities(screen_x, screen_y, pick_px);
            if !hits.is_empty() {
                self.selection_cycle_candidates = hits.clone();
                self.selection_cycle_index = 0;
                if self.aids.selection_cycling && hits.len() > 1 && !shift {
                    let snap = self.active_doc().studio.current_snapshot();
                    let rows: Vec<SelectionCandidateRow> = hits
                        .iter()
                        .take(8)
                        .map(|id| {
                            let (ty, layer) = snap
                                .objects
                                .get(id)
                                .map(|o| {
                                    (
                                        o.short_type().to_string(),
                                        snap.read(id.clone()).field("Layer").text().to_string(),
                                    )
                                })
                                .unwrap_or_else(|| ("Entity".to_string(), "0".to_string()));
                            SelectionCandidateRow {
                                id: id.clone(),
                                short_type: ty,
                                layer,
                            }
                        })
                        .collect();
                    self.selection_cycling_popup = Some(((screen_x, screen_y), rows));
                }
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

        // Interactive 2-line pick for FILLET and CHAMFER
        if matches!(self.active_tool, ActiveTool::Fillet | ActiveTool::Chamfer)
            && self.active_doc().studio.selection.len() < 2
        {
            let hits = self.hit_test_entities(screen_x, screen_y, 8.0);
            if let Some(chosen) = hits.into_iter().next() {
                let already = self.active_doc().studio.selection.contains(&chosen);
                if !already {
                    self.active_doc_mut().studio.selection.push(chosen);
                }
                let count = self.active_doc().studio.selection.len();
                if count >= 2 {
                    if self.active_tool == ActiveTool::Fillet {
                        self.fillet_selection(self.aids.fillet_radius);
                    } else {
                        self.chamfer_selection(self.aids.chamfer_dist1, self.aids.chamfer_dist2);
                    }
                    self.active_doc_mut().studio.selection.clear();
                } else {
                    self.log_info(format!(
                        "{}: selected first line — click second line.",
                        self.active_tool.name()
                    ));
                }
                return;
            }
        }

        // Verb-Noun selection: when a selection-requiring Modify command starts with empty selection,
        // clicking an entity selects it (or starts a marquee) before picking base/target points.
        let needs_selection_first = matches!(
            self.active_tool,
            ActiveTool::Move
                | ActiveTool::Copy
                | ActiveTool::Rotate
                | ActiveTool::Scale
                | ActiveTool::Mirror
                | ActiveTool::Offset
                | ActiveTool::Break
                | ActiveTool::BreakAtPoint
                | ActiveTool::ArrayRect
                | ActiveTool::ArrayPolar
        ) && self.active_doc().studio.selection.is_empty()
            && self.tool_points.is_empty();
        if needs_selection_first {
            let hits = self.hit_test_entities(screen_x, screen_y, 8.0);
            if let Some(chosen) = hits.into_iter().next() {
                self.active_doc_mut().studio.selection = vec![chosen];
                self.log_info(format!(
                    "Selected 1 object for {} — specify next point.",
                    self.active_tool.name()
                ));
            } else {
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
        self.one_shot_osnap = None;
        self.cursor_world = world;
        self.submit_tool_point(world);
    }

    pub fn pointer_up(&mut self, screen_x: f64, screen_y: f64, button: CadMouseButton) {
        self.pointer_up_with_mods(screen_x, screen_y, button, false);
    }

    pub fn pointer_up_with_mods(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: CadMouseButton,
        shift: bool,
    ) {
        if self.pan_anchor.is_some()
            && (button == CadMouseButton::Middle || self.active_tool == ActiveTool::Pan)
        {
            self.pan_anchor = None;
            return;
        }

        if let Some((oid, grip_idx, orig_grip)) = self.dragging_grip.take() {
            let new_world = self.resolve_world_point(screen_x, screen_y);
            self.apply_grip_move(&oid, grip_idx, orig_grip, new_world);
            self.grip_edit_mode = GripEditMode::Stretch;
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
                            if !bounds_intersects(item.bounds, box_bounds) {
                                false
                            } else if item.contours.is_empty() && item.strokes.is_empty() {
                                true
                            } else {
                                item.contours
                                    .iter()
                                    .chain(item.strokes.iter())
                                    .any(|c| {
                                        c.points.iter().any(|p| point_in_bounds(*p, box_bounds))
                                            || c.points.windows(2).any(|w| {
                                                segment_intersects_bounds(w[0], w[1], box_bounds)
                                            })
                                    })
                            }
                        } else {
                            bounds_contains(box_bounds, item.bounds)
                        };
                        if matched && !selected.contains(&item.entity) {
                            selected.push(item.entity.clone());
                        }
                    }
                    let count = selected.len();
                    if shift {
                        // Standard CAD Shift+Marquee removes matched entities from current selection
                        let cur = &mut self.active_doc_mut().studio.selection;
                        let mut removed = 0usize;
                        for id in &selected {
                            if let Some(pos) = cur.iter().position(|existing| existing == id) {
                                cur.remove(pos);
                                removed += 1;
                            }
                        }
                        if removed > 0 {
                            self.log_info(format!("Deselected {removed} object(s)."));
                        }
                    } else {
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
    }

    pub fn pointer_wheel(&mut self, screen_x: f64, screen_y: f64, delta_y: f64) {
        if !delta_y.is_finite() || delta_y.abs() < 1e-6 {
            return;
        }
        let factor = 1.18_f64.powf(delta_y.clamp(-3.0, 3.0));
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
            ("a" | "A", true, false) => {
                self.select_all_visible();
                true
            }
            ("c" | "C", true, false) => {
                self.copy_selection_to_clipboard(None);
                true
            }
            ("c" | "C", true, true) => {
                self.dispatch_catalog_target("COPYBASE", "");
                true
            }
            ("x" | "X", true, false) => {
                self.cut_selection_to_clipboard();
                true
            }
            ("v" | "V", true, false) => {
                self.dispatch_catalog_target("PASTECLIP", "");
                true
            }
            ("Space", false, false) if self.dragging_grip.is_some() => {
                self.cycle_grip_edit_mode();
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
                if self.aids.ortho {
                    self.aids.polar = false;
                }
                self.log_info(format!("ORTHO {}", if self.aids.ortho { "ON" } else { "OFF" }));
                true
            }
            ("F9", false, false) => {
                self.aids.snap = !self.aids.snap;
                self.log_info(format!("SNAP {}", if self.aids.snap { "ON" } else { "OFF" }));
                true
            }
            ("F10", false, false) => {
                self.aids.polar = !self.aids.polar;
                if self.aids.polar {
                    self.aids.ortho = false;
                }
                self.log_info(format!("POLAR {}", if self.aids.polar { "ON" } else { "OFF" }));
                true
            }
            ("F11", false, false) => {
                self.aids.otrack = !self.aids.otrack;
                self.log_info(format!("OTRACK {}", if self.aids.otrack { "ON" } else { "OFF" }));
                true
            }
            ("F12", false, false) => {
                self.aids.dynamic_input = !self.aids.dynamic_input;
                self.log_info(format!("DYN {}", if self.aids.dynamic_input { "ON" } else { "OFF" }));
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
        let snap = self.active_doc().studio.current_snapshot();
        let erased_backup: Vec<ShadowObject> = ids
            .iter()
            .filter_map(|id| snap.objects.get(id).map(|o| (**o).clone()))
            .collect();
        let count = ids.len();
        if self.active_doc_mut().commit_patch_ops(Vec::new(), ids) {
            self.last_erased_objects = erased_backup;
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
            ActiveTool::Spline if self.tool_points.len() >= 2 => {
                let pts = std::mem::take(&mut self.tool_points);
                self.commit_spline_fit(&pts);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::HatchPoly if self.tool_points.len() >= 3 => {
                let pts = std::mem::take(&mut self.tool_points);
                self.commit_hatch_polygon(&pts);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::MeasureArea if self.tool_points.len() >= 3 => {
                let pts = std::mem::take(&mut self.tool_points);
                let (area, perim) = polygon_area_and_perimeter(&pts);
                self.log_info(format!("AREA = {area:.4}, Perimeter = {perim:.4}"));
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::Line | ActiveTool::Point => {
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
        self.otrack_points.clear();
        if self.readonly_snapshot_rev.is_some()
            && !matches!(
                self.active_tool,
                ActiveTool::Select
                    | ActiveTool::Pan
                    | ActiveTool::ZoomWindow
                    | ActiveTool::MeasureDistance
                    | ActiveTool::MeasureArea
            )
        {
            self.log_error("Viewing a retained read-only snapshot. Return to Live document to edit.");
            self.active_tool = ActiveTool::Select;
            return;
        }
        match self.active_tool {
            ActiveTool::Line => {
                if let Some(&prev) = self.tool_points.last() {
                    let id = self.commit_line(prev, pt);
                    self.line_committed_ids.push(id);
                }
                self.tool_points.push(pt);
            }
            ActiveTool::Polyline | ActiveTool::Spline | ActiveTool::HatchPoly => {
                self.tool_points.push(pt);
            }
            ActiveTool::Point => {
                self.commit_point(pt);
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
            ActiveTool::Polygon => {
                if let Some(&center) = self.tool_points.first() {
                    let radius = (pt - center).length().max(0.5);
                    let start_ang = (pt.y - center.y).atan2(pt.x - center.x);
                    let sides = self.aids.polygon_sides.clamp(3, 64);
                    let mut verts = Vec::with_capacity(sides);
                    for i in 0..sides {
                        let a = start_ang + (i as f64) * std::f64::consts::TAU / (sides as f64);
                        verts.push(Vec3::new(
                            center.x + radius * a.cos(),
                            center.y + radius * a.sin(),
                            center.z,
                        ));
                    }
                    self.commit_polyline(&verts, true);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Circle => {
                if let Some(&center) = self.tool_points.first() {
                    let dist = (pt - center).length().max(0.1);
                    let radius = if self.circle_diameter_mode {
                        (dist * 0.5).max(0.1)
                    } else {
                        dist
                    };
                    self.commit_circle(center, radius);
                    self.tool_points.clear();
                    self.circle_diameter_mode = false;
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
                let h = self.aids.text_height.max(0.5);
                self.commit_text(pt, &text, h, false);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::MText => {
                let text = self.pending_text.clone();
                let h = self.aids.text_height.max(0.5);
                self.commit_text(pt, &text, h, true);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::DimLinear => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (p1, p2, loc) = (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    let mid = (p1 + p2) * 0.5;
                    let horiz = (loc.y - mid.y).abs() >= (loc.x - mid.x).abs();
                    if horiz {
                        let dist = (p2.x - p1.x).abs();
                        let d1 = Vec3::new(p1.x, loc.y, p1.z);
                        let d2 = Vec3::new(p2.x, loc.y, p2.z);
                        self.commit_dimension_linear_visual(p1, p2, d1, d2, &format!("{dist:.2}"));
                    } else {
                        let dist = (p2.y - p1.y).abs();
                        let d1 = Vec3::new(loc.x, p1.y, p1.z);
                        let d2 = Vec3::new(loc.x, p2.y, p2.z);
                        self.commit_dimension_linear_visual(p1, p2, d1, d2, &format!("{dist:.2}"));
                    }
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::DimAligned => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (p1, p2, loc) = (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    let dist = (p2 - p1).length();
                    self.commit_dimension_visual(p1, p2, loc, &format!("{dist:.2}"));
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::DimAngular => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 3 {
                    let (v, p1, p2) = (self.tool_points[0], self.tool_points[1], self.tool_points[2]);
                    let a1 = (p1.y - v.y).atan2(p1.x - v.x);
                    let a2 = (p2.y - v.y).atan2(p2.x - v.x);
                    let mut deg = (a2 - a1).to_degrees().abs();
                    if deg > 180.0 {
                        deg = 360.0 - deg;
                    }
                    let mid = v + ((p1 - v).normalized() + (p2 - v).normalized()).normalized()
                        * ((p1 - v).length().min((p2 - v).length()) * 0.6).max(4.0);
                    self.commit_line(v, p1);
                    self.commit_line(v, p2);
                    self.commit_text(mid, &format!("{deg:.1}°"), self.aids.text_height.max(2.5), false);
                    self.log_info(format!("Created angular dimension {deg:.2}°."));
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
                let pat = self.aids.hatch_pattern.clone();
                let sc = self.aids.hatch_scale;
                let ang = self.aids.hatch_angle_deg;
                let boundary_id = self.active_doc().studio.selection.first().cloned();
                let mut props = self.base_entity_props();
                props.insert("PatternName".into(), ShadowValue::from_string(&pat));
                props.insert("PatternScale".into(), ShadowValue::from_f64(sc));
                props.insert("PatternAngle".into(), ShadowValue::from_f64(ang));
                props.insert("PickPoint".into(), ShadowValue::from_vec3(pt, false));
                if let Some(bid) = boundary_id {
                    props.insert("BoundaryId".into(), ShadowValue::from_string(bid.as_str()));
                }
                let id = self.commit_entity("Create Hatch", "netDxf.Entities.Hatch", props);
                self.log_info(format!(
                    "Created {pat} hatch (scale={sc:.2}, angle={ang:.1}°, {}).",
                    id.as_str()
                ));
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::InsertBlock => {
                let name = self
                    .pending_block_name
                    .clone()
                    .or_else(|| self.active_doc().studio.blocks().into_iter().next())
                    .unwrap_or_else(|| "Block1".to_string());
                let sc = self.aids.insert_scale;
                let rot = self.aids.insert_rotation_deg;
                self.insert_block_at(&name, pt, sc, rot);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::InsertSymbol => {
                let sym = self
                    .pending_symbol_id
                    .clone()
                    .unwrap_or_else(|| "pid.valve.gate".to_string());
                self.insert_symbol_at_transformed(&sym, pt, self.aids.insert_scale, self.aids.insert_rotation_deg);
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
                    // Stay in Copy mode with the same base point for rapid multiple copies (Esc/Enter exits)
                } else {
                    self.tool_points.push(pt);
                }
            }
            ActiveTool::Stretch => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 4 {
                    let (w0, w1, base, dest) = (
                        self.tool_points[0],
                        self.tool_points[1],
                        self.tool_points[2],
                        self.tool_points[3],
                    );
                    self.stretch_window(w0, w1, dest - base);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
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
                    let ref_dist = self.compute_scale_reference_distance(base);
                    let factor = ((pt - base).length() / ref_dist).clamp(0.05, 50.0);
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
                let dist = if self.offset_distance < 0.0 {
                    // Through mode: compute perpendicular distance from selected entity to clicked point
                    self.compute_through_offset_distance(pt).max(0.1)
                } else if let Some(&p0) = self.tool_points.first() {
                    (pt - p0).length().max(0.1)
                } else {
                    self.offset_distance.max(0.1)
                };
                self.offset_selection_toward(dist, Some(pt));
                self.tool_points.clear();
                // Keep Offset active for repeated offsets until Esc/Enter
            }
            ActiveTool::Trim => {
                self.trim_at_point(pt);
                // Keep Trim active for rapid multi-segment trimming until Esc/Enter
            }
            ActiveTool::Extend => {
                self.extend_at_point(pt);
                // Keep Extend active for rapid multi-segment extending until Esc/Enter
            }
            ActiveTool::Fillet => {
                self.fillet_selection(self.aids.fillet_radius);
                // Keep Fillet active until Esc/Enter
            }
            ActiveTool::Chamfer => {
                self.chamfer_selection(self.aids.chamfer_dist1, self.aids.chamfer_dist2);
                // Keep Chamfer active until Esc/Enter
            }
            ActiveTool::Break => {
                self.tool_points.push(pt);
                if self.tool_points.len() == 2 {
                    let (p1, p2) = (self.tool_points[0], self.tool_points[1]);
                    self.break_selection(p1, p2);
                    self.tool_points.clear();
                    self.active_tool = ActiveTool::Select;
                }
            }
            ActiveTool::BreakAtPoint => {
                self.break_selection(pt, pt);
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::ArrayRect => {
                self.array_rect_selection(
                    self.aids.array_rows,
                    self.aids.array_cols,
                    self.aids.array_dx,
                    self.aids.array_dy,
                );
                self.active_tool = ActiveTool::Select;
            }
            ActiveTool::ArrayPolar => {
                self.array_polar_selection(pt, self.aids.array_polar_count);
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

    pub(crate) fn base_entity_props(&self) -> BTreeMap<String, ShadowValue> {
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

    pub(crate) fn commit_entity(&mut self, _label: &str, type_name: &str, props: BTreeMap<String, ShadowValue>) -> ObjectId {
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
        let a2 = (p2.y - center.y).atan2(p2.x - center.x).to_degrees().rem_euclid(360.0);
        let a3 = (p3.y - center.y).atan2(p3.x - center.x).to_degrees().rem_euclid(360.0);
        // DXF Arcs sweep CCW from StartAngle to EndAngle; swap when p2 lies on the CW side
        let span_ccw = (a3 - a1).rem_euclid(360.0);
        let mid_ccw = (a2 - a1).rem_euclid(360.0);
        let (start_ang, end_ang) = if mid_ccw <= span_ccw {
            (a1, a3)
        } else {
            (a3, a1)
        };
        let mut props = self.base_entity_props();
        props.insert("Center".into(), ShadowValue::from_vec3(center, false));
        props.insert("Radius".into(), ShadowValue::from_f64(radius.max(0.1)));
        props.insert("StartAngle".into(), ShadowValue::from_f64(start_ang));
        props.insert("EndAngle".into(), ShadowValue::from_f64(end_ang));
        let id = self.commit_entity("Draw Arc", "netDxf.Entities.Arc", props);
        self.log_info(format!("Created Arc r={radius:.2} ({start_ang:.1}°..{end_ang:.1}°)"));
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
        props.insert(
            "Rotation".into(),
            ShadowValue::from_f64(self.aids.text_rotation_deg),
        );
        let ty = if multiline {
            "netDxf.Entities.MText"
        } else {
            "netDxf.Entities.Text"
        };
        let id = self.commit_entity("Place Text", ty, props);
        self.log_info(format!(
            "Placed text '{value}' at ({:.2},{:.2}) rot {:.1}°.",
            pos.x, pos.y, self.aids.text_rotation_deg
        ));
        id
    }

    fn commit_dimension_linear_visual(&mut self, p1: Vec3, p2: Vec3, d1: Vec3, d2: Vec3, label: &str) {
        let dir = (d2 - d1).normalized();
        let perp = if dir.length() > 1e-6 {
            Vec3::new(-dir.y, dir.x, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let make_line = |ctrl: &StudioController, suffix: &str, a: Vec3, b: Vec3| {
            let mut props = ctrl.base_entity_props();
            props.insert("StartPoint".into(), ShadowValue::from_vec3(a, false));
            props.insert("EndPoint".into(), ShadowValue::from_vec3(b, false));
            let mut obj = ShadowObject::new(
                ObjectId::new(format!(
                    "O:Entity:DimLine:{}:{}",
                    ctrl.active_doc().studio.current_snapshot().revision + 1,
                    suffix
                )),
                "netDxf.Entities.Line",
            );
            obj.kind = ShadowObjectKind::ENTITY;
            obj.properties = props;
            obj
        };
        let mut tprops = self.base_entity_props();
        tprops.insert("Value".into(), ShadowValue::from_string(label));
        tprops.insert(
            "Position".into(),
            ShadowValue::from_vec3((d1 + d2) * 0.5 + perp * 2.0, false),
        );
        tprops.insert("Height".into(), ShadowValue::from_f64(3.0));
        tprops.insert("Rotation".into(), ShadowValue::from_f64(0.0));
        let mut tobj = ShadowObject::new(
            ObjectId::new(format!(
                "O:Entity:DimText:{}",
                self.active_doc().studio.current_snapshot().revision + 1
            )),
            "netDxf.Entities.Text",
        );
        tobj.kind = ShadowObjectKind::ENTITY;
        tobj.properties = tprops;

        let ops = vec![
            make_line(self, "ext1", p1, d1),
            make_line(self, "ext2", p2, d2),
            make_line(self, "dim", d1, d2),
            tobj,
        ];
        let _ = self.active_doc_mut().commit_patch_ops(ops, Vec::new());
        self.log_info(format!("Created linear dimension '{label}'."));
    }

    fn commit_dimension_visual(&mut self, p1: Vec3, p2: Vec3, loc: Vec3, label: &str) {
        let dir = (p2 - p1).normalized();
        let perp = Vec3::new(-dir.y, dir.x, 0.0);
        let offset = Vec3::dot(loc - p1, perp);
        let d1 = p1 + perp * offset;
        let d2 = p2 + perp * offset;

        let make_line = |ctrl: &StudioController, suffix: &str, a: Vec3, b: Vec3| {
            let mut props = ctrl.base_entity_props();
            props.insert("StartPoint".into(), ShadowValue::from_vec3(a, false));
            props.insert("EndPoint".into(), ShadowValue::from_vec3(b, false));
            let mut obj = ShadowObject::new(
                ObjectId::new(format!(
                    "O:Entity:DimLine:{}:{}",
                    ctrl.active_doc().studio.current_snapshot().revision + 1,
                    suffix
                )),
                "netDxf.Entities.Line",
            );
            obj.kind = ShadowObjectKind::ENTITY;
            obj.properties = props;
            obj
        };
        let mut tprops = self.base_entity_props();
        tprops.insert("Value".into(), ShadowValue::from_string(label));
        tprops.insert(
            "Position".into(),
            ShadowValue::from_vec3((d1 + d2) * 0.5 + perp * 2.0, false),
        );
        tprops.insert("Height".into(), ShadowValue::from_f64(3.0));
        tprops.insert("Rotation".into(), ShadowValue::from_f64(0.0));
        let mut tobj = ShadowObject::new(
            ObjectId::new(format!(
                "O:Entity:DimText:{}",
                self.active_doc().studio.current_snapshot().revision + 1
            )),
            "netDxf.Entities.Text",
        );
        tobj.kind = ShadowObjectKind::ENTITY;
        tobj.properties = tprops;

        let ops = vec![
            make_line(self, "ext1", p1, d1),
            make_line(self, "ext2", p2, d2),
            make_line(self, "dim", d1, d2),
            tobj,
        ];
        let _ = self.active_doc_mut().commit_patch_ops(ops, Vec::new());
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

    fn compute_scale_reference_distance(&mut self, pivot: Vec3) -> f64 {
        let sel: BTreeSet<ObjectId> = self.active_doc().studio.selection.iter().cloned().collect();
        let scene = self.active_doc_mut().render_scene();
        let mut max_d = 0.0_f64;
        for item in &scene.items {
            if sel.contains(&item.entity) && !item.bounds.is_empty() {
                for corner in [
                    Vec3::xy(item.bounds.min_x, item.bounds.min_y),
                    Vec3::xy(item.bounds.max_x, item.bounds.min_y),
                    Vec3::xy(item.bounds.max_x, item.bounds.max_y),
                    Vec3::xy(item.bounds.min_x, item.bounds.max_y),
                ] {
                    let d = (corner - pivot).length();
                    if d > max_d {
                        max_d = d;
                    }
                }
            }
        }
        if max_d > 1e-3 {
            max_d
        } else {
            10.0
        }
    }

    fn compute_through_offset_distance(&self, side_pt: Vec3) -> f64 {
        let Some(first_id) = self.active_doc().studio.selection.first() else {
            return 5.0;
        };
        let snap = self.active_doc().studio.current_snapshot();
        let Some(obj) = snap.objects.get(first_id) else {
            return 5.0;
        };
        match obj.short_type() {
            "Line" => {
                if let (Some(a), Some(b)) = (
                    read_vec3(&obj.properties, "StartPoint"),
                    read_vec3(&obj.properties, "EndPoint"),
                ) {
                    let dir = (b - a).normalized();
                    let perp = Vec3::new(-dir.y, dir.x, 0.0);
                    return Vec3::dot(side_pt - a, perp).abs().max(0.1);
                }
            }
            "Circle" | "Arc" => {
                if let Some(ctr) = read_vec3(&obj.properties, "Center") {
                    let r = snap.read(first_id.clone()).field("Radius").number(1.0);
                    return ((side_pt - ctr).length() - r).abs().max(0.1);
                }
            }
            _ => {}
        }
        5.0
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
        let mirr_text = self.mirr_text;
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
                mirror_object_properties(&mut mirrored.properties, p1, dir, mirr_text);
                upserts.push(mirrored);
            }
        }
        if self.active_doc_mut().commit_patch_ops(upserts, Vec::new()) {
            self.log_info(format!("Mirrored {} object(s).", ids.len()));
        }
    }

    fn apply_grip_move(&mut self, oid: &ObjectId, grip_idx: usize, orig_grip: Vec3, new_pos: Vec3) {
        let snap = self.active_doc().studio.current_snapshot();
        let Some(orig) = snap.objects.get(oid) else {
            return;
        };
        let mut updated = (**orig).clone();
        match self.grip_edit_mode {
            GripEditMode::Move => {
                translate_object_properties(&mut updated.properties, new_pos - orig_grip);
                if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
                    self.log_info(format!(
                        "Grip MOVE {} -> ({:.2}, {:.2}).",
                        oid.as_str(),
                        new_pos.x,
                        new_pos.y
                    ));
                }
                return;
            }
            GripEditMode::Rotate => {
                let d = new_pos - orig_grip;
                if d.length() > 1e-4 {
                    let ang = d.y.atan2(d.x);
                    let (sa, ca) = ang.sin_cos();
                    affine_transform_object_properties(&mut updated.properties, orig_grip, ca, sa, 1.0);
                    if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
                        self.log_info(format!(
                            "Grip ROTATE {} by {:.1}°.",
                            oid.as_str(),
                            ang.to_degrees()
                        ));
                    }
                }
                return;
            }
            GripEditMode::Scale => {
                let ref_dist = self.compute_scale_reference_distance(orig_grip);
                let factor = ((new_pos - orig_grip).length() / ref_dist).clamp(0.05, 50.0);
                affine_transform_object_properties(&mut updated.properties, orig_grip, 1.0, 0.0, factor);
                if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
                    self.log_info(format!("Grip SCALE {} x{factor:.2}.", oid.as_str()));
                }
                return;
            }
            GripEditMode::Mirror => {
                let dir = (new_pos - orig_grip).normalized();
                if dir.length() > 1e-6 {
                    mirror_object_properties(&mut updated.properties, orig_grip, dir, self.mirr_text);
                    if self.active_doc_mut().commit_patch_ops(vec![updated], Vec::new()) {
                        self.log_info(format!("Grip MIRROR {}.", oid.as_str()));
                    }
                }
                return;
            }
            GripEditMode::Stretch => {}
        }
        match orig.short_type() {
            "Line" => {
                let s = read_vec3(&updated.properties, "StartPoint").unwrap_or(Vec3::ZERO);
                let e = read_vec3(&updated.properties, "EndPoint").unwrap_or(Vec3::ZERO);
                match grip_idx {
                    0 => {
                        updated
                            .properties
                            .insert("StartPoint".into(), ShadowValue::from_vec3(new_pos, false));
                    }
                    1 => {
                        // Midpoint grip translates the entire Line preserving length and angle
                        let mid = (s + e) * 0.5;
                        let delta = new_pos - mid;
                        updated
                            .properties
                            .insert("StartPoint".into(), ShadowValue::from_vec3(s + delta, false));
                        updated
                            .properties
                            .insert("EndPoint".into(), ShadowValue::from_vec3(e + delta, false));
                    }
                    _ => {
                        updated
                            .properties
                            .insert("EndPoint".into(), ShadowValue::from_vec3(new_pos, false));
                    }
                }
            }
            "Polyline2D" | "LwPolyline" => {
                if let Some(ShadowValue::Sequence(seq)) = updated.properties.get_mut("Vertexes") {
                    if let Some(ShadowValue::Structure(st)) = seq.items.get_mut(grip_idx) {
                        st.fields.insert(
                            "Position".into(),
                            ShadowValue::from_vec3(Vec3::xy(new_pos.x, new_pos.y), true),
                        );
                    } else {
                        return;
                    }
                } else {
                    return;
                }
            }
            "Polyline3D" => {
                if let Some(ShadowValue::Sequence(seq)) = updated.properties.get_mut("Vertexes") {
                    if let Some(item) = seq.items.get_mut(grip_idx) {
                        match item {
                            ShadowValue::Structure(st) if st.fields.contains_key("Position") => {
                                st.fields.insert(
                                    "Position".into(),
                                    ShadowValue::from_vec3(new_pos, false),
                                );
                            }
                            _ => {
                                *item = ShadowValue::from_vec3(new_pos, false);
                            }
                        }
                    } else {
                        return;
                    }
                } else {
                    return;
                }
            }
            "Circle" => {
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
            "Arc" => {
                let ctr = read_vec3(&updated.properties, "Center").unwrap_or(Vec3::ZERO);
                match grip_idx {
                    0 => {
                        updated
                            .properties
                            .insert("Center".into(), ShadowValue::from_vec3(new_pos, false));
                    }
                    1 => {
                        let r = (new_pos - ctr).length().max(0.1);
                        let deg = (new_pos.y - ctr.y).atan2(new_pos.x - ctr.x).to_degrees().rem_euclid(360.0);
                        updated.properties.insert("Radius".into(), ShadowValue::from_f64(r));
                        updated.properties.insert("StartAngle".into(), ShadowValue::from_f64(deg));
                    }
                    2 => {
                        let r = (new_pos - ctr).length().max(0.1);
                        updated.properties.insert("Radius".into(), ShadowValue::from_f64(r));
                    }
                    _ => {
                        let r = (new_pos - ctr).length().max(0.1);
                        let deg = (new_pos.y - ctr.y).atan2(new_pos.x - ctr.x).to_degrees().rem_euclid(360.0);
                        updated.properties.insert("Radius".into(), ShadowValue::from_f64(r));
                        updated.properties.insert("EndAngle".into(), ShadowValue::from_f64(deg));
                    }
                }
            }
            "Ellipse" => {
                let ctr = read_vec3(&updated.properties, "Center").unwrap_or(Vec3::ZERO);
                match grip_idx {
                    0 => {
                        updated
                            .properties
                            .insert("Center".into(), ShadowValue::from_vec3(new_pos, false));
                    }
                    1 | 2 => {
                        let maj = ((new_pos - ctr).length() * 2.0).max(0.2);
                        let rot = (new_pos.y - ctr.y).atan2(new_pos.x - ctr.x).to_degrees();
                        updated.properties.insert("MajorAxis".into(), ShadowValue::from_f64(maj));
                        updated.properties.insert("Rotation".into(), ShadowValue::from_f64(rot));
                    }
                    _ => {
                        let min = ((new_pos - ctr).length() * 2.0).max(0.2);
                        updated.properties.insert("MinorAxis".into(), ShadowValue::from_f64(min));
                    }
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
    // CAD Command Line Execution & Recent Commands / Layout CRUD
    // -------------------------------------------------------------------------

    /// Returns deduplicated MRU executed CAD commands (most recent first),
    /// filtering out bare coordinates, numbers, and single-letter sub-options.
    pub fn recent_commands(&self, limit: usize) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for cmd in self.command_input_history.iter().rev() {
            let trimmed = cmd.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('@')
                || trimmed.starts_with('#')
                || trimmed.starts_with('=')
                || trimmed.contains(',')
            {
                continue;
            }
            if StudioCommandCatalog::eval_numeric(trimmed).is_some() {
                continue;
            }
            let first = trimmed.split_whitespace().next().unwrap_or("");
            let clean_first = first.strip_prefix('\'').unwrap_or(first);
            let canonical = if let Some(entry) = StudioCommandCatalog::resolve(clean_first) {
                // Skip pure single-char suboptions that happened to be typed mid-command
                if clean_first.len() == 1
                    && matches!(clean_first.to_ascii_uppercase().as_str(), "U" | "C" | "D" | "R" | "T")
                {
                    continue;
                }
                entry.target.to_string()
            } else if let Some(sv) = crate::studio_sysvars::SysVarRegistry::lookup(clean_first) {
                sv.name.to_string()
            } else {
                continue;
            };
            if seen.insert(canonical.clone()) {
                out.push(canonical);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }

    /// Creates a new paper-space layout tab and switches to it.
    pub fn create_layout(&mut self, requested_name: Option<&str>) -> String {
        let existing = self.active_doc().studio.layouts();
        let name = if let Some(n) = requested_name.map(str::trim).filter(|s| !s.is_empty()) {
            n.to_string()
        } else {
            let mut idx = 1usize;
            loop {
                let candidate = format!("Layout{idx}");
                if !existing.iter().any(|l| l.eq_ignore_ascii_case(&candidate)) {
                    break candidate;
                }
                idx += 1;
            }
        };
        let mut obj = ShadowObject::new(
            ObjectId::new(format!("O:Layout:{name}")),
            "netDxf.Objects.Layout",
        );
        obj.kind = ShadowObjectKind::OBJECT;
        obj.properties
            .insert("Name".into(), ShadowValue::from_string(&name));
        obj.properties
            .insert("TabOrder".into(), ShadowValue::from_f64(existing.len() as f64));
        if self.active_doc_mut().commit_patch_ops(vec![obj], Vec::new()) {
            self.set_active_layout(name.clone());
            self.log_info(format!("Created layout '{name}'."));
        }
        name
    }

    /// Renames a paper-space layout (cannot rename `Model`).
    pub fn rename_layout(&mut self, old_name: &str, new_name: &str) -> bool {
        let new_clean = new_name.trim();
        if old_name.eq_ignore_ascii_case("Model") || new_clean.is_empty() {
            self.log_error("Cannot rename 'Model' layout or use an empty name.");
            return false;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let found = snap.objects.values().find(|o| {
            o.short_type() == "Layout"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(old_name)
        });
        let Some(obj) = found else {
            return false;
        };
        let mut updated = (**obj).clone();
        updated
            .properties
            .insert("Name".into(), ShadowValue::from_string(new_clean));
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(vec![updated], Vec::new());
        if ok {
            if self
                .active_doc()
                .active_layout
                .eq_ignore_ascii_case(old_name)
            {
                self.active_doc_mut().active_layout = new_clean.to_string();
            }
            self.log_info(format!("Renamed layout '{old_name}' to '{new_clean}'."));
        }
        ok
    }

    /// Deletes a paper-space layout (cannot delete `Model`).
    pub fn delete_layout(&mut self, name: &str) -> bool {
        if name.eq_ignore_ascii_case("Model") {
            self.log_error("Cannot delete the Model layout.");
            return false;
        }
        let snap = self.active_doc().studio.current_snapshot();
        let found_id = snap
            .objects
            .values()
            .find(|o| {
                o.short_type() == "Layout"
                    && snap
                        .read(o.id.clone())
                        .field("Name")
                        .text()
                        .eq_ignore_ascii_case(name)
            })
            .map(|o| o.id.clone());
        let Some(id) = found_id else {
            return false;
        };
        let ok = self
            .active_doc_mut()
            .commit_patch_ops(Vec::new(), vec![id]);
        if ok {
            if self.active_doc().active_layout.eq_ignore_ascii_case(name) {
                self.set_active_layout("Model");
            }
            self.log_info(format!("Deleted layout '{name}'."));
        }
        ok
    }

    pub fn execute_command_line(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if self.workflow_recording && !trimmed.is_empty() {
            let rev = self.active_doc().studio.current_snapshot().revision;
            self.recorded_workflow_steps.push(json!({
                "step": self.recorded_workflow_steps.len() + 1,
                "command": trimmed,
                "revision": rev,
            }));
        }
        if trimmed.is_empty() {
            if self.pending_sysvar_prompt.take().is_some() {
                self.log_info("Kept current system variable value.");
                return;
            }
            if self.pending_tool_option_prompt.take().is_some() {
                self.log_info("Kept current option value.");
                return;
            }
            if self.copy_base_pending {
                self.copy_base_pending = false;
                self.copy_selection_to_clipboard(None);
                return;
            }
            if self.paste_clip_pending {
                self.paste_clip_pending = false;
                let pt = self.cursor_world;
                self.paste_clipboard_at(pt);
                return;
            }
            if self.active_tool != ActiveTool::Select {
                self.finish_or_cancel_tool();
            } else if !self.last_command.is_empty() {
                let cmd = self.last_command.clone();
                self.execute_command_line(&cmd);
            }
            return;
        }

        if self.command_input_history.last().map(String::as_str) != Some(trimmed) {
            self.command_input_history.push(trimmed.to_string());
            if self.command_input_history.len() > 200 {
                self.command_input_history.remove(0);
            }
        }
        self.command_history_cursor = None;
        self.log_command(format!("> {trimmed}"));

        // 1. Transparent command prefix `'command` (runs without cancelling active tool or tool_points)
        if let Some(transparent_body) = trimmed.strip_prefix('\'') {
            let tbody = transparent_body.trim();
            if !tbody.is_empty() {
                self.execute_transparent_command(tbody);
            }
            return;
        }

        // 2. Pending interactive system variable value prompt
        if let Some(sv_name) = self.pending_sysvar_prompt.take() {
            match self.set_sysvar(&sv_name, trimmed) {
                Ok(msg) => self.log_info(msg),
                Err(err) => self.log_error(err),
            }
            return;
        }

        // 3. Pending interactive tool option prompt
        if let Some(opt_key) = self.pending_tool_option_prompt.take() {
            self.handle_pending_tool_option(&opt_key, trimmed);
            return;
        }

        // 4. Pending COPYBASE or PASTECLIP coordinate input
        if self.copy_base_pending {
            if let Some(ParsedCoordInput::Point(pt)) =
                StudioCommandCatalog::parse_coordinate(trimmed, Some(self.cursor_world))
            {
                self.copy_base_pending = false;
                self.copy_selection_to_clipboard(Some(pt));
                return;
            }
        }
        if self.paste_clip_pending {
            if let Some(ParsedCoordInput::Point(pt)) =
                StudioCommandCatalog::parse_coordinate(trimmed, Some(self.cursor_world))
            {
                self.paste_clip_pending = false;
                self.paste_clipboard_at(pt);
                return;
            }
        }

        // 5. Direct calculator expression `=expr` when idle
        if trimmed.starts_with('=') && self.active_tool == ActiveTool::Select {
            if let Some(val) = StudioCommandCatalog::eval_numeric(trimmed) {
                self.log_info(format!("= {val:.6}"));
            } else {
                self.log_error(format!("Invalid expression '{trimmed}'."));
            }
            return;
        }

        // 6. One-shot OSNAP override tokens (END, MID, CEN, QUA, INT, PER, NEA, INS, TAN, NONE)
        let upper = trimmed.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "END" | "MID" | "CEN" | "QUA" | "INT" | "PER" | "NEA" | "INS" | "TAN" | "NONE"
        ) && self.active_tool != ActiveTool::Select
        {
            let mode = match upper.as_str() {
                "END" => "Endpoint",
                "MID" => "Midpoint",
                "CEN" => "Center",
                "QUA" => "Quadrant",
                "INT" => "Intersection",
                "PER" => "Perpendicular",
                "NEA" => "Nearest",
                "INS" => "Insertion",
                "TAN" => "Tangent",
                _ => "NONE",
            };
            self.one_shot_osnap = Some(mode);
            self.log_info(format!("One-shot OSNAP override: {mode}"));
            return;
        }

        // 7. If a multi-point or modify tool is active, try tool-specific sub-options, coordinates, or scalar input first
        if self.active_tool != ActiveTool::Select {
            // LINE Close(C)
            if (upper == "C" || upper == "CLOSE")
                && self.active_tool == ActiveTool::Line
                && self.tool_points.len() >= 3
            {
                let first = self.tool_points[0];
                let last = *self.tool_points.last().unwrap();
                self.commit_line(last, first);
                self.tool_points.clear();
                self.line_committed_ids.clear();
                self.active_tool = ActiveTool::Select;
                self.log_info("Closed line loop.");
                return;
            }
            // PLINE / HATCHPOLY Close(C)
            if (upper == "C" || upper == "CLOSE")
                && matches!(self.active_tool, ActiveTool::Polyline | ActiveTool::HatchPoly)
                && self.tool_points.len() >= 3
            {
                let pts = std::mem::take(&mut self.tool_points);
                if self.active_tool == ActiveTool::HatchPoly {
                    self.commit_hatch_polygon(&pts);
                } else {
                    self.commit_polyline(&pts, true);
                }
                self.active_tool = ActiveTool::Select;
                return;
            }
            // LINE Undo(U) — truly removes the last committed Line entity!
            if (upper == "U" || upper == "UNDO")
                && self.active_tool == ActiveTool::Line
                && !self.tool_points.is_empty()
            {
                self.tool_points.pop();
                if let Some(last_id) = self.line_committed_ids.pop() {
                    let _ = self
                        .active_doc_mut()
                        .commit_patch_ops(Vec::new(), vec![last_id]);
                }
                self.log_info("Undid last line segment.");
                return;
            }
            // PLINE / SPLINE / HATCHPOLY / AREA Undo(U)
            if (upper == "U" || upper == "UNDO")
                && matches!(
                    self.active_tool,
                    ActiveTool::Polyline
                        | ActiveTool::Spline
                        | ActiveTool::HatchPoly
                        | ActiveTool::MeasureArea
                )
                && !self.tool_points.is_empty()
            {
                self.tool_points.pop();
                self.log_info("Undid last vertex.");
                return;
            }
            // CIRCLE Diameter(D)
            if (upper == "D" || upper == "DIAMETER")
                && self.active_tool == ActiveTool::Circle
                && !self.tool_points.is_empty()
            {
                self.circle_diameter_mode = true;
                self.log_info("CIRCLE: specify diameter of circle.");
                return;
            }
            // POLYGON Sides(S)
            if self.active_tool == ActiveTool::Polygon {
                if upper == "S" || upper == "SIDES" {
                    self.pending_tool_option_prompt = Some("POLYGON_SIDES".to_string());
                    self.log_info(self.command_prompt());
                    return;
                }
                if let Some(rest_s) = upper.strip_prefix("S ").or_else(|| upper.strip_prefix("SIDES ")) {
                    self.handle_pending_tool_option("POLYGON_SIDES", rest_s.trim());
                    return;
                }
            }
            // FILLET Radius(R)
            if self.active_tool == ActiveTool::Fillet {
                if upper == "R" || upper == "RADIUS" {
                    self.pending_tool_option_prompt = Some("FILLET_RADIUS".to_string());
                    self.log_info(self.command_prompt());
                    return;
                }
                if let Some(rest_r) = upper.strip_prefix("R ").or_else(|| upper.strip_prefix("RADIUS ")) {
                    self.handle_pending_tool_option("FILLET_RADIUS", rest_r.trim());
                    return;
                }
            }
            // CHAMFER Distance(D)
            if self.active_tool == ActiveTool::Chamfer {
                if upper == "D" || upper == "DISTANCE" || upper == "DISTANCES" {
                    self.pending_tool_option_prompt = Some("CHAMFER_D1".to_string());
                    self.log_info(self.command_prompt());
                    return;
                }
                if let Some(rest_d) = upper.strip_prefix("D ").or_else(|| upper.strip_prefix("DISTANCE ")) {
                    let parts: Vec<&str> = rest_d.split_whitespace().collect();
                    if let Some(d1) = parts.first().and_then(|s| StudioCommandCatalog::eval_numeric(s)) {
                        self.aids.chamfer_dist1 = d1.max(0.0);
                        let d2 = parts
                            .get(1)
                            .and_then(|s| StudioCommandCatalog::eval_numeric(s))
                            .unwrap_or(d1);
                        self.aids.chamfer_dist2 = d2.max(0.0);
                        self.log_info(format!(
                            "Chamfer distances set to {:.2}, {:.2}.",
                            self.aids.chamfer_dist1, self.aids.chamfer_dist2
                        ));
                        return;
                    }
                }
            }
            // OFFSET Through(T) / Distance(D)
            if self.active_tool == ActiveTool::Offset {
                if upper == "T" || upper == "THROUGH" {
                    self.offset_distance = -1.0;
                    self.log_info("OFFSET: Through mode enabled — click through point.");
                    return;
                }
                if upper == "D" || upper == "DISTANCE" {
                    self.pending_tool_option_prompt = Some("OFFSET_DIST".to_string());
                    self.log_info(self.command_prompt());
                    return;
                }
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
                            let radius = if self.circle_diameter_mode {
                                (val * 0.5).max(0.1)
                            } else {
                                val.max(0.1)
                            };
                            self.commit_circle(ctr, radius);
                            self.tool_points.clear();
                            self.circle_diameter_mode = false;
                            self.active_tool = ActiveTool::Select;
                            return;
                        }
                        if self.active_tool == ActiveTool::Polygon && !self.tool_points.is_empty() {
                            let ctr = self.tool_points[0];
                            let pt = Vec3::new(ctr.x + val.max(0.5), ctr.y, ctr.z);
                            self.submit_tool_point(pt);
                            return;
                        }
                        if self.active_tool == ActiveTool::Fillet {
                            self.aids.fillet_radius = val.max(0.0);
                            self.log_info(format!("Fillet radius set to {:.2}.", self.aids.fillet_radius));
                            return;
                        }
                        if self.active_tool == ActiveTool::Chamfer {
                            self.aids.chamfer_dist1 = val.max(0.0);
                            self.aids.chamfer_dist2 = val.max(0.0);
                            self.log_info(format!("Chamfer distances set to {:.2}.", val.max(0.0)));
                            return;
                        }
                        if self.active_tool == ActiveTool::Offset {
                            self.offset_distance = val.max(0.05);
                            self.offset_selection_toward(self.offset_distance, None);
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
                        // Direct Distance Entry along cursor direction, respecting Ortho / Polar constraints!
                        if let Some(&anchor) = self.tool_points.last() {
                            let dir = self.constrained_direct_distance_dir(anchor);
                            self.submit_tool_point(anchor + dir * val);
                            return;
                        }
                    }
                }
            }
        }

        // 8. Split into command token + optional rest argument
        let mut split = trimmed.splitn(2, char::is_whitespace);
        let token = split.next().unwrap_or("");
        let rest = split.next().map(str::trim).unwrap_or("");

        if let Some(entry) = StudioCommandCatalog::resolve(token) {
            if !matches!(entry.target, "UNDO" | "REDO" | "SELECT") {
                self.last_command = entry.target.to_string();
            }
            self.dispatch_catalog_target(entry.target, rest);
        } else if let Some(sv) = crate::studio_sysvars::SysVarRegistry::lookup(token) {
            if rest.is_empty() {
                let cur = self
                    .get_sysvar(sv.name)
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                if sv.read_only {
                    self.log_info(format!("{} = {cur} (read-only)", sv.name));
                } else {
                    self.pending_sysvar_prompt = Some(sv.name.to_string());
                    self.log_info(format!("Enter new value for {} <{cur}>:", sv.name));
                }
            } else {
                match self.set_sysvar(sv.name, rest) {
                    Ok(msg) => self.log_info(msg),
                    Err(err) => self.log_error(err),
                }
            }
        } else {
            self.log_error(format!(
                "Unknown command '{token}'. Type HELP or press Ctrl+K to search commands."
            ));
        }
    }

    fn constrained_direct_distance_dir(&self, anchor: Vec3) -> Vec3 {
        let raw = self.cursor_world - anchor;
        let len = raw.x.hypot(raw.y);
        if len < 1e-6 {
            return Vec3::new(1.0, 0.0, 0.0);
        }
        if self.aids.ortho {
            if raw.x.abs() >= raw.y.abs() {
                Vec3::new(if raw.x >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0)
            } else {
                Vec3::new(0.0, if raw.y >= 0.0 { 1.0 } else { -1.0 }, 0.0)
            }
        } else if self.aids.polar && self.aids.polar_angle_deg > 1.0 {
            let step = self.aids.polar_angle_deg.to_radians();
            let ang = raw.y.atan2(raw.x);
            let snapped = (ang / step).round() * step;
            Vec3::new(snapped.cos(), snapped.sin(), 0.0)
        } else {
            Vec3::new(raw.x / len, raw.y / len, 0.0)
        }
    }

    fn execute_transparent_command(&mut self, body: &str) {
        let mut split = body.splitn(2, char::is_whitespace);
        let token = split.next().unwrap_or("");
        let rest = split.next().map(str::trim).unwrap_or("");
        let upper = token.to_ascii_uppercase();
        match upper.as_str() {
            "GRID" => {
                self.aids.grid = !self.aids.grid;
                self.log_info(format!("'GRID {}", if self.aids.grid { "ON" } else { "OFF" }));
            }
            "SNAP" => {
                self.aids.snap = !self.aids.snap;
                self.log_info(format!("'SNAP {}", if self.aids.snap { "ON" } else { "OFF" }));
            }
            "ORTHO" => {
                self.aids.ortho = !self.aids.ortho;
                if self.aids.ortho {
                    self.aids.polar = false;
                }
                self.log_info(format!("'ORTHO {}", if self.aids.ortho { "ON" } else { "OFF" }));
            }
            "POLAR" => {
                self.aids.polar = !self.aids.polar;
                if self.aids.polar {
                    self.aids.ortho = false;
                }
                self.log_info(format!("'POLAR {}", if self.aids.polar { "ON" } else { "OFF" }));
            }
            "OSNAP" => {
                self.aids.osnap = !self.aids.osnap;
                self.log_info(format!("'OSNAP {}", if self.aids.osnap { "ON" } else { "OFF" }));
            }
            "OTRACK" => {
                self.aids.otrack = !self.aids.otrack;
                self.log_info(format!("'OTRACK {}", if self.aids.otrack { "ON" } else { "OFF" }));
            }
            "ZE" | "ZOOMEXTENTS" | "FIT" => {
                self.save_prev_viewport_state();
                self.zoom_extents();
            }
            "ZI" | "ZOOMIN" => {
                self.save_prev_viewport_state();
                self.zoom_by(1.25);
            }
            "ZO" | "ZOOMOUT" => {
                self.save_prev_viewport_state();
                self.zoom_by(0.8);
            }
            "Z" | "ZOOM" => {
                self.handle_zoom_subcommand(if rest.is_empty() { "E" } else { rest });
            }
            "R" | "REDRAW" | "REDRAWALL" => {
                self.active_doc_mut().invalidate_scene();
                self.log_info("'REDRAW completed.");
            }
            "CAL" | "CALC" => {
                if let Some(val) = StudioCommandCatalog::eval_numeric(rest) {
                    self.log_info(format!("'CAL = {val:.6}"));
                } else {
                    self.log_error(format!("'CAL invalid expression: '{rest}'."));
                }
            }
            "ID" => {
                let p = self.cursor_world;
                self.log_info(format!("'ID X = {:.4}  Y = {:.4}  Z = {:.4}", p.x, p.y, p.z));
            }
            "SETVAR" | "SET" => {
                self.handle_setvar_command(rest);
            }
            _ => {
                if let Some(sv) = crate::studio_sysvars::SysVarRegistry::lookup(token) {
                    if rest.is_empty() {
                        let cur = self
                            .get_sysvar(sv.name)
                            .map(|v| v.to_string())
                            .unwrap_or_default();
                        self.log_info(format!("'{} = {cur}", sv.name));
                    } else {
                        match self.set_sysvar(sv.name, rest) {
                            Ok(msg) => self.log_info(format!("'{msg}")),
                            Err(err) => self.log_error(err),
                        }
                    }
                } else {
                    self.log_error(format!(
                        "Command '{token}' cannot be used transparently (try 'GRID, 'ORTHO, 'OSNAP, 'ZE, 'CAL, 'ID, or a system variable)."
                    ));
                }
            }
        }
    }

    fn handle_pending_tool_option(&mut self, opt_key: &str, value: &str) {
        match opt_key {
            "FILLET_RADIUS" => {
                if let Some(r) = StudioCommandCatalog::eval_numeric(value) {
                    self.aids.fillet_radius = r.max(0.0);
                    self.log_info(format!("FILLET radius = {:.2}.", self.aids.fillet_radius));
                } else {
                    self.log_error(format!("Invalid fillet radius '{value}'."));
                }
            }
            "CHAMFER_D1" => {
                if let Some(d1) = StudioCommandCatalog::eval_numeric(value) {
                    self.aids.chamfer_dist1 = d1.max(0.0);
                    self.pending_tool_option_prompt = Some("CHAMFER_D2".to_string());
                    self.log_info(self.command_prompt());
                } else {
                    self.log_error(format!("Invalid first chamfer distance '{value}'."));
                }
            }
            "CHAMFER_D2" => {
                if let Some(d2) = StudioCommandCatalog::eval_numeric(value) {
                    self.aids.chamfer_dist2 = d2.max(0.0);
                    self.log_info(format!(
                        "CHAMFER distances = {:.2}, {:.2}.",
                        self.aids.chamfer_dist1, self.aids.chamfer_dist2
                    ));
                } else {
                    self.log_error(format!("Invalid second chamfer distance '{value}'."));
                }
            }
            "OFFSET_DIST" => {
                if value.eq_ignore_ascii_case("T") || value.eq_ignore_ascii_case("THROUGH") {
                    self.offset_distance = -1.0;
                    self.log_info("OFFSET set to Through mode.");
                } else if let Some(d) = StudioCommandCatalog::eval_numeric(value) {
                    self.offset_distance = d.max(0.05);
                    self.log_info(format!("OFFSET distance = {:.2}.", self.offset_distance));
                } else {
                    self.log_error(format!("Invalid offset distance '{value}'."));
                }
            }
            "POLYGON_SIDES" => {
                if let Some(n) = StudioCommandCatalog::eval_numeric(value) {
                    self.aids.polygon_sides = (n.round() as usize).clamp(3, 64);
                    self.log_info(format!("POLYGON sides = {}.", self.aids.polygon_sides));
                } else {
                    self.log_error(format!("Invalid side count '{value}'."));
                }
            }
            "ZOOM_SUB" => {
                self.handle_zoom_subcommand(value);
            }
            _ => {}
        }
    }

    fn handle_zoom_subcommand(&mut self, arg: &str) {
        let a = arg.trim();
        let u = a.to_ascii_uppercase();
        match u.as_str() {
            "" | "E" | "EXTENTS" | "A" | "ALL" => {
                self.save_prev_viewport_state();
                self.zoom_extents();
                self.log_info("Zoomed to extents.");
            }
            "W" | "WINDOW" => {
                self.save_prev_viewport_state();
                self.set_tool(ActiveTool::ZoomWindow);
            }
            "I" | "IN" => {
                self.save_prev_viewport_state();
                self.zoom_by(1.25);
                self.log_info("Zoomed in (1.25x).");
            }
            "O" | "OUT" => {
                self.save_prev_viewport_state();
                self.zoom_by(0.8);
                self.log_info("Zoomed out (0.8x).");
            }
            "P" | "PREVIOUS" | "PREV" => {
                if let Some((prev_center, prev_zoom)) = self.prev_viewport_state.take() {
                    let cur_vp = self.active_doc().viewport;
                    self.prev_viewport_state = Some((cur_vp.center, cur_vp.zoom));
                    let vp = &mut self.active_doc_mut().viewport;
                    vp.center = prev_center;
                    vp.zoom = prev_zoom;
                    self.log_info("Restored previous zoom view.");
                } else {
                    self.log_info("No previous zoom view stored.");
                }
            }
            _ => {
                let factor_str = u
                    .strip_suffix("XP")
                    .or_else(|| u.strip_suffix('X'))
                    .unwrap_or(&u);
                if let Some(f) = StudioCommandCatalog::eval_numeric(factor_str) {
                    if f > 0.0 {
                        self.save_prev_viewport_state();
                        self.zoom_by(f.clamp(0.05, 50.0));
                        self.log_info(format!("Zoomed by {f:.2}x."));
                        return;
                    }
                }
                self.log_error(format!(
                    "Unknown ZOOM option '{a}'. Use All(A), Extents(E), Previous(P), Window(W), In(I), Out(O), or <factor>x."
                ));
            }
        }
    }

    fn handle_setvar_command(&mut self, arg: &str) {
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            self.push_ui_action(PendingUiAction::OpenDialog("SystemVariables"));
            self.log_info("SETVAR — Opened System Variables editor (or type SETVAR ? / SETVAR <name> <value>).");
            return;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let first = parts.next().unwrap_or("");
        let rest = parts.next().map(str::trim).unwrap_or("");
        if first == "?" {
            let pat = if rest.is_empty() { "*" } else { rest };
            let rows = self.list_sysvars(pat);
            self.log_info(format!("SETVAR '{pat}' — {} variable(s):", rows.len()));
            for (entry, val) in rows.iter().take(30) {
                let ro = if entry.read_only { " (read-only)" } else { "" };
                self.log_info(format!("  {:<22} = {:<12}{ro}", entry.name, val));
            }
            if rows.len() > 30 {
                self.log_info(format!("  ... and {} more (open SYSVDLG to browse all).", rows.len() - 30));
            }
            return;
        }
        if let Some(sv) = crate::studio_sysvars::SysVarRegistry::lookup(first) {
            if rest.is_empty() {
                let cur = self
                    .get_sysvar(sv.name)
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                if sv.read_only {
                    self.log_info(format!("{} = {cur} (read-only)", sv.name));
                } else {
                    self.pending_sysvar_prompt = Some(sv.name.to_string());
                    self.log_info(format!("Enter new value for {} <{cur}>:", sv.name));
                }
            } else {
                match self.set_sysvar(sv.name, rest) {
                    Ok(msg) => self.log_info(msg),
                    Err(err) => self.log_error(err),
                }
            }
        } else {
            self.log_error(format!("Unknown system variable '{first}'. Type SETVAR ? to list all."));
        }
    }

    pub fn dispatch_catalog_target(&mut self, target: &str, arg: &str) {
        match target {
            "NEW" => self.new_blank_document(),
            "OPEN" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.open_file_path(std::path::Path::new(cleaned)) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::FileOpen(None));
                }
            }
            "SAVE" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.save_active_file(
                        std::path::Path::new(cleaned),
                        DrawingEncoding::DxfAscii,
                        None,
                    ) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::FileSave {
                        path: None,
                        encoding: DrawingEncoding::DxfAscii,
                        version: None,
                        save_as: false,
                    });
                }
            }
            "SAVEAS" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.save_active_file(
                        std::path::Path::new(cleaned),
                        DrawingEncoding::DxfAscii,
                        None,
                    ) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::FileSave {
                        path: None,
                        encoding: DrawingEncoding::DxfAscii,
                        version: None,
                        save_as: true,
                    });
                }
            }
            "SAVEBIN" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.save_active_file(
                        std::path::Path::new(cleaned),
                        DrawingEncoding::DxfBinary,
                        None,
                    ) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::FileSave {
                        path: None,
                        encoding: DrawingEncoding::DxfBinary,
                        version: None,
                        save_as: true,
                    });
                }
            }
            "SAVER12" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.save_active_file(
                        std::path::Path::new(cleaned),
                        DrawingEncoding::DxfAscii,
                        Some(DxfVersion::AutoCad12),
                    ) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::FileSave {
                        path: None,
                        encoding: DrawingEncoding::DxfAscii,
                        version: Some(DxfVersion::AutoCad12),
                        save_as: true,
                    });
                }
            }
            "EXPORTDWG" => {
                let cleaned = arg.trim().trim_matches('"');
                self.push_ui_action(PendingUiAction::ExportDwg(
                    (!cleaned.is_empty()).then(|| cleaned.to_string()),
                ));
            }
            "EXPORTSVG" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.export_active_svg(std::path::Path::new(cleaned)) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::ExportSvg(None));
                }
            }
            "DEMO" => {
                let sample = if arg.is_empty() { "pid" } else { arg };
                self.open_sample_tab(sample);
            }
            "SAVEALL" => {
                let saved = self.save_all_documents();
                self.log_info(format!("Saved {saved} open drawing(s)."));
            }
            "EXPORTPNG" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    match self.export_active_png(std::path::Path::new(cleaned), 1600, 1000) {
                        Ok(n) => self.log_info(format!("Exported PNG ({n} bytes) to '{cleaned}'.")),
                        Err(e) => self.log_error(e),
                    }
                } else {
                    self.push_ui_action(PendingUiAction::ExportPng(None));
                }
            }
            "EXPORTJSON" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    match self.export_active_snapshot_json(std::path::Path::new(cleaned)) {
                        Ok(n) => self.log_info(format!("Exported snapshot JSON ({n} bytes) to '{cleaned}'.")),
                        Err(e) => self.log_error(e),
                    }
                } else {
                    self.push_ui_action(PendingUiAction::ExportJson(None));
                }
            }
            "LOADFONT" => {
                let cleaned = arg.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    if let Err(e) = self.load_shx_font_file(std::path::Path::new(cleaned)) {
                        self.log_error(e);
                    }
                } else {
                    self.push_ui_action(PendingUiAction::LoadFont(None));
                }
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
            "OOPS" => {
                self.oops_restore_last_erased();
            }
            "COPYCLIP" => {
                self.copy_selection_to_clipboard(None);
            }
            "CUTCLIP" => {
                self.cut_selection_to_clipboard();
            }
            "COPYBASE" => {
                if self.active_doc().studio.selection.is_empty() {
                    self.log_error("COPYBASE: select entities first.");
                } else if let Some(ParsedCoordInput::Point(pt)) =
                    StudioCommandCatalog::parse_coordinate(arg, None)
                {
                    self.copy_selection_to_clipboard(Some(pt));
                } else {
                    self.copy_base_pending = true;
                    self.log_info("COPYBASE — Specify base point:");
                }
            }
            "PASTECLIP" => {
                if self.clipboard.is_none() {
                    self.log_error("PASTECLIP: clipboard is empty.");
                } else if let Some(ParsedCoordInput::Point(pt)) =
                    StudioCommandCatalog::parse_coordinate(arg, None)
                {
                    self.paste_clipboard_at(pt);
                } else {
                    self.paste_clip_pending = true;
                    self.log_info("PASTECLIP — Specify insertion point:");
                }
            }
            "ZOOM" => {
                if arg.is_empty() {
                    self.pending_tool_option_prompt = Some("ZOOM_SUB".to_string());
                    self.log_info(self.command_prompt());
                } else {
                    self.handle_zoom_subcommand(arg);
                }
            }
            "ZOOMEXTENTS" => {
                self.save_prev_viewport_state();
                self.zoom_extents();
            }
            "ZOOMIN" => {
                self.save_prev_viewport_state();
                self.zoom_by(1.25);
            }
            "ZOOMOUT" => {
                self.save_prev_viewport_state();
                self.zoom_by(0.8);
            }
            "ZOOMWINDOW" => {
                self.save_prev_viewport_state();
                self.set_tool(ActiveTool::ZoomWindow);
            }
            "PAN" => self.set_tool(ActiveTool::Pan),
            "REGEN" => {
                self.active_doc_mut().invalidate_scene();
                let _ = self.active_doc_mut().render_scene();
                self.log_info("Regenerated drawing.");
            }
            "REDRAW" => {
                self.active_doc_mut().invalidate_scene();
                self.otrack_points.clear();
                self.polar_guide_world = None;
                self.log_info("Redrew viewport.");
            }
            "SELECTALL" => self.select_all_visible(),
            "SELECTSIMILAR" => {
                self.select_similar_to_selection();
            }
            "SELECT" => self.cancel_tool(),
            "LINE" => self.set_tool(ActiveTool::Line),
            "PLINE" => self.set_tool(ActiveTool::Polyline),
            "RECTANG" => self.set_tool(ActiveTool::Rectangle),
            "POLYGON" => {
                if let Ok(sides) = arg.parse::<usize>() {
                    self.aids.polygon_sides = sides.clamp(3, 64);
                }
                self.set_tool(ActiveTool::Polygon);
            }
            "CIRCLE" => self.set_tool(ActiveTool::Circle),
            "ARC" => self.set_tool(ActiveTool::Arc),
            "ELLIPSE" => self.set_tool(ActiveTool::Ellipse),
            "SPLINE" => self.set_tool(ActiveTool::Spline),
            "POINT" => self.set_tool(ActiveTool::Point),
            "HATCH" => self.set_tool(ActiveTool::Hatch),
            "HATCHPOLY" => self.set_tool(ActiveTool::HatchPoly),
            "HATCHEDIT" => {
                if !arg.is_empty() {
                    self.aids.hatch_pattern = arg.to_ascii_uppercase();
                }
                self.apply_hatch_edit_to_selection();
            }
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
            "DIMANGULAR" => self.set_tool(ActiveTool::DimAngular),
            "DIMRADIUS" => self.set_tool(ActiveTool::DimRadial),
            "DIMDIAMETER" => self.set_tool(ActiveTool::DimDiametric),
            "DIMSTYLE" => {
                self.push_ui_action(PendingUiAction::OpenDialog("DimStyle"));
            }
            "STYLE" => {
                self.push_ui_action(PendingUiAction::OpenDialog("TextStyle"));
            }
            "CANNOSCALE" => {
                if arg.is_empty() {
                    let cur = crate::studio_sysvars::format_anno_scale(self.annotation_scale);
                    self.pending_sysvar_prompt = Some("CANNOSCALE".to_string());
                    self.log_info(format!("Enter new value for CANNOSCALE <{cur}>:"));
                } else {
                    match self.set_sysvar("CANNOSCALE", arg) {
                        Ok(msg) => self.log_info(msg),
                        Err(e) => self.log_error(e),
                    }
                }
            }
            "MOVE" => self.set_tool(ActiveTool::Move),
            "COPY" => self.set_tool(ActiveTool::Copy),
            "STRETCH" => self.set_tool(ActiveTool::Stretch),
            "ROTATE" => self.set_tool(ActiveTool::Rotate),
            "SCALE" => self.set_tool(ActiveTool::Scale),
            "MIRROR" => self.set_tool(ActiveTool::Mirror),
            "OFFSET" => {
                if let Some(d) = StudioCommandCatalog::eval_numeric(arg) {
                    self.offset_distance = d.max(0.05);
                }
                self.set_tool(ActiveTool::Offset);
            }
            "TRIM" => self.set_tool(ActiveTool::Trim),
            "EXTEND" => self.set_tool(ActiveTool::Extend),
            "FILLET" => {
                if let Some(r) = StudioCommandCatalog::eval_numeric(arg) {
                    self.aids.fillet_radius = r.max(0.0);
                }
                self.set_tool(ActiveTool::Fillet);
            }
            "CHAMFER" => {
                let parts: Vec<&str> = arg.split_whitespace().collect();
                if let Some(d1) = parts.first().and_then(|s| StudioCommandCatalog::eval_numeric(s)) {
                    self.aids.chamfer_dist1 = d1.max(0.0);
                    let d2 = parts
                        .get(1)
                        .and_then(|s| StudioCommandCatalog::eval_numeric(s))
                        .unwrap_or(d1);
                    self.aids.chamfer_dist2 = d2.max(0.0);
                }
                self.set_tool(ActiveTool::Chamfer);
            }
            "BREAK" => self.set_tool(ActiveTool::Break),
            "BREAKATPOINT" => self.set_tool(ActiveTool::BreakAtPoint),
            "ARRAY" => self.set_tool(ActiveTool::ArrayRect),
            "ARRAYPOLAR" => self.set_tool(ActiveTool::ArrayPolar),
            "JOIN" => {
                self.join_selected_lines();
            }
            "EXPLODE" => {
                self.explode_selection();
            }
            "MATCHPROP" => {
                self.apply_match_properties_to_selection();
            }
            "QSELECT" => {
                self.quick_select_similar();
            }
            "ERASE" => {
                self.delete_selection();
            }
            "DIST" => self.set_tool(ActiveTool::MeasureDistance),
            "AREA" => self.set_tool(ActiveTool::MeasureArea),
            "ID" => {
                let p = if let Some(ParsedCoordInput::Point(pt)) =
                    StudioCommandCatalog::parse_coordinate(arg, None)
                {
                    pt
                } else {
                    self.cursor_world
                };
                self.log_info(format!("ID: X = {:.4}  Y = {:.4}  Z = {:.4}", p.x, p.y, p.z));
            }
            "LIST" => {
                let lines = self.list_selection_report();
                if lines.is_empty() {
                    self.log_info("LIST: no entities selected.");
                } else {
                    for line in lines {
                        self.log_info(line);
                    }
                }
            }
            "CAL" => {
                if arg.is_empty() {
                    self.log_info("CAL — Usage: CAL <expression> (e.g. CAL sqrt(3^2+4^2) or =sin(30)*100).");
                } else if let Some(val) = StudioCommandCatalog::eval_numeric(arg) {
                    self.log_info(format!("CAL: {arg} = {val:.6}"));
                } else {
                    self.log_error(format!("CAL: invalid expression '{arg}'."));
                }
            }
            "LAYER" => {
                self.open_palette(PaletteId::Layers);
                self.push_ui_action(PendingUiAction::OpenDialog("LayerManager"));
            }
            "LAYISO" => self.isolate_selected_layers(),
            "LAYUNISO" => self.unisolate_layers(),
            "LAYOFF" => self.layer_off_command(arg),
            "LAYON" => self.layer_on_all(),
            "LAYFRZ" => self.layer_freeze_command(arg),
            "LAYTHW" => self.layer_thaw_all(),
            "LAYLCK" => self.layer_lock_command(arg),
            "LAYULK" => self.layer_unlock_command(arg),
            "LAYMCUR" => self.layer_make_current_from_selection(),
            "LAYERSTATE" => {
                if arg.is_empty() {
                    self.push_ui_action(PendingUiAction::OpenDialog("LayerStates"));
                } else {
                    self.capture_layer_state(arg);
                }
            }
            "LINETYPE" => {
                self.push_ui_action(PendingUiAction::OpenDialog("Linetype"));
            }
            "LTSCALE" => {
                if arg.is_empty() {
                    self.pending_sysvar_prompt = Some("LTSCALE".to_string());
                    self.log_info(format!("Enter new value for LTSCALE <{:.2}>:", self.linetype_scale));
                } else {
                    match self.set_sysvar("LTSCALE", arg) {
                        Ok(msg) => self.log_info(msg),
                        Err(e) => self.log_error(e),
                    }
                }
            }
            "LAYOUT" => {
                let mut parts = arg.split_whitespace();
                let sub = parts.next().unwrap_or("").to_ascii_uppercase();
                let name_arg = parts.next();
                match sub.as_str() {
                    "NEW" | "N" => {
                        self.create_layout(name_arg);
                    }
                    "DELETE" | "D" => {
                        if let Some(n) = name_arg {
                            self.delete_layout(n);
                        } else {
                            self.log_error("LAYOUT DELETE requires a layout name.");
                        }
                    }
                    "SET" | "S" => {
                        if let Some(n) = name_arg {
                            self.set_active_layout(n);
                        }
                    }
                    "RENAME" | "R" => {
                        if let (Some(old), Some(new_n)) = (name_arg, parts.next()) {
                            self.rename_layout(old, new_n);
                        }
                    }
                    "" => {
                        let layouts = self.active_doc().studio.layouts();
                        self.log_info(format!(
                            "Layouts: {} (active: {}). Usage: LAYOUT NEW/SET/RENAME/DELETE <name>.",
                            layouts.join(", "),
                            self.active_doc().active_layout
                        ));
                    }
                    _ => {
                        self.set_active_layout(arg);
                    }
                }
            }
            "MSPACE" => {
                self.set_active_layout("Model");
            }
            "PSPACE" => {
                let layouts = self.active_doc().studio.layouts();
                if let Some(paper) = layouts.into_iter().find(|l| !l.eq_ignore_ascii_case("Model")) {
                    self.set_active_layout(paper);
                } else {
                    self.create_layout(Some("Layout1"));
                }
            }
            "BLOCKS" => self.open_palette(PaletteId::Blocks),
            "BLOCK" => {
                if arg.is_empty() && self.active_doc().studio.selection.is_empty() {
                    self.push_ui_action(PendingUiAction::OpenDialog("BlockManager"));
                } else {
                    let name = if arg.is_empty() { "CustomBlock" } else { arg };
                    self.create_block_from_selection(name);
                }
            }
            "BLOCKRENAME" => {
                let mut parts = arg.split_whitespace();
                if let (Some(old), Some(new)) = (parts.next(), parts.next()) {
                    self.rename_block(old, new);
                } else {
                    self.open_palette(PaletteId::Blocks);
                }
            }
            "BLOCKREDEFINE" => {
                let name = if arg.is_empty() { "CustomBlock" } else { arg };
                self.create_block_from_selection(name);
            }
            "INSERT" => {
                if !arg.is_empty() {
                    self.pending_block_name = Some(arg.to_string());
                    self.set_tool(ActiveTool::InsertBlock);
                } else {
                    self.set_tool(ActiveTool::InsertBlock);
                }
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
                self.active_doc_mut().invalidate_scene();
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
                self.active_doc_mut().invalidate_scene();
                self.log_info(format!("Closed block editor ({closed:?})."));
            }
            "BATTMAN" | "ATTDEF" | "EATTEDIT" => {
                self.open_palette(PaletteId::Blocks);
                self.push_ui_action(PendingUiAction::OpenDialog("Attributes"));
            }
            "ATTSYNC" => {
                let name = if arg.is_empty() { "*" } else { arg };
                let summary = self.active_doc().studio.cad_synchronize_attributes(name);
                self.log_info(format!(
                    "Synchronized attributes for '{name}' (synced {}).",
                    summary.synced
                ));
            }
            "SCRIPT" => {
                let cleaned = arg.trim().trim_matches('"');
                if cleaned.is_empty() {
                    self.push_ui_action(PendingUiAction::OpenDialog("ScriptRunner"));
                } else if let Some(sample) = crate::studio_script::built_in_sample_scripts()
                    .iter()
                    .find(|s| s.id.eq_ignore_ascii_case(cleaned) || s.name.eq_ignore_ascii_case(cleaned))
                {
                    self.run_script_source(sample.name, sample.source);
                } else {
                    match self.run_script_file(std::path::Path::new(cleaned)) {
                        Ok(_) => {}
                        Err(e) => self.log_error(e),
                    }
                }
            }
            "RSCRIPT" => {
                if let Some(ref mut sess) = self.script_session {
                    sess.cursor = 0;
                    sess.paused = false;
                    self.resume_script_session(false);
                } else {
                    self.log_error("RSCRIPT: no script has been run yet.");
                }
            }
            "RESUME" => {
                self.resume_script_session(false);
            }
            "DELAY" => {
                let ms = arg.trim().parse::<u64>().unwrap_or(0);
                self.log_info(format!("DELAY {ms} ms."));
            }
            "SETVAR" => {
                self.handle_setvar_command(arg);
            }
            "SYSVDLG" => {
                self.push_ui_action(PendingUiAction::OpenDialog("SystemVariables"));
            }
            "DWGPROPS" => {
                self.push_ui_action(PendingUiAction::OpenDialog("DrawingProperties"));
            }
            "UNITS" => {
                self.push_ui_action(PendingUiAction::OpenDialog("Units"));
            }
            "PLOT" | "PAGESETUP" => {
                self.push_ui_action(PendingUiAction::OpenDialog("PageSetup"));
            }
            "DSETTINGS" => {
                self.push_ui_action(PendingUiAction::OpenDialog("DraftingSettings"));
            }
            "CMDSEARCH" => {
                self.push_ui_action(PendingUiAction::OpenDialog("CommandSearch"));
            }
            "PROPERTIES" => self.open_palette(PaletteId::Properties),
            "PROPERTIESCLOSE" => {
                self.palette_open = false;
                self.log_info("Closed Properties palette.");
            }
            "QUICKPROPERTIES" => {
                self.quick_props_enabled = !self.quick_props_enabled;
                self.push_ui_action(PendingUiAction::ToggleQuickProperties);
                self.log_info(format!(
                    "QUICKPROPERTIES {}",
                    if self.quick_props_enabled { "ON" } else { "OFF" }
                ));
            }
            "EXPLORER" => self.open_palette(PaletteId::Explorer),
            "GRAPH" => self.open_palette(PaletteId::Graph),
            "REFERENCES" => {
                self.run_reference_graph_query("explore", arg);
                self.open_palette(PaletteId::References);
            }
            "EDITPREVIEWS" => self.open_palette(PaletteId::EditPreviews),
            "WORKFLOWS" => self.open_palette(PaletteId::Workflows),
            "DIAGNOSTICS" => {
                self.refresh_diagnostics_report();
                self.open_palette(PaletteId::Diagnostics);
            }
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
            "DOCKRESET" => {
                self.push_ui_action(PendingUiAction::ResetDockLayout);
                self.log_info("Dock layout reset requested.");
            }
            "CLEANSCREEN" => self.toggle_clean_screen(),
            "RIBBON" => self.ribbon_mode = self.ribbon_mode.cycle(),
            "MENUBAR" => {
                if arg.is_empty() {
                    self.aids.show_menu_bar = !self.aids.show_menu_bar;
                } else {
                    let _ = self.set_sysvar("MENUBAR", arg);
                }
                self.log_info(format!(
                    "MENUBAR={}",
                    if self.aids.show_menu_bar { 1 } else { 0 }
                ));
            }
            "LOCKUI" => {
                if arg.is_empty() {
                    self.aids.lock_ui = !self.aids.lock_ui;
                    self.lock_ui_mask = if self.aids.lock_ui { 15 } else { 0 };
                } else {
                    let _ = self.set_sysvar("LOCKUI", arg);
                }
                self.log_info(format!("LOCKUI={}", self.lock_ui_mask));
            }
            "VIEWCUBE" => {
                self.push_ui_action(PendingUiAction::ToggleViewCube);
                self.log_info("Toggled ViewCube visibility.");
            }
            "NAVBAR" => {
                self.push_ui_action(PendingUiAction::ToggleNavBar);
                self.log_info("Toggled Navigation Bar visibility.");
            }
            "UCSICON" => {
                self.push_ui_action(PendingUiAction::ToggleUcsIcon);
                self.log_info("Toggled UCS Icon visibility.");
            }
            "OTRACK" => {
                self.aids.otrack = !self.aids.otrack;
                self.log_info(format!("OTRACK {}", if self.aids.otrack { "ON" } else { "OFF" }));
            }
            "CYCLE" => {
                self.aids.selection_cycling = !self.aids.selection_cycling;
                self.log_info(format!(
                    "SELECTIONCYCLING {}",
                    if self.aids.selection_cycling { "ON" } else { "OFF" }
                ));
            }
            "COMMANDLINE" => self.command_line_visible = !self.command_line_visible,
            "TEXTSCR" => {
                self.command_history_open = !self.command_history_open;
                self.push_ui_action(PendingUiAction::OpenDialog("CommandTextWindow"));
            }
            "RESETUI" => {
                self.reset_ui();
                self.push_ui_action(PendingUiAction::ResetDockLayout);
            }
            "OPTIONS" => {
                self.push_ui_action(PendingUiAction::OpenDialog("DraftingSettings"));
            }
            "HELP" => {
                self.push_ui_action(PendingUiAction::OpenDialog("Help"));
                self.log_info("Commands: LINE (L), PLINE (PL), RECTANG (REC), POLYGON (POL), CIRCLE (C), ARC (A), ELLIPSE (EL), SPLINE (SPL), POINT (PO), TEXT (T), MTEXT (MT), DIMLINEAR (DLI), DIMANGULAR (DAN), HATCH (H), HATCHPOLY (HP), MOVE (M), COPY (CO), STRETCH (S), ROTATE (RO), SCALE (SC), MIRROR (MI), OFFSET (O), TRIM (TR), EXTEND (EX), FILLET (F), CHAMFER (CHA), BREAK (BR), ARRAY (AR), JOIN (J), EXPLODE (X), ERASE (E), OOPS, COPYCLIP/PASTECLIP, DIST (DI), AREA (AA), ID, LIST, CAL, SETVAR, SYSVDLG, SCRIPT, UNITS, DIMSTYLE, LINETYPE, STYLE, PLOT, DWGPROPS, UNDO (U), REDO, ZOOM (Z), LAYER (LA), LAYOFF/LAYON/LAYFRZ/LAYTHW/LAYLCK/LAYULK/LAYMCUR, BLOCK (B), INSERT (I), AUDIT, PURGE, GRAPH, REFERENCES, WORKFLOWS, AGENTS.");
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
        let pick_bounds = Bounds2 {
            min_x: world.x - tol,
            min_y: world.y - tol,
            max_x: world.x + tol,
            max_y: world.y + tol,
        };
        let mut candidates: Vec<usize> = Vec::new();
        self.active_doc()
            .cached_spatial_grid
            .query(pick_bounds, scene.items.len(), &mut candidates);
        let mut scored: Vec<(f64, ObjectId)> = Vec::new();
        for &idx in &candidates {
            let item = &scene.items[idx];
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
        let need_graph = self.aids.graph_overlay;
        let (scene, selection, grips, grip_kinds, graph_edges) = {
            let tab = self.active_doc_mut();
            let s = tab.render_scene();
            let sel = tab.selection_set();
            let vp = tab.viewport;
            let world_grips = tab.world_typed_grips();
            let mut grips = Vec::with_capacity(world_grips.len());
            let mut grip_kinds = Vec::with_capacity(world_grips.len());
            for (id, idx, kind, g) in world_grips {
                let pt = vp.world_to_screen(*g);
                grips.push((id.clone(), *idx, pt.x, pt.y));
                grip_kinds.push(*kind);
            }
            let graph_edges = if need_graph {
                let we = tab.world_graph_edges(&s);
                let mut out = Vec::with_capacity(we.len());
                for &(a, b) in we {
                    let sa = vp.world_to_screen(a);
                    let sb = vp.world_to_screen(b);
                    out.push(((sa.x, sa.y), (sb.x, sb.y)));
                }
                out
            } else {
                Vec::new()
            };
            (s, sel, grips, grip_kinds, graph_edges)
        };
        let tab = self.active_doc();
        let vp = tab.viewport;

        // Rubber-band drafting preview
        let mut preview_segments = Vec::new();
        let mut preview_circles = Vec::new();
        let mut preview_ghost_segments = Vec::new();
        let mut preview_labels: Vec<((f64, f64), String)> = Vec::new();
        let mut otrack_guides = Vec::new();

        if !self.tool_points.is_empty() {
            let cur_w = self.cursor_world;
            let cur_s = vp.world_to_screen(cur_w);
            match self.active_tool {
                ActiveTool::Line
                | ActiveTool::Polyline
                | ActiveTool::HatchPoly
                | ActiveTool::MeasureArea => {
                    for win in self.tool_points.windows(2) {
                        let a = vp.world_to_screen(win[0]);
                        let b = vp.world_to_screen(win[1]);
                        preview_segments.push(((a.x, a.y), (b.x, b.y)));
                    }
                    if let Some(&last) = self.tool_points.last() {
                        let a = vp.world_to_screen(last);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    }
                    if matches!(self.active_tool, ActiveTool::HatchPoly | ActiveTool::MeasureArea)
                        && self.tool_points.len() >= 2
                    {
                        let first = vp.world_to_screen(self.tool_points[0]);
                        preview_ghost_segments.push(((cur_s.x, cur_s.y), (first.x, first.y)));
                    }
                }
                ActiveTool::Spline => {
                    let mut ctrl_pts = self.tool_points.clone();
                    ctrl_pts.push(cur_w);
                    if ctrl_pts.len() == 2 {
                        let a = vp.world_to_screen(ctrl_pts[0]);
                        let b = vp.world_to_screen(ctrl_pts[1]);
                        preview_segments.push(((a.x, a.y), (b.x, b.y)));
                    } else {
                        // Control polygon as faint ghost + smooth Catmull-Rom curve as preview
                        for win in ctrl_pts.windows(2) {
                            let a = vp.world_to_screen(win[0]);
                            let b = vp.world_to_screen(win[1]);
                            preview_ghost_segments.push(((a.x, a.y), (b.x, b.y)));
                        }
                        let n = ctrl_pts.len();
                        for i in 0..(n - 1) {
                            let p0 = ctrl_pts[i.saturating_sub(1)];
                            let p1 = ctrl_pts[i];
                            let p2 = ctrl_pts[i + 1];
                            let p3 = ctrl_pts[(i + 2).min(n - 1)];
                            let mut prev = vp.world_to_screen(p1);
                            for s in 1..=10 {
                                let t = (s as f64) / 10.0;
                                let t2 = t * t;
                                let t3 = t2 * t;
                                let wp = (p1 * 2.0
                                    + (p2 - p0) * t
                                    + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                                    + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                                    * 0.5;
                                let sp = vp.world_to_screen(wp);
                                preview_segments.push(((prev.x, prev.y), (sp.x, sp.y)));
                                prev = sp;
                            }
                        }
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
                    let rw = (cur_w.x - p0.x).abs();
                    let rh = (cur_w.y - p0.y).abs();
                    if rw > 1e-3 && rh > 1e-3 {
                        let top_mid = vp.world_to_screen(Vec3::new((p0.x + cur_w.x) * 0.5, p0.y.max(cur_w.y), p0.z));
                        let side_mid = vp.world_to_screen(Vec3::new(p0.x.max(cur_w.x), (p0.y + cur_w.y) * 0.5, p0.z));
                        preview_labels.push(((top_mid.x, top_mid.y - 16.0), format!("W: {rw:.2}")));
                        preview_labels.push(((side_mid.x + 8.0, side_mid.y - 8.0), format!("H: {rh:.2}")));
                    }
                }
                ActiveTool::Polygon => {
                    let c = self.tool_points[0];
                    let r = (cur_w - c).length().max(0.5);
                    let start_ang = (cur_w.y - c.y).atan2(cur_w.x - c.x);
                    let sides = self.aids.polygon_sides.clamp(3, 64);
                    let mut pts = Vec::with_capacity(sides);
                    for i in 0..sides {
                        let a = start_ang + (i as f64) * std::f64::consts::TAU / (sides as f64);
                        pts.push(vp.world_to_screen(Vec3::new(
                            c.x + r * a.cos(),
                            c.y + r * a.sin(),
                            c.z,
                        )));
                    }
                    for i in 0..sides {
                        let a = pts[i];
                        let b = pts[(i + 1) % sides];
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
                ActiveTool::Arc => {
                    if self.tool_points.len() == 1 {
                        let a = vp.world_to_screen(self.tool_points[0]);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    } else if self.tool_points.len() >= 2 {
                        let (p1, p2, p3) = (self.tool_points[0], self.tool_points[1], cur_w);
                        if let Some((ctr, rad)) = circumcircle_2d(p1, p2, p3) {
                            let a1 = (p1.y - ctr.y).atan2(p1.x - ctr.x);
                            let a2 = (p2.y - ctr.y).atan2(p2.x - ctr.x);
                            let a3 = (p3.y - ctr.y).atan2(p3.x - ctr.x);
                            let norm = |x: f64| x.rem_euclid(std::f64::consts::TAU);
                            let span_ccw = norm(a3 - a1);
                            let mid_ccw = norm(a2 - a1);
                            let (start_a, sweep) = if mid_ccw <= span_ccw {
                                (a1, span_ccw)
                            } else {
                                (a1, -(std::f64::consts::TAU - span_ccw))
                            };
                            let steps = 28usize;
                            let mut prev = vp.world_to_screen(p1);
                            for s in 1..=steps {
                                let t = (s as f64) / (steps as f64);
                                let ang = start_a + sweep * t;
                                let wp = Vec3::new(ctr.x + rad * ang.cos(), ctr.y + rad * ang.sin(), ctr.z);
                                let sp = vp.world_to_screen(wp);
                                preview_segments.push(((prev.x, prev.y), (sp.x, sp.y)));
                                prev = sp;
                            }
                        } else {
                            let a = vp.world_to_screen(p1);
                            let b = vp.world_to_screen(p2);
                            preview_segments.push(((a.x, a.y), (b.x, b.y)));
                            preview_segments.push(((b.x, b.y), (cur_s.x, cur_s.y)));
                        }
                    }
                }
                ActiveTool::Ellipse => {
                    if self.tool_points.len() == 1 {
                        let a = vp.world_to_screen(self.tool_points[0]);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    } else if self.tool_points.len() >= 2 {
                        let ctr = self.tool_points[0];
                        let maj_pt = self.tool_points[1];
                        let maj = (maj_pt - ctr).length().max(0.5);
                        let min = (cur_w - ctr).length().clamp(0.1, maj);
                        let rot = (maj_pt.y - ctr.y).atan2(maj_pt.x - ctr.x);
                        let (sr, cr) = rot.sin_cos();
                        let steps = 36usize;
                        let mut prev = None;
                        for s in 0..=steps {
                            let th = (s as f64) * std::f64::consts::TAU / (steps as f64);
                            let lx = maj * th.cos();
                            let ly = min * th.sin();
                            let wp = Vec3::new(
                                ctr.x + lx * cr - ly * sr,
                                ctr.y + lx * sr + ly * cr,
                                ctr.z,
                            );
                            let sp = vp.world_to_screen(wp);
                            if let Some(p) = prev {
                                preview_segments.push((p, (sp.x, sp.y)));
                            }
                            prev = Some((sp.x, sp.y));
                        }
                    }
                }
                ActiveTool::Stretch => {
                    if self.tool_points.len() == 1 {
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
                    } else if self.tool_points.len() >= 2 {
                        let p0 = self.tool_points[0];
                        let p1 = self.tool_points[1];
                        let corners = [
                            p0,
                            Vec3::new(p1.x, p0.y, p0.z),
                            p1,
                            Vec3::new(p0.x, p1.y, p0.z),
                        ];
                        for i in 0..4 {
                            let a = vp.world_to_screen(corners[i]);
                            let b = vp.world_to_screen(corners[(i + 1) % 4]);
                            preview_ghost_segments.push(((a.x, a.y), (b.x, b.y)));
                        }
                        if let Some(&base) = self.tool_points.get(2) {
                            let b = vp.world_to_screen(base);
                            preview_segments.push(((b.x, b.y), (cur_s.x, cur_s.y)));
                        }
                    }
                }
                ActiveTool::Move | ActiveTool::Copy => {
                    if let Some(&base) = self.tool_points.first() {
                        let a = vp.world_to_screen(base);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                        let delta = cur_w - base;
                        for sel_id in selection.iter() {
                            if let Some(indices) = tab.cached_entity_items.get(sel_id) {
                                for &idx in indices {
                                    let item = &scene.items[idx];
                                    for c in item.contours.iter().chain(item.strokes.iter()) {
                                        for win in c.points.windows(2) {
                                            let sa = vp.world_to_screen(win[0] + delta);
                                            let sb = vp.world_to_screen(win[1] + delta);
                                            preview_ghost_segments.push(((sa.x, sa.y), (sb.x, sb.y)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveTool::Rotate => {
                    if let Some(&pivot) = self.tool_points.first() {
                        let a = vp.world_to_screen(pivot);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                        let ang = (cur_w.y - pivot.y).atan2(cur_w.x - pivot.x);
                        let (sa, ca) = ang.sin_cos();
                        let rot = |p: Vec3| {
                            let dx = p.x - pivot.x;
                            let dy = p.y - pivot.y;
                            Vec3::new(pivot.x + dx * ca - dy * sa, pivot.y + dx * sa + dy * ca, p.z)
                        };
                        for sel_id in selection.iter() {
                            if let Some(indices) = tab.cached_entity_items.get(sel_id) {
                                for &idx in indices {
                                    let item = &scene.items[idx];
                                    for c in item.contours.iter().chain(item.strokes.iter()) {
                                        for win in c.points.windows(2) {
                                            let p0 = vp.world_to_screen(rot(win[0]));
                                            let p1 = vp.world_to_screen(rot(win[1]));
                                            preview_ghost_segments.push(((p0.x, p0.y), (p1.x, p1.y)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveTool::Scale => {
                    if let Some(&pivot) = self.tool_points.first() {
                        let a = vp.world_to_screen(pivot);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                        let mut max_d = 0.0_f64;
                        for sel_id in selection.iter() {
                            if let Some(indices) = tab.cached_entity_items.get(sel_id) {
                                for &idx in indices {
                                    let item = &scene.items[idx];
                                    if !item.bounds.is_empty() {
                                        for corner in [
                                            Vec3::xy(item.bounds.min_x, item.bounds.min_y),
                                            Vec3::xy(item.bounds.max_x, item.bounds.min_y),
                                            Vec3::xy(item.bounds.max_x, item.bounds.max_y),
                                            Vec3::xy(item.bounds.min_x, item.bounds.max_y),
                                        ] {
                                            max_d = max_d.max((corner - pivot).length());
                                        }
                                    }
                                }
                            }
                        }
                        let ref_dist = if max_d > 1e-3 { max_d } else { 10.0 };
                        let factor = ((cur_w - pivot).length() / ref_dist).clamp(0.05, 50.0);
                        let sc = |p: Vec3| pivot + (p - pivot) * factor;
                        for sel_id in selection.iter() {
                            if let Some(indices) = tab.cached_entity_items.get(sel_id) {
                                for &idx in indices {
                                    let item = &scene.items[idx];
                                    for c in item.contours.iter().chain(item.strokes.iter()) {
                                        for win in c.points.windows(2) {
                                            let p0 = vp.world_to_screen(sc(win[0]));
                                            let p1 = vp.world_to_screen(sc(win[1]));
                                            preview_ghost_segments.push(((p0.x, p0.y), (p1.x, p1.y)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveTool::Mirror => {
                    if let Some(&p1) = self.tool_points.first() {
                        let a = vp.world_to_screen(p1);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                        let dir = (cur_w - p1).normalized();
                        if dir.length() > 1e-6 {
                            let refl = |v: Vec3| {
                                let rel = v - p1;
                                p1 + dir * (2.0 * Vec3::dot(rel, dir)) - rel
                            };
                            for sel_id in selection.iter() {
                                if let Some(indices) = tab.cached_entity_items.get(sel_id) {
                                    for &idx in indices {
                                        let item = &scene.items[idx];
                                        for c in item.contours.iter().chain(item.strokes.iter()) {
                                            for win in c.points.windows(2) {
                                                let s0 = vp.world_to_screen(refl(win[0]));
                                                let s1 = vp.world_to_screen(refl(win[1]));
                                                preview_ghost_segments.push(((s0.x, s0.y), (s1.x, s1.y)));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                ActiveTool::DimLinear | ActiveTool::DimAligned => {
                    if self.tool_points.len() == 1 {
                        let a = vp.world_to_screen(self.tool_points[0]);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                    } else if self.tool_points.len() >= 2 {
                        let (p1, p2) = (self.tool_points[0], self.tool_points[1]);
                        let (d1, d2, val) = if self.active_tool == ActiveTool::DimLinear {
                            let mid = (p1 + p2) * 0.5;
                            if (cur_w.y - mid.y).abs() >= (cur_w.x - mid.x).abs() {
                                (
                                    Vec3::new(p1.x, cur_w.y, p1.z),
                                    Vec3::new(p2.x, cur_w.y, p2.z),
                                    (p2.x - p1.x).abs(),
                                )
                            } else {
                                (
                                    Vec3::new(cur_w.x, p1.y, p1.z),
                                    Vec3::new(cur_w.x, p2.y, p2.z),
                                    (p2.y - p1.y).abs(),
                                )
                            }
                        } else {
                            let dir = (p2 - p1).normalized();
                            let perp = Vec3::new(-dir.y, dir.x, 0.0);
                            let off = Vec3::dot(cur_w - p1, perp);
                            (p1 + perp * off, p2 + perp * off, (p2 - p1).length())
                        };
                        let sp1 = vp.world_to_screen(p1);
                        let sp2 = vp.world_to_screen(p2);
                        let sd1 = vp.world_to_screen(d1);
                        let sd2 = vp.world_to_screen(d2);
                        preview_ghost_segments.push(((sp1.x, sp1.y), (sd1.x, sd1.y)));
                        preview_ghost_segments.push(((sp2.x, sp2.y), (sd2.x, sd2.y)));
                        preview_segments.push(((sd1.x, sd1.y), (sd2.x, sd2.y)));
                        preview_labels.push((((sd1.x + sd2.x) * 0.5, (sd1.y + sd2.y) * 0.5 - 16.0), format!("{val:.2}")));
                    }
                }
                ActiveTool::MeasureDistance
                | ActiveTool::DimAngular
                | ActiveTool::DimRadial
                | ActiveTool::DimDiametric
                | ActiveTool::Break => {
                    if let Some(&last) = self.tool_points.last() {
                        let a = vp.world_to_screen(last);
                        preview_segments.push(((a.x, a.y), (cur_s.x, cur_s.y)));
                        let d = (cur_w - last).length();
                        let lbl = match self.active_tool {
                            ActiveTool::DimRadial => format!("R{d:.2}"),
                            ActiveTool::DimDiametric => format!("Ø{d:.2}"),
                            _ => format!("{d:.2}"),
                        };
                        preview_labels.push((((a.x + cur_s.x) * 0.5, (a.y + cur_s.y) * 0.5 - 16.0), lbl));
                    }
                }
                _ => {}
            }
        }

        // Insertion ghost preview for Block / Discipline Symbol placement
        if matches!(self.active_tool, ActiveTool::InsertBlock | ActiveTool::InsertSymbol) {
            preview_ghost_segments.extend(self.build_insertion_ghost_screen_segments(&vp));
        }

        // OTRACK horizontal & vertical alignment guide lines + acquired point `+` markers
        let mut otrack_markers = Vec::new();
        if self.aids.otrack {
            if let Some((cx, cy)) = self.cursor_screen {
                let mut anchors = self.otrack_points.clone();
                if let Some(&last) = self.tool_points.last() {
                    anchors.push(last);
                }
                for anchor in anchors {
                    let a = vp.world_to_screen(anchor);
                    otrack_markers.push((a.x, a.y));
                    if (cy - a.y).abs() < 10.0 {
                        otrack_guides.push(((0.0, a.y), (vp.width, a.y)));
                    }
                    if (cx - a.x).abs() < 10.0 {
                        otrack_guides.push(((a.x, 0.0), (a.x, vp.height)));
                    }
                }
            }
        }

        // Polar / Ortho tracking infinite guide ray + live angle/distance readout
        let is_ortho_guide = self.aids.ortho;
        let polar_guide = self.polar_guide_world.map(|(a_w, b_w, deg, dist)| {
            let a_s = vp.world_to_screen(a_w);
            let b_s = vp.world_to_screen(b_w);
            let dx = b_s.x - a_s.x;
            let dy = b_s.y - a_s.y;
            let len = dx.hypot(dy).max(1e-6);
            let ext = vp.width.max(vp.height) * 1.5;
            let end_s = (a_s.x + (dx / len) * ext, a_s.y + (dy / len) * ext);
            PolarGuideRay {
                origin: (a_s.x, a_s.y),
                end: end_s,
                angle_deg: deg,
                distance: dist,
                is_ortho: is_ortho_guide,
            }
        });

        // Snapped grip drag preview line + live mode & delta label
        let grip_mode_lbl = self.grip_edit_mode.label();
        let grip_drag_preview = self.dragging_grip.as_ref().map(|(_, _, orig)| {
            let os = vp.world_to_screen(*orig);
            let target_s = vp.world_to_screen(self.cursor_world);
            let d = (self.cursor_world - *orig).length();
            let ang = (self.cursor_world.y - orig.y)
                .atan2(self.cursor_world.x - orig.x)
                .to_degrees();
            preview_labels.push((
                ((os.x + target_s.x) * 0.5, (os.y + target_s.y) * 0.5 - 16.0),
                format!("[{grip_mode_lbl}] Δ={d:.2} ∠{ang:.1}° (Space=Mode)"),
            ));
            ((os.x, os.y), (target_s.x, target_s.y))
        });

        let (diff_added, diff_changed, diff_removed) = match &self.active_edit_preview {
            Some(ep) => (
                ep.added_ids.clone(),
                ep.changed_ids.clone(),
                ep.removed_ids.clone(),
            ),
            None => (BTreeSet::new(), BTreeSet::new(), BTreeSet::new()),
        };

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
            grip_kinds,
            active_snap: self.active_snap,
            marquee: self.marquee,
            preview_segments,
            preview_circles,
            preview_ghost_segments,
            preview_labels,
            otrack_guides,
            otrack_markers,
            polar_guide,
            grip_drag_preview,
            graph_edges,
            diff_added,
            diff_changed,
            diff_removed,
            hover_highlight_id: self.hover_highlight_entity.clone(),
            hover_overlap_count: self.hover_overlap_count,
            cursor_screen: self.cursor_screen,
            cursor_world: self.cursor_world,
            dynamic_hud,
            active_layout: tab.active_layout.clone(),
            block_editor_name: tab.studio.active_block.clone(),
            projection_mode: self.viewport_projection,
            readonly_snapshot_rev: self.readonly_snapshot_rev,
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
            palette_dock: PaletteDockSide::Left,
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

fn point_in_bounds(p: Vec3, b: Bounds2) -> bool {
    p.x >= b.min_x && p.x <= b.max_x && p.y >= b.min_y && p.y <= b.max_y
}

fn segment_intersects_bounds(a: Vec3, b: Vec3, r: Bounds2) -> bool {
    if point_in_bounds(a, r) || point_in_bounds(b, r) {
        return true;
    }
    let c0 = Vec3::xy(r.min_x, r.min_y);
    let c1 = Vec3::xy(r.max_x, r.min_y);
    let c2 = Vec3::xy(r.max_x, r.max_y);
    let c3 = Vec3::xy(r.min_x, r.max_y);
    segment_intersection_2d(a, b, c0, c1).is_some()
        || segment_intersection_2d(a, b, c1, c2).is_some()
        || segment_intersection_2d(a, b, c2, c3).is_some()
        || segment_intersection_2d(a, b, c3, c0).is_some()
}

pub(crate) fn point_to_segment_dist_2d(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let near = closest_point_on_segment_2d(p, a, b);
    (p.x - near.x).hypot(p.y - near.y)
}

pub(crate) fn closest_point_on_segment_2d(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        return a;
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    Vec3::new(a.x + t * abx, a.y + t * aby, a.z)
}

pub(crate) fn segment_intersection_2d(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Option<Vec3> {
    let r_x = b.x - a.x;
    let r_y = b.y - a.y;
    let s_x = d.x - c.x;
    let s_y = d.y - c.y;
    let denom = r_x * s_y - r_y * s_x;
    if denom.abs() < 1e-9 {
        return None;
    }
    let qp_x = c.x - a.x;
    let qp_y = c.y - a.y;
    let t = (qp_x * s_y - qp_y * s_x) / denom;
    let u = (qp_x * r_y - qp_y * r_x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(Vec3::new(a.x + t * r_x, a.y + t * r_y, a.z))
    } else {
        None
    }
}

pub(crate) fn line_intersection_infinite_2d(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Option<Vec3> {
    let r_x = b.x - a.x;
    let r_y = b.y - a.y;
    let s_x = d.x - c.x;
    let s_y = d.y - c.y;
    let denom = r_x * s_y - r_y * s_x;
    if denom.abs() < 1e-9 {
        return None;
    }
    let qp_x = c.x - a.x;
    let qp_y = c.y - a.y;
    let t = (qp_x * s_y - qp_y * s_x) / denom;
    Some(Vec3::new(a.x + t * r_x, a.y + t * r_y, a.z))
}

pub(crate) fn circumcircle_2d(p1: Vec3, p2: Vec3, p3: Vec3) -> Option<(Vec3, f64)> {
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

pub(crate) fn read_vec3(props: &BTreeMap<String, ShadowValue>, key: &str) -> Option<Vec3> {
    let ShadowValue::Structure(st) = props.get(key)? else {
        return None;
    };
    let get = |k: &str| match st.fields.get(k)? {
        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
        _ => None,
    };
    Some(Vec3::new(get("X")?, get("Y")?, get("Z").unwrap_or(0.0)))
}

pub(crate) fn translate_object_properties(props: &mut BTreeMap<String, ShadowValue>, delta: Vec3) {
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

pub(crate) fn affine_transform_object_properties(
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
    let delta_deg = sin_a.atan2(cos_a).to_degrees();
    for key in ["StartPoint", "EndPoint", "Center", "Position"] {
        if let Some(v) = read_vec3(props, key) {
            props.insert(key.into(), ShadowValue::from_vec3(xform(v), false));
        }
    }
    for key in ["Radius", "MajorAxis", "MinorAxis", "Height"] {
        if let Some(ShadowValue::Atom(a)) = props.get(key) {
            if let Ok(v) = a.text.parse::<f64>() {
                props.insert(key.into(), ShadowValue::from_f64((v * scale).max(0.01)));
            }
        }
    }
    if let Some(sc_v) = read_vec3(props, "Scale") {
        props.insert(
            "Scale".into(),
            ShadowValue::from_vec3(
                Vec3::new(
                    (sc_v.x * scale).max(0.01),
                    (sc_v.y * scale).max(0.01),
                    (sc_v.z * scale).max(0.01),
                ),
                false,
            ),
        );
    }
    if delta_deg.abs() > 1e-6 {
        if let Some(ShadowValue::Atom(a)) = props.get("Rotation") {
            if let Ok(r) = a.text.parse::<f64>() {
                props.insert(
                    "Rotation".into(),
                    ShadowValue::from_f64((r + delta_deg).rem_euclid(360.0)),
                );
            }
        }
        // Arc StartAngle & EndAngle (only when Radius exists so Ellipse 0..360 stays intact)
        if props.contains_key("Radius") {
            for key in ["StartAngle", "EndAngle"] {
                if let Some(ShadowValue::Atom(a)) = props.get(key) {
                    if let Ok(ang) = a.text.parse::<f64>() {
                        props.insert(
                            key.into(),
                            ShadowValue::from_f64((ang + delta_deg).rem_euclid(360.0)),
                        );
                    }
                }
            }
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = props.get_mut("Vertexes") {
        for item in &mut seq.items {
            if let ShadowValue::Structure(st) = item {
                if let Some(v) = read_vec3(&st.fields, "Position") {
                    st.fields
                        .insert("Position".into(), ShadowValue::from_vec3(xform(v), true));
                } else if let (Some(x), Some(y)) = (
                    st.fields.get("X").and_then(|v| match v {
                        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                        _ => None,
                    }),
                    st.fields.get("Y").and_then(|v| match v {
                        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                        _ => None,
                    }),
                ) {
                    let z = st
                        .fields
                        .get("Z")
                        .and_then(|v| match v {
                            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    *item = ShadowValue::from_vec3(xform(Vec3::new(x, y, z)), false);
                }
            }
        }
    }
}

fn mirror_object_properties(
    props: &mut BTreeMap<String, ShadowValue>,
    p1: Vec3,
    dir: Vec3,
    mirr_text: bool,
) {
    let reflect = |v: Vec3| -> Vec3 {
        let rel = v - p1;
        let proj = dir * Vec3::dot(rel, dir);
        p1 + proj * 2.0 - rel
    };
    let axis_deg = dir.y.atan2(dir.x).to_degrees();
    let reflect_deg = |deg: f64| (2.0 * axis_deg - deg).rem_euclid(360.0);

    for key in ["StartPoint", "EndPoint", "Center", "Position"] {
        if let Some(v) = read_vec3(props, key) {
            props.insert(key.into(), ShadowValue::from_vec3(reflect(v), false));
        }
    }
    // Mirror Arc angles & swap start/end so CCW sweep matches reflected geometry
    if props.contains_key("Radius") {
        let sa = props.get("StartAngle").and_then(|v| match v {
            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
            _ => None,
        });
        let ea = props.get("EndAngle").and_then(|v| match v {
            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
            _ => None,
        });
        if let (Some(s), Some(e)) = (sa, ea) {
            props.insert("StartAngle".into(), ShadowValue::from_f64(reflect_deg(e)));
            props.insert("EndAngle".into(), ShadowValue::from_f64(reflect_deg(s)));
        }
    }
    // Mirror Ellipse & Insert rotation (and Text/MText rotation when MIRRTEXT=1)
    let is_text = props.contains_key("Value") && props.contains_key("Height");
    if (!is_text || mirr_text) && props.contains_key("Rotation") {
        if let Some(ShadowValue::Atom(a)) = props.get("Rotation") {
            if let Ok(r) = a.text.parse::<f64>() {
                props.insert("Rotation".into(), ShadowValue::from_f64(reflect_deg(r)));
            }
        }
    }
    if let Some(ShadowValue::Sequence(seq)) = props.get_mut("Vertexes") {
        for item in &mut seq.items {
            if let ShadowValue::Structure(st) = item {
                if let Some(v) = read_vec3(&st.fields, "Position") {
                    st.fields
                        .insert("Position".into(), ShadowValue::from_vec3(reflect(v), true));
                } else if let (Some(x), Some(y)) = (
                    st.fields.get("X").and_then(|v| match v {
                        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                        _ => None,
                    }),
                    st.fields.get("Y").and_then(|v| match v {
                        ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                        _ => None,
                    }),
                ) {
                    let z = st
                        .fields
                        .get("Z")
                        .and_then(|v| match v {
                            ShadowValue::Atom(a) => a.text.parse::<f64>().ok(),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    *item = ShadowValue::from_vec3(reflect(Vec3::new(x, y, z)), false);
                }
            }
        }
    }
}

#[cfg(test)]
mod spatial_grid_tests {
    use super::*;
    use netdxf_shadow_rendering::RenderItem;

    #[test]
    fn spatial_grid_retains_empty_bounds_items_and_arc_centers_outside_curve_aabb() {
        let mut items = Vec::new();
        let mut objects: BTreeMap<ObjectId, Arc<ShadowObject>> = BTreeMap::new();
        for i in 0..70 {
            let x = (i as f64) * 10.0;
            items.push(RenderItem {
                key: format!("line-{i}"),
                entity: ObjectId::new(format!("e{i}")),
                bounds: Bounds2::new(x, 0.0, x + 5.0, 5.0),
                ..RenderItem::default()
            });
        }
        // Empty-bounds item
        let empty_idx = items.len();
        items.push(RenderItem {
            key: "empty-item".into(),
            entity: ObjectId::new("empty1"),
            bounds: Bounds2::EMPTY,
            ..RenderItem::default()
        });
        // Arc whose curve lies near (650..700, 0..5) but whose Center lies far away at (10, 50)
        let arc_idx = items.len();
        let arc_id = ObjectId::new("arc1");
        items.push(RenderItem {
            key: "arc-item".into(),
            entity: arc_id.clone(),
            bounds: Bounds2::new(650.0, 0.0, 700.0, 5.0),
            ..RenderItem::default()
        });
        let mut arc_obj = ShadowObject::new(arc_id.clone(), "Arc");
        arc_obj
            .properties
            .insert("Center".into(), ShadowValue::from_vec3(Vec3::xy(10.0, 50.0), false));
        objects.insert(arc_id, Arc::new(arc_obj));

        let scene = RenderScene {
            document_id: "grid-doc".into(),
            revision: 1,
            layout: "Model".into(),
            items,
            diagnostics: Vec::new(),
            bounds: Bounds2::new(0.0, 0.0, 700.0, 100.0),
            scene_generation: 1,
        };
        let snap = ShadowSnapshot::new(
            "grid-doc",
            1,
            ObjectId::new("root"),
            objects,
            BTreeSet::new(),
            Vec::new(),
        );
        let grid = SceneSpatialGrid::build(&scene, &snap);
        assert!(grid.active);

        let mut out = Vec::new();
        grid.query(Bounds2::new(8.0, 48.0, 12.0, 52.0), scene.items.len(), &mut out);
        assert!(out.contains(&empty_idx), "empty-bounds item must be returned via overflow");
        assert!(out.contains(&arc_idx), "Arc must be returned when querying near its Center");
    }
}
