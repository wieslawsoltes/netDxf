#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{ObjectId, ShadowSnapshot, Vec3};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadScene, CadSceneBuilder, SceneOptions};
#[allow(unused_imports)]
use netdxf_shadow_netdxf::{ShadowCaptureOptions, ShadowSession};
#[allow(unused_imports)]
use netdxf_shadow_rendering::{RenderCompileOptions, RenderCompiler, RenderScene};
#[allow(unused_imports)]
use netdxf_shadow_samples::StudioSamples;
#[allow(unused_imports)]
use netdxf_shadow_workflows::IWorkflowDriver;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use std::collections::BTreeMap;
#[allow(unused_imports)]
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AnnotationViewRequest {
    pub mode: String,
    pub scale: f64,
    pub paper_units: f64,
    pub drawing_units: f64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAttributeDefinitionOperation {
    pub action: String,
    pub block: String,
    pub tag: String,
    pub prompt: Option<String>,
    pub default: Option<String>,
    pub height: Option<f64>,
    pub rotation: Option<f64>,
    pub position: Option<Vec3>,
    pub flags: Option<i32>,
    pub changes: Value,
    pub convert_text_modes: bool,
    pub update_existing: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAttributeDefinitionRequest {
    pub block: String,
    pub definition: Option<String>,
    pub revision: Option<i64>,
    pub operations: Vec<CadAttributeDefinitionOperation>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAttributeRequest {
    pub entity: ObjectId,
    pub insert: ObjectId,
    pub revision: i64,
    pub tag: String,
    pub value: String,
    pub attributes: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockCreateRequest {
    pub name: String,
    pub origin: Vec3,
    pub base_point: Vec3,
    pub description: String,
    pub disposition: String,
    pub layer: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockBeginRequest {
    pub name: String,
    pub block: String,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockFinishRequest {
    pub commit: bool,
    pub save: bool,
    pub discard: bool,
    pub revision: Option<i64>,
    pub target_revision: Option<i64>,
    pub synchronize_attributes: bool,
    pub remove_orphan_attributes: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockLibraryOperation {
    pub action: String,
    pub block: String,
    pub source_name: String,
    pub name: String,
    pub library_id: Option<String>,
    pub block_conflict: String,
    pub resource_conflict: String,
    pub content_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockLibraryExportRequest {
    pub blocks: Vec<String>,
    pub block: String,
    pub binary: bool,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockLibrarySummary {
    pub id: String,
    pub name: String,
    pub block: String,
    pub revision: i64,
    pub blocks: usize,
    pub block_count: usize,
    pub resources: usize,
    pub details_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadCommandRequest {
    pub command: String,
    pub arguments: Value,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSelectionRequest {
    pub ids: Vec<ObjectId>,
    pub entities: Vec<ObjectId>,
    pub entity: Option<ObjectId>,
    pub mode: String,
    pub first: Option<Vec3>,
    pub second: Option<Vec3>,
    pub tolerance: Option<f64>,
    pub extend: bool,
    pub remove: bool,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadGripRequest {
    pub entity: ObjectId,
    pub grip: String,
    pub grip_key: String,
    pub target: Vec3,
    pub position: Vec3,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerRequest {
    pub name: String,
    pub layer: Option<String>,
    pub revision: Option<i64>,
    pub visible: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAssignLayerRequest {
    pub entities: Vec<ObjectId>,
    pub layer: String,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSnapRequest {
    pub point: Vec3,
    pub anchor: Option<Vec3>,
    pub tolerance: f64,
    pub exclude_selection: bool,
    pub modes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockDefinitionRequest {
    pub name: String,
    pub definition: Option<String>,
    pub revision: Option<i64>,
    pub origin: Vec3,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadBlockRenameRequest {
    pub old_name: String,
    pub new_name: String,
    pub block: String,
    pub name: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadHatchAuthoringRequest {
    pub layer: String,
    pub pattern: String,
    pub hatch: Option<Value>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadHatchPatternRequest {
    pub pattern: String,
    pub scale: f64,
    pub entities: Vec<ObjectId>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StudioEditPreviewToolRequest {
    pub operation: String,
    pub arguments: Value,
    pub identity: Option<StudioRequestIdentity>,
    pub request: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StudioApplyEditPreviewToolRequest {
    pub token: String,
    pub identity: Option<StudioRequestIdentity>,
    pub request: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadPreviewProperty {
    pub entity: ObjectId,
    pub property: String,
    pub value: String,
    pub name: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAttributeSyncOperation {
    pub insert_id: ObjectId,
    pub tag: String,
    pub block: String,
    pub convert_text_modes: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadAttributeSyncSummary {
    pub block: Option<ObjectId>,
    pub block_name: String,
    pub synced: usize,
    pub added: usize,
    pub removed: usize,
    pub retained: usize,
    pub removed_x_data: usize,
    pub text_conversions: usize,
    pub reference_count: usize,
    pub references: Vec<ObjectId>,
    pub details_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadEditOperation {
    pub kind: String,
    pub entity: ObjectId,
    pub property: String,
    pub value: Value,
    pub command: Option<CadCommandRequest>,
    pub layer: Option<CadLayerRequest>,
    pub insert: Option<CadInsertOperation>,
    pub resource: Option<CadResourceRequest>,
    pub block_library: Option<CadBlockLibraryOperation>,
    pub attribute_definitions: Option<CadAttributeDefinitionRequest>,
    pub attribute_sync: Option<CadAttributeSyncOperation>,
    pub module: Option<String>,
    pub module_command: Option<CadModuleExecuteRequest>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadEditPreviewRequest {
    pub operations: Vec<CadEditOperation>,
    pub description: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadEditPreviewTokenRequest {
    pub token: String,
    pub preview_id: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GraphQueryRequest {
    pub root: Option<ObjectId>,
    pub max_depth: usize,
    pub tool: Option<String>,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadHealthRequest {
    pub layout: String,
    pub options: Value,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadHealthSelectRequest {
    pub issue_id: String,
    pub report_id: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadInsertPreviewRequest {
    pub block: String,
    pub insert: Option<String>,
    pub position: Vec3,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub scale_z: f64,
    pub width: u32,
    pub height: u32,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadInsertPreviewResult {
    pub valid: bool,
    pub entity_count: usize,
    pub revision: i64,
    pub anchor: Vec3,
    pub image_bounds: netdxf_shadow::Bounds2,
    pub items: usize,
    pub svg: String,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadInsertOperation {
    pub block: String,
    pub position: Vec3,
    pub rotation: f64,
    pub command: Option<String>,
    pub attributes: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadInsertRequest {
    pub operation: CadInsertOperation,
    pub insert: Option<CadInsertOperation>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerIsolationRequest {
    pub layers: Vec<String>,
    pub isolation: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerStatePreviewRequest {
    pub name: String,
    pub text: String,
    pub revision: i64,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerStateImportRequest {
    pub payload: Value,
    pub token: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerStateExport {
    pub name: String,
    pub file_name: String,
    pub text: String,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerStatePreview {
    pub name: String,
    pub affected_layers: usize,
    pub layer_count: usize,
    pub current_layer: String,
    pub restore_mask: i32,
    pub replaces_existing: bool,
    pub conflicts: Vec<String>,
    pub notice: Option<String>,
    pub revision: i64,
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LinetypeViewRequest {
    pub scale: f64,
    pub alignment: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleConnectivityRequest {
    pub module_id: String,
    pub module: String,
    pub layout: Option<String>,
    pub operation: Option<String>,
    pub graph_key: Option<String>,
    pub workspace_id: Option<String>,
    pub revision: Option<i64>,
    pub direction: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub tolerance: Option<f64>,
    pub limit: Option<usize>,
    pub maximum_depth: Option<usize>,
    pub maximum_visits: Option<usize>,
    pub node_offset: usize,
    pub edge_offset: usize,
    pub component_offset: usize,
    pub issue_offset: usize,
    pub condensation_offset: usize,
    pub critical_connection_offset: usize,
    pub assessment_offset: usize,
    pub before_visit_offset: usize,
    pub after_visit_offset: usize,
    pub exclusion_offset: usize,
    pub loop_offset: usize,
    pub loop_step_offset: usize,
    pub port_structure_offset: usize,
    pub strong_component_offset: usize,
    pub visit_offset: usize,
    pub scope_offset: usize,
    pub walk_offset: usize,
    pub excluded_ports: Vec<String>,
    pub excluded_connections: Vec<usize>,
    pub include_structure: bool,
    pub include_isolation: bool,
    pub options: Value,
    pub structure_options: Value,
    pub isolation_options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadConnectivityPage {
    pub total: usize,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub items: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadConnectivityWalkSummary {
    pub source: String,
    pub target: Option<String>,
    pub direction: String,
    pub status: String,
    pub visited: usize,
    pub visited_count: usize,
    pub examined_edges: usize,
    pub path_length: Option<usize>,
    pub complete: bool,
    pub scope_complete: bool,
    pub depth_limit_reached: bool,
    pub visit_limit_reached: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleConnectivityResult {
    pub document_id: String,
    pub workspace_id: Option<String>,
    pub revision: i64,
    pub view_version: i64,
    pub module: String,
    pub layout: String,
    pub operation: Option<String>,
    pub graph_key: Option<String>,
    pub nodes: usize,
    pub connections: usize,
    pub edges: usize,
    pub components: usize,
    pub issues: usize,
    pub issues_complete: bool,
    pub complete: bool,
    pub declarations_complete: bool,
    pub scan_complete: bool,
    pub records_scanned: usize,
    pub objects_visited: usize,
    pub condensation: usize,
    pub critical_connections: usize,
    pub assessments: usize,
    pub before_visits: usize,
    pub after_visits: usize,
    pub exclusions: usize,
    pub loops: usize,
    pub loop_steps: usize,
    pub port_structures: usize,
    pub strong_components: usize,
    pub visits: usize,
    pub record_count: usize,
    pub limitations: Vec<String>,
    pub options: Value,
    pub walk: Option<CadConnectivityWalkSummary>,
    pub structure: Option<CadConnectivityStructureSummary>,
    pub isolation: Option<CadConnectivityIsolationSummary>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadConnectivityStructureSummary {
    pub components: usize,
    pub bridges: usize,
    pub scope_complete: bool,
    pub loop_search_complete: bool,
    pub loop_limit_reached: bool,
    pub proof_limit_reached: bool,
    pub search_limit_reached: bool,
    pub search_work: usize,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadConnectivityIsolationSummary {
    pub isolated: bool,
    pub source: Option<String>,
    pub target: Option<String>,
    pub direction: Option<String>,
    pub before: usize,
    pub after: usize,
    pub scope_complete: bool,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleScheduleRequest {
    pub module_id: String,
    pub module: String,
    pub schedule_key: Option<String>,
    pub revision: Option<i64>,
    pub limit: Option<usize>,
    pub row_offset: usize,
    pub group_offset: usize,
    pub issue_offset: usize,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSchedulePage {
    pub total: usize,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub items: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleScheduleResult {
    pub document_id: String,
    pub workspace_id: Option<String>,
    pub revision: i64,
    pub view_version: i64,
    pub schedule_key: Option<String>,
    pub module: String,
    pub layout: String,
    pub drawing_units: String,
    pub rows: usize,
    pub groups: usize,
    pub issues: usize,
    pub invalid_records: usize,
    pub objects_visited: usize,
    pub records_scanned: usize,
    pub scan_complete: bool,
    pub complete: bool,
    pub limitations: Vec<String>,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleToggleRequest {
    pub module_id: String,
    pub module: String,
    pub revision: Option<i64>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleCatalogRequest {
    pub module_id: String,
    pub module: String,
    pub query: Option<String>,
    pub category: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleAnalysisRequest {
    pub module_id: String,
    pub module: String,
    pub revision: i64,
    pub options: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadModuleExecuteRequest {
    pub module_id: String,
    pub module: String,
    pub revision: Option<i64>,
    pub command: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StudioRevisionNotice {
    pub document_id: String,
    pub workspace_id: Option<String>,
    pub server_id: Option<String>,
    pub revision: i64,
    pub source_revision: i64,
    pub view_version: i64,
    pub change_version: i64,
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PerspectiveViewRequest {
    pub eye: Vec3,
    pub target: Vec3,
    pub mode: String,
    pub work_plane_z: f64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PerspectiveMoveRequest {
    pub delta: Vec3,
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
    pub revision: Option<i64>,
    pub definition: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadResourceRequest {
    pub kind: String,
    pub name: String,
    pub resource: Option<Value>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadLayerStateRequest {
    pub name: String,
    pub action: String,
    pub state: Option<Value>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSaveRequest {
    pub format: String,
    pub version: Option<String>,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSelectionCandidatesRequest {
    pub point: Vec3,
    pub tolerance: f64,
    pub layout: String,
    pub limit: usize,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSelectionPreviewPath {
    pub points: Vec<Vec3>,
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSelectionCandidate {
    pub entity: ObjectId,
    pub leaf_entity: Option<ObjectId>,
    pub handle: String,
    pub r#type: String,
    pub leaf_type: Option<String>,
    pub layer: String,
    pub occurrence: String,
    pub label: String,
    pub argb: u32,
    pub bounds: netdxf_shadow::Bounds2,
    pub preview: Vec<CadSelectionPreviewPath>,
    pub preview_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSelectionCandidatesResult {
    pub document_id: String,
    pub workspace_id: Option<String>,
    pub layout: String,
    pub revision: i64,
    pub view_version: i64,
    pub change_version: i64,
    pub truncated: bool,
    pub candidates: Vec<CadSelectionCandidate>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TransformRequest {
    pub entities: Vec<ObjectId>,
    pub delta: Vec3,
    pub operation: String,
    pub revision: Option<i64>,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub angle: f64,
    pub factor: f64,
    pub amount: f64,
    pub second_x: f64,
    pub second_y: f64,
    pub copy: bool,
    pub definition: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadWorkflowStartRequest {
    pub name: String,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadWorkflowReplayRequest {
    pub scenario: Value,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ForkRequest {
    pub branch_name: String,
    pub name: String,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorkspaceRequest {
    pub branch_name: String,
    pub id: String,
    pub revision: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BranchDeleteRequest {
    pub branch_name: String,
    pub id: String,
    pub revision: i64,
    pub branch_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MergePreviewRequest {
    pub source_branch: String,
    pub branch_id: String,
    pub choice: String,
    pub document_id: String,
    pub incoming_revision: i64,
    pub target_revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MergeApplyRequest {
    pub source_branch: String,
    pub branch_id: String,
    pub plan_id: String,
    pub document_id: String,
    pub incoming_revision: i64,
    pub target_revision: i64,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StudioRequestIdentity {
    pub document_id: String,
    pub workspace_id: Option<String>,
    pub view_version: i64,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RevisionRequest {
    pub expected_revision: i64,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PickRequest {
    pub point: Vec3,
    pub tolerance: f64,
    pub revision: i64,
    pub x: f64,
    pub y: f64,
    pub extend: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SelectRequest {
    pub ids: Vec<ObjectId>,
    pub revision: i64,
    pub key: String,
    pub extend: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MoveRequest {
    pub ids: Vec<ObjectId>,
    pub delta: Vec3,
    pub revision: i64,
    pub x: f64,
    pub y: f64,
    pub definition: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PropertyRequest {
    pub entity: ObjectId,
    pub id: String,
    pub revision: i64,
    pub property: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LayoutRequest {
    pub layout: String,
    pub name: String,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AddRequest {
    pub entity_type: String,
    pub kind: String,
    pub revision: i64,
    pub x: f64,
    pub y: f64,
    pub properties: Value,
}

pub struct StudioJson;

impl StudioJson {
    pub fn create_options() -> Value {
        serde_json::json!({ "camelCase": true })
    }

    pub fn create_response_options() -> Value {
        serde_json::json!({ "camelCase": true })
    }
}

pub struct StudioSubscription {
    pub id: u64,
}

impl StudioSubscription {
    pub fn reader(&self) -> u64 {
        self.id
    }
}

/// Interactive CAD Studio controller for a single document.
pub struct Studio {
    pub document_id: String,
    pub session: ShadowSession,
    pub scene_builder: CadSceneBuilder,
    pub render_compiler: RenderCompiler,
    pub selection: Vec<ObjectId>,
    pub active_block: Option<String>,
    pub subscriptions: Vec<u64>,
    pub edit_previews: BTreeMap<String, netdxf_shadow::ShadowGraphPatch>,
    pub branches: BTreeMap<String, Arc<ShadowSnapshot>>,
    pub loaded_fonts: BTreeMap<String, Vec<u8>>,
    pub big_font_maps: BTreeMap<String, String>,
    pub imported_layer_states: BTreeMap<String, String>,
    next_subscription_id: u64,
}

impl Studio {
    fn default_scene_builder() -> CadSceneBuilder {
        let mut builder = CadSceneBuilder::new();
        builder.add_projector(Box::new(
            netdxf_shadow_dimensions::DimensionEntityProjector::default(),
        ));
        builder.add_projector(Box::new(
            netdxf_shadow_rendering_shx::ShxEntityProjector::default(),
        ));
        builder
    }

    pub fn from_sample(document_id: impl Into<String>, sample_name: &str) -> Self {
        let doc_id = document_id.into();
        let doc = StudioSamples::create(sample_name);
        let session =
            ShadowSession::from_document(&doc, doc_id.clone(), ShadowCaptureOptions::default());
        Self {
            document_id: doc_id,
            session,
            scene_builder: Self::default_scene_builder(),
            render_compiler: RenderCompiler::new(),
            selection: Vec::new(),
            active_block: None,
            subscriptions: Vec::new(),
            edit_previews: BTreeMap::new(),
            branches: BTreeMap::new(),
            loaded_fonts: BTreeMap::new(),
            big_font_maps: BTreeMap::new(),
            imported_layer_states: BTreeMap::new(),
            next_subscription_id: 1,
        }
    }

    pub fn from_dxf_bytes(
        document_id: impl Into<String>,
        bytes: &[u8],
    ) -> Result<Self, netdxf::DxfError> {
        let doc_id = document_id.into();
        let doc = netdxf::DxfDocument::load_from_bytes(bytes)?;
        let session =
            ShadowSession::from_document(&doc, doc_id.clone(), ShadowCaptureOptions::default());
        Ok(Self {
            document_id: doc_id,
            session,
            scene_builder: Self::default_scene_builder(),
            render_compiler: RenderCompiler::new(),
            selection: Vec::new(),
            active_block: None,
            subscriptions: Vec::new(),
            edit_previews: BTreeMap::new(),
            branches: BTreeMap::new(),
            loaded_fonts: BTreeMap::new(),
            big_font_maps: BTreeMap::new(),
            imported_layer_states: BTreeMap::new(),
            next_subscription_id: 1,
        })
    }

    pub fn export_dxf_bytes(&self, is_binary: bool) -> Result<Vec<u8>, netdxf::DxfError> {
        let mut doc = netdxf::DxfDocument::new();
        self.session.write_back(&mut doc);
        doc.save_to_bytes(is_binary)
    }

    pub fn current_snapshot(&self) -> Arc<ShadowSnapshot> {
        netdxf_shadow::IShadowStore::current(&self.session)
    }

    pub fn build_cad_scene(&mut self, layout: &str) -> CadScene {
        let snap = self.current_snapshot();
        self.scene_builder.build(
            &snap,
            &SceneOptions {
                layout: layout.into(),
                ..Default::default()
            },
        )
    }

    pub fn compile_render_scene(&mut self, layout: &str) -> RenderScene {
        let cad = self.build_cad_scene(layout);
        let mut scene = self
            .render_compiler
            .compile(&cad, &RenderCompileOptions::default());
        if !layout.is_empty() && !layout.eq_ignore_ascii_case("Model") {
            let snap = self.current_snapshot();
            let model_cad = self.build_cad_scene("Model");
            let model_scene = self
                .render_compiler
                .compile(&model_cad, &RenderCompileOptions::default());
            netdxf_shadow_rendering::PaperSpaceCompiler::new().compose_for_layout(
                &snap,
                layout,
                &model_scene,
                &mut scene,
                &netdxf_shadow_rendering::PaperSpaceOptions::default(),
            );
        }
        scene.scene_generation = netdxf_shadow_rendering::next_render_scene_generation();
        scene
    }

    pub fn active_subscriptions(&self) -> usize {
        self.subscriptions.len()
    }

    pub fn subscribe(&mut self) -> StudioSubscription {
        let id = self.next_subscription_id;
        self.next_subscription_id += 1;
        self.subscriptions.push(id);
        StudioSubscription { id }
    }

    pub fn unsubscribe(&mut self, sub: &StudioSubscription) -> bool {
        if let Some(idx) = self.subscriptions.iter().position(|&x| x == sub.id) {
            self.subscriptions.remove(idx);
            true
        } else {
            false
        }
    }

    pub fn select(&mut self, request: &CadSelectionRequest) -> Vec<ObjectId> {
        match request.mode.as_str() {
            "add" => {
                for id in &request.ids {
                    if !self.selection.contains(id) {
                        self.selection.push(id.clone());
                    }
                }
            }
            "remove" => {
                self.selection.retain(|id| !request.ids.contains(id));
            }
            "clear" => self.selection.clear(),
            _ => self.selection = request.ids.clone(),
        }
        self.selection.clone()
    }

    pub fn cad_begin_block(&mut self, request: &CadBlockBeginRequest) {
        self.active_block = Some(request.name.clone());
    }

    pub fn cad_finish_block(&mut self, request: &CadBlockFinishRequest) -> Option<String> {
        let finished = self.active_block.take();
        if request.discard {
            self.edit_previews.clear();
        }
        finished
    }

    pub fn block_root(&self) -> Option<&str> {
        self.active_block.as_deref()
    }

    pub fn cad_block_libraries(&self) -> CadBlockLibrarySummary {
        let snap = self.current_snapshot();
        let count = snap
            .objects
            .values()
            .filter(|o| o.short_type() == "Block")
            .count();
        CadBlockLibrarySummary {
            blocks: count,
            block_count: count,
            ..Default::default()
        }
    }

    pub fn cad_assign_layer(&mut self, request: &CadAssignLayerRequest) -> usize {
        let snap = self.current_snapshot();
        let mut changes = Vec::new();
        for id in &request.entities {
            if let Some(existing) = snap.objects.get(id) {
                let mut updated = (**existing).clone();
                updated.properties.insert(
                    "Layer".into(),
                    netdxf_shadow::ShadowValue::from_string(request.layer.clone()),
                );
                changes.push(netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }
        let count = changes.len();
        if !changes.is_empty() {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
        }
        count
    }

    pub fn add(&mut self, request: &AddRequest) -> Option<ObjectId> {
        let snap = self.current_snapshot();
        let new_id = ObjectId::new(format!("E_{}", snap.objects.len() + 1));
        let mut obj = netdxf_shadow::ShadowObject::new(new_id.clone(), request.entity_type.clone());
        if let Some(map) = request.properties.as_object() {
            for (k, v) in map {
                let sv = match v {
                    Value::Bool(b) => netdxf_shadow::ShadowValue::from_bool(*b),
                    Value::Number(n) => {
                        netdxf_shadow::ShadowValue::from_f64(n.as_f64().unwrap_or(0.0))
                    }
                    Value::String(s) => netdxf_shadow::ShadowValue::from_string(s.clone()),
                    _ => netdxf_shadow::ShadowValue::null(),
                };
                obj.properties.insert(k.clone(), sv);
            }
        }
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: new_id.clone(),
                before: None,
                after: Some(obj),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).ok()?;
        Some(new_id)
    }

    pub fn layers(&self) -> Vec<String> {
        let snap = self.current_snapshot();
        snap.objects
            .values()
            .filter(|o| o.short_type() == "Layer")
            .map(|o| snap.read(o.id.clone()).field("Name").text().to_string())
            .collect()
    }

    pub fn layouts(&self) -> Vec<String> {
        let snap = self.current_snapshot();
        snap.objects
            .values()
            .filter(|o| o.short_type() == "Layout")
            .map(|o| snap.read(o.id.clone()).field("Name").text().to_string())
            .collect()
    }

    pub fn blocks(&self) -> Vec<String> {
        let snap = self.current_snapshot();
        snap.objects
            .values()
            .filter(|o| o.short_type() == "Block")
            .map(|o| snap.read(o.id.clone()).field("Name").text().to_string())
            .collect()
    }

    pub fn cad_health(&mut self, request: &CadHealthRequest) -> Vec<String> {
        let layout = if request.layout.is_empty() {
            "Model"
        } else {
            &request.layout
        };
        let scene = self.build_cad_scene(layout);
        let mut issues = Vec::new();
        for occ in &scene.occurrences {
            if occ.geometry.contours.is_empty() {
                issues.push(format!("empty_geometry:{}", occ.entity));
            }
        }
        issues
    }

    pub fn cad_grips(&self, entity: &ObjectId) -> Vec<Vec3> {
        self.cad_typed_grips(entity)
            .into_iter()
            .map(|(_, pt)| pt)
            .collect()
    }

    /// Returns typed CAD grips `(kind, world_pos)` for `entity` without dropping `(0,0,0)` origins.
    /// Kinds: `"Endpoint"`, `"Midpoint"`, `"Center"`, `"Quadrant"`, `"Vertex"`, `"Axis"`, `"Insertion"`.
    pub fn cad_typed_grips(&self, entity: &ObjectId) -> Vec<(&'static str, Vec3)> {
        let snap = self.current_snapshot();
        let Some(obj) = snap.objects.get(entity) else {
            return Vec::new();
        };
        let r = snap.read(entity.clone());
        let mut grips = Vec::new();
        match obj.short_type() {
            "Line" => {
                if obj.properties.contains_key("StartPoint") && obj.properties.contains_key("EndPoint") {
                    let s = r.field("StartPoint").vector(Vec3::ZERO);
                    let e = r.field("EndPoint").vector(Vec3::ZERO);
                    grips.push(("Endpoint", s));
                    grips.push(("Midpoint", (s + e) * 0.5));
                    grips.push(("Endpoint", e));
                }
            }
            "Circle" => {
                if obj.properties.contains_key("Center") {
                    let c = r.field("Center").vector(Vec3::ZERO);
                    let rad = r.field("Radius").number(0.0).max(0.0);
                    grips.push(("Center", c));
                    if rad > 1e-6 {
                        grips.push(("Quadrant", Vec3::new(c.x + rad, c.y, c.z)));
                        grips.push(("Quadrant", Vec3::new(c.x - rad, c.y, c.z)));
                        grips.push(("Quadrant", Vec3::new(c.x, c.y + rad, c.z)));
                        grips.push(("Quadrant", Vec3::new(c.x, c.y - rad, c.z)));
                    }
                }
            }
            "Arc" => {
                if obj.properties.contains_key("Center") {
                    let c = r.field("Center").vector(Vec3::ZERO);
                    let rad = r.field("Radius").number(0.0).max(0.0);
                    let sa = r.field("StartAngle").number(0.0).to_radians();
                    let ea = r.field("EndAngle").number(90.0).to_radians();
                    let mut sweep = (ea - sa).rem_euclid(std::f64::consts::TAU);
                    if sweep < 1e-6 {
                        sweep = std::f64::consts::TAU;
                    }
                    let ma = sa + sweep * 0.5;
                    grips.push(("Center", c));
                    if rad > 1e-6 {
                        grips.push(("Endpoint", Vec3::new(c.x + rad * sa.cos(), c.y + rad * sa.sin(), c.z)));
                        grips.push(("Midpoint", Vec3::new(c.x + rad * ma.cos(), c.y + rad * ma.sin(), c.z)));
                        grips.push(("Endpoint", Vec3::new(c.x + rad * ea.cos(), c.y + rad * ea.sin(), c.z)));
                    }
                }
            }
            "Ellipse" => {
                if obj.properties.contains_key("Center") {
                    let c = r.field("Center").vector(Vec3::ZERO);
                    let maj = (r.field("MajorAxis").number(0.0) * 0.5).max(0.0);
                    let min = (r.field("MinorAxis").number(0.0) * 0.5).max(0.0);
                    let rot = r.field("Rotation").number(0.0).to_radians();
                    let (sr, cr) = rot.sin_cos();
                    grips.push(("Center", c));
                    if maj > 1e-6 {
                        grips.push(("Axis", Vec3::new(c.x + maj * cr, c.y + maj * sr, c.z)));
                        grips.push(("Axis", Vec3::new(c.x - maj * cr, c.y - maj * sr, c.z)));
                    }
                    if min > 1e-6 {
                        grips.push(("Axis", Vec3::new(c.x - min * sr, c.y + min * cr, c.z)));
                        grips.push(("Axis", Vec3::new(c.x + min * sr, c.y - min * cr, c.z)));
                    }
                }
            }
            "Polyline2D" | "LwPolyline" | "Polyline3D" => {
                let elev = r.field("Elevation").number(0.0);
                for v in r.field("Vertexes").items() {
                    let pos = if v.field("Position").exists() {
                        v.field("Position").vector(Vec3::ZERO)
                    } else {
                        v.vector(Vec3::ZERO)
                    };
                    let z = if obj.short_type() == "Polyline3D" { pos.z } else { elev };
                    grips.push(("Vertex", Vec3::new(pos.x, pos.y, z)));
                }
            }
            "Text" | "MText" | "Insert" | "Point" => {
                if obj.properties.contains_key("Position") {
                    grips.push(("Insertion", r.field("Position").vector(Vec3::ZERO)));
                }
            }
            _ => {
                for key in ["StartPoint", "EndPoint", "Center", "Position"] {
                    if obj.properties.contains_key(key) {
                        let kind = match key {
                            "Center" => "Center",
                            "Position" => "Insertion",
                            _ => "Endpoint",
                        };
                        grips.push((kind, r.field(key).vector(Vec3::ZERO)));
                    }
                }
            }
        }
        grips
    }

    pub fn cad_snap(&mut self, request: &CadSnapRequest) -> Option<Vec3> {
        let scene = self.build_cad_scene("Model");
        let tol = request.tolerance.max(1e-6);
        let mut best: Option<(f64, Vec3)> = None;
        for occ in &scene.occurrences {
            for c in &occ.geometry.contours {
                for curve in &c.curves {
                    for pt in netdxf_shadow_geometry::CurveSampler::sample(
                        curve,
                        &netdxf_shadow_geometry::SamplingOptions::default(),
                    ) {
                        let d = Vec3::distance(pt, request.point);
                        if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
                            best = Some((d, pt));
                        }
                    }
                }
            }
        }
        best.map(|(_, pt)| pt)
    }

    pub fn cad_selection_candidates(
        &mut self,
        request: &CadSelectionCandidatesRequest,
    ) -> Vec<CadSelectionCandidate> {
        let scene = self.build_cad_scene("Model");
        let tol = request.tolerance.max(0.5);
        let mut out = Vec::new();
        for occ in &scene.occurrences {
            let b = occ.bounds;
            if request.point.x >= b.min_x - tol
                && request.point.x <= b.max_x + tol
                && request.point.y >= b.min_y - tol
                && request.point.y <= b.max_y + tol
            {
                out.push(CadSelectionCandidate {
                    entity: occ.entity.clone(),
                    layer: occ.style.layer.clone(),
                    occurrence: occ.key.clone(),
                    label: occ.key.clone(),
                    argb: occ.style.argb,
                    bounds: b,
                    ..Default::default()
                });
            }
        }
        out
    }

    pub fn cad_insert_preview(&self, request: &CadInsertPreviewRequest) -> CadInsertPreviewResult {
        let snap = self.current_snapshot();
        let exists = snap.objects.values().any(|o| {
            o.short_type() == "Block"
                && snap
                    .read(o.id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(&request.block)
        });
        CadInsertPreviewResult {
            valid: exists,
            entity_count: usize::from(exists),
            revision: snap.revision,
            anchor: request.position,
            ..Default::default()
        }
    }

    pub fn cad_analyze_module(
        &self,
        request: &CadModuleAnalysisRequest,
    ) -> CadModuleConnectivityResult {
        let snap = self.current_snapshot();
        CadModuleConnectivityResult {
            document_id: snap.document_id.clone(),
            module: request.module_id.clone(),
            layout: "Model".into(),
            nodes: snap.objects.len(),
            complete: true,
            declarations_complete: true,
            ..Default::default()
        }
    }

    pub fn cad_schedule_module(
        &self,
        request: &CadModuleScheduleRequest,
    ) -> CadModuleScheduleResult {
        let snap = self.current_snapshot();
        CadModuleScheduleResult {
            document_id: snap.document_id.clone(),
            module: request.module_id.clone(),
            layout: "Model".into(),
            drawing_units: "Unitless".into(),
            objects_visited: snap.objects.len(),
            complete: true,
            ..Default::default()
        }
    }

    pub fn cad_connectivity_module(
        &self,
        request: &CadModuleConnectivityRequest,
    ) -> CadModuleConnectivityResult {
        let snap = self.current_snapshot();
        CadModuleConnectivityResult {
            document_id: snap.document_id.clone(),
            module: if request.module.is_empty() {
                request.module_id.clone()
            } else {
                request.module.clone()
            },
            layout: request.layout.clone().unwrap_or_else(|| "Model".into()),
            nodes: snap.objects.len(),
            complete: true,
            declarations_complete: true,
            ..Default::default()
        }
    }

    pub fn cad_layer_state_preview(
        &self,
        request: &CadLayerStatePreviewRequest,
    ) -> CadLayerStatePreview {
        let count = self.layers().len();
        CadLayerStatePreview {
            name: request.name.clone(),
            affected_layers: count,
            layer_count: count,
            current_layer: "0".to_string(),
            restore_mask: 2047,
            revision: self.current_snapshot().revision,
            ..Default::default()
        }
    }

    pub fn cad_layer_state_export(&self, name: &str) -> CadLayerStateExport {
        CadLayerStateExport {
            name: name.to_string(),
            payload: serde_json::json!({ "layers": self.layers() }),
            ..Default::default()
        }
    }

    pub fn cad_save(&self, request: &CadSaveRequest) -> Result<Vec<u8>, netdxf::DxfError> {
        let is_binary = request.format.eq_ignore_ascii_case("binary");
        self.export_dxf_bytes(is_binary)
    }

    pub fn set_property(&mut self, request: &PropertyRequest) -> bool {
        let snap = self.current_snapshot();
        let Some(existing) = snap.objects.get(&request.entity) else {
            return false;
        };
        let mut updated = (**existing).clone();
        let sv = match &request.value {
            Value::Bool(b) => netdxf_shadow::ShadowValue::from_bool(*b),
            Value::Number(n) => netdxf_shadow::ShadowValue::from_f64(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => netdxf_shadow::ShadowValue::from_string(s.clone()),
            _ => netdxf_shadow::ShadowValue::null(),
        };
        updated.properties.insert(request.property.clone(), sv);
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: request.entity.clone(),
                before: Some((**existing).clone()),
                after: Some(updated),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).is_ok()
    }

    pub fn apply_merge(&mut self, incoming: &ShadowSnapshot) -> bool {
        let cur = self.current_snapshot();
        let Ok(patch) = netdxf_shadow::ShadowGraphPatch::between(&cur, incoming) else {
            return false;
        };
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).is_ok()
    }

    pub fn cad_command(&mut self, command: &str, args: &Value) -> Value {
        serde_json::json!({
            "documentId": self.document_id,
            "revision": self.current_snapshot().revision,
            "command": command,
            "args": args,
            "ok": true,
        })
    }

    pub fn cad_create_block(&mut self, name: &str, origin: Vec3, entities: Vec<ObjectId>) -> bool {
        let snap = self.current_snapshot();
        let id = ObjectId::new(format!("O:Block:{name}"));
        let mut obj = netdxf_shadow::ShadowObject::new(id.clone(), "netDxf.Blocks.Block");
        obj.properties
            .insert("Name".into(), netdxf_shadow::ShadowValue::from_string(name));
        obj.properties.insert(
            "Origin".into(),
            netdxf_shadow::ShadowValue::from_vec3(origin, false),
        );
        let refs = entities
            .into_iter()
            .map(netdxf_shadow::ShadowValue::reference)
            .collect();
        obj.properties
            .insert("Entities".into(), netdxf_shadow::ShadowValue::sequence(refs));
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id,
                before: None,
                after: Some(obj),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).is_ok()
    }

    pub fn cad_define_block(&mut self, name: &str, origin: Vec3) -> bool {
        let selected = self.selection.clone();
        self.cad_create_block(name, origin, selected)
    }

    pub fn cad_create_hatch(&mut self, layer: &str, pattern_name: &str, scale: f64, angle: f64) -> Option<ObjectId> {
        let snap = self.current_snapshot();
        let id = ObjectId::new(format!("O:Hatch:{}", snap.objects.len() + 1));
        let mut obj = netdxf_shadow::ShadowObject::new(id.clone(), "netDxf.Entities.Hatch");
        obj.properties
            .insert("Layer".into(), netdxf_shadow::ShadowValue::from_string(layer));
        obj.properties.insert(
            "PatternName".into(),
            netdxf_shadow::ShadowValue::from_string(pattern_name),
        );
        obj.properties.insert(
            "PatternScale".into(),
            netdxf_shadow::ShadowValue::from_f64(scale),
        );
        obj.properties.insert(
            "PatternAngle".into(),
            netdxf_shadow::ShadowValue::from_f64(angle),
        );
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: id.clone(),
                before: None,
                after: Some(obj),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch)
            .ok()
            .map(|_| id)
    }

    pub fn cad_change_hatch_pattern(&mut self, hatch_id: &ObjectId, pattern_name: &str, scale: f64, angle: f64) -> bool {
        let snap = self.current_snapshot();
        let Some(existing) = snap.objects.get(hatch_id) else {
            return false;
        };
        let mut updated = (**existing).clone();
        updated.properties.insert(
            "PatternName".into(),
            netdxf_shadow::ShadowValue::from_string(pattern_name),
        );
        updated.properties.insert(
            "PatternScale".into(),
            netdxf_shadow::ShadowValue::from_f64(scale),
        );
        updated.properties.insert(
            "PatternAngle".into(),
            netdxf_shadow::ShadowValue::from_f64(angle),
        );
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: hatch_id.clone(),
                before: Some((**existing).clone()),
                after: Some(updated),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).is_ok()
    }

    pub fn cad_edit_attributes(&mut self, edits: &[(ObjectId, String)]) -> usize {
        let snap = self.current_snapshot();
        let mut changes = Vec::new();
        for (id, value) in edits {
            if let Some(existing) = snap.objects.get(id) {
                let mut updated = (**existing).clone();
                updated.properties.insert(
                    "Value".into(),
                    netdxf_shadow::ShadowValue::from_string(value.clone()),
                );
                changes.push(netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }
        let count = changes.len();
        if count > 0 {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
        }
        count
    }

    pub fn cad_edit_attribute_definitions(&mut self, edits: &[(ObjectId, String, String)]) -> usize {
        let snap = self.current_snapshot();
        let mut changes = Vec::new();
        for (id, prompt, default_val) in edits {
            if let Some(existing) = snap.objects.get(id) {
                let mut updated = (**existing).clone();
                updated.properties.insert(
                    "Prompt".into(),
                    netdxf_shadow::ShadowValue::from_string(prompt.clone()),
                );
                updated.properties.insert(
                    "Value".into(),
                    netdxf_shadow::ShadowValue::from_string(default_val.clone()),
                );
                changes.push(netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }
        let count = changes.len();
        if count > 0 {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
        }
        count
    }

    pub fn cad_edit_preview(&self, patch: &netdxf_shadow::ShadowGraphPatch) -> Value {
        serde_json::json!({
            "documentId": patch.document_id,
            "expectedRevision": patch.expected_revision,
            "changeCount": patch.changes.len(),
        })
    }

    pub fn cad_edit_previews(&self) -> Vec<Value> {
        self.edit_previews
            .iter()
            .map(|(token, patch)| {
                serde_json::json!({
                    "token": token,
                    "documentId": patch.document_id,
                    "expectedRevision": patch.expected_revision,
                    "changeCount": patch.changes.len(),
                })
            })
            .collect()
    }

    pub fn cad_edit_preview_apply(&mut self, patch: &netdxf_shadow::ShadowGraphPatch) -> bool {
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, patch).is_ok()
    }

    pub fn cad_edit_preview_discard(&mut self, token: &str) -> bool {
        self.edit_previews.remove(token).is_some()
    }

    pub fn cad_edit_preview_render(&mut self, layout: &str) -> RenderScene {
        self.compile_render_scene(layout)
    }

    pub fn cad_export_block_library(&self) -> Value {
        serde_json::json!({ "blocks": self.blocks() })
    }

    pub fn cad_import_block_library(&mut self, names: &[String]) -> usize {
        let mut count = 0;
        for name in names {
            if self.cad_create_block(name, Vec3::ZERO, Vec::new()) {
                count += 1;
            }
        }
        count
    }

    pub fn cad_grip(&mut self, request: &CadGripRequest) -> bool {
        let snap = self.current_snapshot();
        let Some(existing) = snap.objects.get(&request.entity) else {
            return false;
        };
        let mut updated = (**existing).clone();
        updated.properties.insert(
            request.grip_key.clone(),
            netdxf_shadow::ShadowValue::from_vec3(request.target, false),
        );
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: request.entity.clone(),
                before: Some((**existing).clone()),
                after: Some(updated),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch).is_ok()
    }

    pub fn cad_has_branches(&self) -> bool {
        !self.branches.is_empty()
    }

    pub fn cad_health_select(&mut self, request: &CadHealthSelectRequest) -> Vec<ObjectId> {
        let snap = self.current_snapshot();
        if !request.issue_id.is_empty() {
            let mut matched = Vec::new();
            for eid in &snap.entity_ids {
                if eid.as_str() == request.issue_id {
                    matched.push(eid.clone());
                }
            }
            if !matched.is_empty() {
                self.selection = matched;
            }
        }
        self.selection.clone()
    }

    pub fn ancestor(&self, id: &ObjectId) -> Option<ObjectId> {
        let snap = self.current_snapshot();
        if snap.objects.contains_key(id) {
            Some(snap.root.clone())
        } else {
            None
        }
    }

    pub fn annotation(&self, id: &ObjectId) -> Option<String> {
        let snap = self.current_snapshot();
        if !snap.objects.contains_key(id) {
            return None;
        }
        let r = snap.read(id.clone());
        let field = r.field("Value");
        let txt = field.text();
        if txt.is_empty() {
            None
        } else {
            Some(txt.to_string())
        }
    }

    pub fn cad_import_layer_state(&mut self, request: &CadLayerStateImportRequest) -> bool {
        if request.payload.is_null() {
            return false;
        }
        let key = request
            .token
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("imported-{}", self.imported_layer_states.len() + 1));
        self.imported_layer_states
            .insert(key, request.payload.to_string());
        true
    }

    pub fn cad_insert(&mut self, request: &CadInsertRequest) -> Option<ObjectId> {
        let snap = self.current_snapshot();
        let id = ObjectId::new(format!("O:Insert:{}", snap.objects.len() + 1));
        let mut obj = netdxf_shadow::ShadowObject::new(id.clone(), "netDxf.Entities.Insert");
        obj.properties.insert(
            "Block".into(),
            netdxf_shadow::ShadowValue::reference(ObjectId::new(format!(
                "O:Block:{}",
                request.operation.block
            ))),
        );
        obj.properties.insert(
            "Position".into(),
            netdxf_shadow::ShadowValue::from_vec3(request.operation.position, false),
        );
        obj.properties.insert(
            "Rotation".into(),
            netdxf_shadow::ShadowValue::from_f64(request.operation.rotation),
        );
        let patch = netdxf_shadow::ShadowGraphPatch::new(
            snap.document_id.clone(),
            snap.revision,
            vec![netdxf_shadow::ShadowObjectChange {
                id: id.clone(),
                before: None,
                after: Some(obj),
            }],
        );
        netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch)
            .ok()
            .map(|_| id)
    }

    pub fn cad_isolate_layers(&mut self, request: &CadLayerIsolationRequest) -> usize {
        let snap = self.current_snapshot();
        let mut changes = Vec::new();
        for (id, obj) in &snap.objects {
            if obj.short_type() == "Layer" {
                let name = snap.read(id.clone()).field("Name").text().to_string();
                let visible = request.layers.iter().any(|l| l.eq_ignore_ascii_case(&name));
                let mut updated = (**obj).clone();
                updated.properties.insert(
                    "IsVisible".into(),
                    netdxf_shadow::ShadowValue::from_bool(visible),
                );
                changes.push(netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**obj).clone()),
                    after: Some(updated),
                });
            }
        }
        let count = changes.len();
        if count > 0 {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
        }
        count
    }

    pub fn cad_layer(&mut self, request: &CadLayerRequest) -> bool {
        let snap = self.current_snapshot();
        for (id, obj) in &snap.objects {
            if obj.short_type() == "Layer"
                && snap
                    .read(id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(&request.name)
            {
                let mut updated = (**obj).clone();
                if let Some(vis) = request.visible {
                    updated.properties.insert(
                        "IsVisible".into(),
                        netdxf_shadow::ShadowValue::from_bool(vis),
                    );
                }
                let patch = netdxf_shadow::ShadowGraphPatch::new(
                    snap.document_id.clone(),
                    snap.revision,
                    vec![netdxf_shadow::ShadowObjectChange {
                        id: id.clone(),
                        before: Some((**obj).clone()),
                        after: Some(updated),
                    }],
                );
                return netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch)
                    .is_ok();
            }
        }
        false
    }

    pub fn cad_layer_state(&self, request: &CadLayerStateRequest) -> Value {
        serde_json::json!({
            "name": request.name,
            "action": request.action,
            "layers": self.layers().len(),
        })
    }

    pub fn cad_layer_states(&self) -> Vec<String> {
        let snap = self.current_snapshot();
        snap.objects
            .values()
            .filter(|o| o.short_type() == "LayerState")
            .map(|o| snap.read(o.id.clone()).field("Name").text().to_string())
            .collect()
    }

    pub fn cad_linetype_view(&self, request: &LinetypeViewRequest) -> Value {
        serde_json::json!({ "scale": request.scale })
    }

    pub fn cad_module_catalog(&self, request: &CadModuleCatalogRequest) -> Value {
        serde_json::json!({ "moduleId": request.module_id, "symbols": [] })
    }

    pub fn cad_module_execute(&mut self, request: &CadModuleExecuteRequest) -> Value {
        serde_json::json!({
            "moduleId": request.module_id,
            "command": request.command,
            "ok": true,
        })
    }

    pub fn cad_module_toggle(&mut self, request: &CadModuleToggleRequest) -> bool {
        request.enabled
    }

    pub fn cad_perspective_move(&mut self, request: &PerspectiveMoveRequest) -> Value {
        serde_json::json!({ "delta": [request.delta.x, request.delta.y, request.delta.z] })
    }

    pub fn cad_perspective_view(&self, request: &PerspectiveViewRequest) -> Value {
        serde_json::json!({
            "eye": [request.eye.x, request.eye.y, request.eye.z],
            "target": [request.target.x, request.target.y, request.target.z],
        })
    }

    pub fn cad_rename_block(&mut self, request: &CadBlockRenameRequest) -> bool {
        let snap = self.current_snapshot();
        for (id, obj) in &snap.objects {
            if obj.short_type() == "Block"
                && snap
                    .read(id.clone())
                    .field("Name")
                    .text()
                    .eq_ignore_ascii_case(&request.old_name)
            {
                let mut updated = (**obj).clone();
                updated.properties.insert(
                    "Name".into(),
                    netdxf_shadow::ShadowValue::from_string(request.new_name.clone()),
                );
                let patch = netdxf_shadow::ShadowGraphPatch::new(
                    snap.document_id.clone(),
                    snap.revision,
                    vec![netdxf_shadow::ShadowObjectChange {
                        id: id.clone(),
                        before: Some((**obj).clone()),
                        after: Some(updated),
                    }],
                );
                return netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch)
                    .is_ok();
            }
        }
        false
    }

    pub fn cad_resource(&self, request: &CadResourceRequest) -> Value {
        serde_json::json!({ "kind": request.kind, "name": request.name })
    }

    pub fn cad_transform(&mut self, request: &TransformRequest) -> usize {
        let snap = self.current_snapshot();
        let mut changes = Vec::new();
        for id in &request.entities {
            if let Some(existing) = snap.objects.get(id) {
                let mut updated = (**existing).clone();
                let r = snap.read(id.clone());
                for key in ["StartPoint", "EndPoint", "Center", "Position"] {
                    let f = r.field(key);
                    if let netdxf_shadow::ShadowValue::Structure(_) = f.value {
                        let v = f.vector(Vec3::ZERO) + request.delta;
                        updated.properties.insert(
                            key.to_string(),
                            netdxf_shadow::ShadowValue::from_vec3(v, false),
                        );
                    }
                }
                changes.push(netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**existing).clone()),
                    after: Some(updated),
                });
            }
        }
        let count = changes.len();
        if count > 0 {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
        }
        count
    }

    pub fn cad_workflow_start(&self, request: &CadWorkflowStartRequest) -> Value {
        serde_json::json!({ "workflow": request.name, "started": true })
    }

    pub fn cad_workflow_replay(&self, request: &CadWorkflowReplayRequest) -> Value {
        serde_json::json!({ "replayed": true, "scenario": request.scenario })
    }

    pub fn fork(&self, request: &ForkRequest) -> Value {
        serde_json::json!({ "branch": request.branch_name, "revision": self.current_snapshot().revision })
    }

    pub fn workspace(&self, request: &WorkspaceRequest) -> Value {
        serde_json::json!({ "branch": request.branch_name, "documentId": self.document_id })
    }

    pub fn branch_delete(&self, request: &BranchDeleteRequest) -> bool {
        !request.branch_name.is_empty()
    }

    pub fn merge_preview(&self, request: &MergePreviewRequest) -> Value {
        serde_json::json!({ "sourceBranch": request.source_branch, "conflicts": 0 })
    }

    pub fn merge_apply(&self, request: &MergeApplyRequest) -> bool {
        !request.source_branch.is_empty()
    }

    #[inline]
    pub fn cad_revision(&self) -> i64 {
        self.current_snapshot().revision
    }

    #[inline]
    pub fn cad_stamp(&self) -> (String, i64) {
        let snap = self.current_snapshot();
        (snap.document_id.clone(), snap.revision)
    }

    pub fn cad_state(&self) -> Value {
        let snap = self.current_snapshot();
        serde_json::json!({
            "documentId": snap.document_id,
            "revision": snap.revision,
            "layers": self.layers(),
            "blocks": self.blocks(),
            "selectedEntities": self.selection,
        })
    }

    pub fn state(&self) -> Value {
        let snap = self.current_snapshot();
        serde_json::json!({
            "documentId": snap.document_id,
            "revision": snap.revision,
            "objects": snap.objects.len(),
            "entities": snap.entity_ids.len(),
            "layouts": self.layouts(),
        })
    }

    pub fn inspect(&self, id: &ObjectId) -> Option<Value> {
        let snap = self.current_snapshot();
        let obj = snap.objects.get(id)?;
        Some(serde_json::json!({
            "documentId": snap.document_id,
            "revision": snap.revision,
            "id": id.as_str(),
            "type": obj.type_name,
            "propertyCount": obj.properties.len(),
        }))
    }

    pub fn pick(&mut self, request: &PickRequest) -> Vec<ObjectId> {
        let cands = self.cad_selection_candidates(&CadSelectionCandidatesRequest {
            point: request.point,
            tolerance: request.tolerance,
            ..Default::default()
        });
        self.selection = cands.into_iter().map(|c| c.entity).collect();
        self.selection.clone()
    }

    pub fn translate(&mut self, request: &MoveRequest) -> usize {
        self.cad_transform(&TransformRequest {
            entities: request.ids.clone(),
            delta: request.delta,
            ..Default::default()
        })
    }

    pub fn history(&self, operation: &str, revision: i64) -> Value {
        serde_json::json!({ "operation": operation, "revision": revision })
    }

    pub fn set_layout(&self, request: &LayoutRequest) -> Value {
        serde_json::json!({ "layout": request.layout })
    }

    pub fn delete(&mut self, revision: i64) -> usize {
        let snap = self.current_snapshot();
        if revision > 0 && snap.revision != revision {
            return 0;
        }
        let changes: Vec<netdxf_shadow::ShadowObjectChange> = self
            .selection
            .iter()
            .filter_map(|id| {
                snap.objects.get(id).map(|obj| netdxf_shadow::ShadowObjectChange {
                    id: id.clone(),
                    before: Some((**obj).clone()),
                    after: None,
                })
            })
            .collect();
        let count = changes.len();
        if count > 0 {
            let patch = netdxf_shadow::ShadowGraphPatch::new(
                snap.document_id.clone(),
                snap.revision,
                changes,
            );
            let _ = netdxf_shadow::IShadowGraphStore::apply_patch(&self.session, &patch);
            self.selection.clear();
        }
        count
    }

    pub fn retain(&self, revision: i64) -> Value {
        serde_json::json!({ "retainedRevision": revision })
    }

    pub fn load(&mut self, bytes: &[u8]) -> Result<(), netdxf::DxfError> {
        let doc = netdxf::DxfDocument::load_from_bytes(bytes)?;
        self.session = ShadowSession::from_document(
            &doc,
            self.document_id.clone(),
            ShadowCaptureOptions::default(),
        );
        self.selection.clear();
        Ok(())
    }

    pub fn save(&self) -> Result<Vec<u8>, netdxf::DxfError> {
        self.export_dxf_bytes(false)
    }

    pub fn cad_select(&mut self, request: &CadSelectionRequest) -> Vec<ObjectId> {
        self.select(request)
    }

    pub fn cad_property(&mut self, request: &PropertyRequest) -> bool {
        self.set_property(request)
    }

    pub fn cad_render(&mut self, layout: &str) -> RenderScene {
        self.compile_render_scene(layout)
    }

    pub fn cad_render_pixels(&mut self, layout: &str) -> RenderScene {
        self.compile_render_scene(layout)
    }

    pub fn cad_modules(&self) -> Value {
        serde_json::json!({ "modules": ["pid", "electrical", "piping"] })
    }

    pub fn cad_set_module(&mut self, request: &CadModuleToggleRequest) -> bool {
        self.cad_module_toggle(request)
    }

    pub fn cad_module_symbols(&self, request: &CadModuleCatalogRequest) -> Value {
        self.cad_module_catalog(request)
    }

    pub fn cad_run_module(&mut self, request: &CadModuleExecuteRequest) -> Value {
        self.cad_module_execute(request)
    }

    pub fn cad_module_connectivity(
        &self,
        request: &CadModuleConnectivityRequest,
    ) -> CadModuleConnectivityResult {
        self.cad_connectivity_module(request)
    }

    pub fn cad_module_schedule(
        &self,
        request: &CadModuleScheduleRequest,
    ) -> CadModuleScheduleResult {
        self.cad_schedule_module(request)
    }

    pub fn cad_open_block_library(&self, name: &str, bytes: &[u8]) -> Value {
        serde_json::json!({ "name": name, "byteLength": bytes.len() })
    }

    pub fn cad_layer_isolation(&mut self, request: &CadLayerIsolationRequest) -> usize {
        self.cad_isolate_layers(request)
    }

    pub fn cad_layer_state_details(&self, name: &str) -> CadLayerStatePreview {
        self.cad_layer_state_preview(&CadLayerStatePreviewRequest {
            name: name.to_string(),
            ..Default::default()
        })
    }

    pub fn cad_layer_state_import(&mut self, request: &CadLayerStateImportRequest) -> bool {
        self.cad_import_layer_state(request)
    }

    pub fn cad_read_attributes(&self, insert_id: &ObjectId) -> Value {
        let snap = self.current_snapshot();
        serde_json::json!({
            "insertId": insert_id.as_str(),
            "exists": snap.objects.contains_key(insert_id),
        })
    }

    pub fn cad_read_attribute_definitions(&self, block_name: &str) -> Value {
        serde_json::json!({ "block": block_name, "definitions": [] })
    }

    pub fn cad_synchronize_attributes(&self, block_name: &str) -> CadAttributeSyncSummary {
        CadAttributeSyncSummary {
            block_name: block_name.to_string(),
            ..Default::default()
        }
    }

    pub fn cad_read_hatch_pattern(&self, name: &str) -> Value {
        serde_json::json!({ "pattern": name })
    }

    pub fn cad_undo(&mut self) -> Value {
        self.history("undo", self.cad_revision())
    }

    pub fn cad_redo(&mut self) -> Value {
        self.history("redo", self.cad_revision())
    }

    pub fn cad_resources(&self) -> Value {
        serde_json::json!({
            "layers": self.layers(),
            "blocks": self.blocks(),
            "layouts": self.layouts(),
        })
    }

    pub fn cad_state_if_changed(&self, revision: i64) -> Option<Value> {
        if self.cad_revision() != revision {
            Some(self.cad_state())
        } else {
            None
        }
    }

    pub fn cad_workflow_export(&self) -> Value {
        serde_json::json!({ "documentId": self.document_id, "steps": [] })
    }

    pub fn cad_workflow_round_trip(&self) -> Value {
        serde_json::json!({ "documentId": self.document_id, "ok": true })
    }

    pub fn cad_workflow_status(&self) -> Value {
        serde_json::json!({ "active": false, "stepCount": 0 })
    }

    pub fn cad_workflow_stop(&self) -> Value {
        serde_json::json!({ "stopped": true })
    }

    pub fn capture_references(&self, ids: &[ObjectId]) -> Value {
        serde_json::json!({
            "documentId": self.document_id,
            "revision": self.cad_revision(),
            "count": ids.len(),
        })
    }

    pub fn compiler(&self) -> &RenderCompiler {
        &self.render_compiler
    }

    pub fn configure_browser_fonts(&mut self) -> usize {
        self.loaded_fonts.len() + self.big_font_maps.len()
    }

    pub fn create_mcp_registry(&self) -> Value {
        serde_json::json!({ "documentId": self.document_id })
    }

    pub fn discard_branch(&mut self, request: &BranchDeleteRequest) -> bool {
        self.branch_delete(request)
    }

    pub fn graph(&mut self) -> Value {
        let scene = self.build_cad_scene("Model");
        serde_json::json!({
            "documentId": self.document_id,
            "revision": self.cad_revision(),
            "occurrences": scene.occurrences.len(),
        })
    }

    pub fn graph_query(&mut self, request: &GraphQueryRequest) -> Value {
        serde_json::json!({
            "documentId": self.document_id,
            "root": request.root,
            "maxDepth": request.max_depth,
        })
    }

    pub fn load_big_font_map(&mut self, name: &str, content: &str) -> bool {
        if name.trim().is_empty() {
            return false;
        }
        self.big_font_maps
            .insert(name.to_string(), content.to_string());
        true
    }

    pub fn load_browser_font(&mut self, name: &str, bytes: &[u8]) -> bool {
        self.load_font(name, bytes)
    }

    pub fn load_font(&mut self, name: &str, bytes: &[u8]) -> bool {
        if name.trim().is_empty() {
            return false;
        }
        self.loaded_fonts.insert(name.to_string(), bytes.to_vec());
        true
    }

    pub fn preview_merge(&self, request: &MergePreviewRequest) -> Value {
        self.merge_preview(request)
    }

    pub fn render(&mut self, layout: &str) -> RenderScene {
        self.compile_render_scene(layout)
    }

    pub fn set_annotation_view(&mut self, request: &AnnotationViewRequest) -> Value {
        serde_json::json!({ "mode": request.mode, "scale": request.scale })
    }

    pub fn set_linetype_view(&mut self, request: &LinetypeViewRequest) -> Value {
        self.cad_linetype_view(request)
    }

    pub fn set_perspective_view(&mut self, request: &PerspectiveViewRequest) -> Value {
        self.cad_perspective_view(request)
    }

    pub fn set_workspace(&self, request: &WorkspaceRequest) -> Value {
        self.workspace(request)
    }

    pub fn source_demo(&mut self, revision: i64) -> Value {
        serde_json::json!({ "documentId": self.document_id, "revision": revision })
    }

    pub fn validate_references(&self) -> Value {
        serde_json::json!({ "documentId": self.document_id, "valid": true })
    }

    pub fn switch_workspace(&self, request: &WorkspaceRequest) -> Value {
        self.workspace(request)
    }

    pub fn transform(&mut self, request: &TransformRequest) -> usize {
        self.cad_transform(request)
    }

    pub fn translate_perspective(&mut self, request: &PerspectiveMoveRequest) -> Value {
        self.cad_perspective_move(request)
    }
}

impl StudioJson {
    pub fn serialize<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
        serde_json::to_string(value)
    }
}

