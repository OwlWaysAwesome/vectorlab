mod tracing;

use serde::{Deserialize, Serialize};

use crate::{
    adaptive::AdaptiveSummary,
    appearance::{compositing::CompositingSummary, AppearanceSummary},
    lowres::LowResSummary,
    pretrace::PretraceSummary,
    semantic::SemanticPassSummary,
    simplify::SimplificationSummary,
    structure::StructureSummary,
    validation::ValidationResult,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorizationRequest {
    pub filename: String,
    pub bytes: Vec<u8>,
    pub options: VectorizationOptions,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorizationOptions {
    pub mode: ProcessingMode,
    pub preset: Preset,
    pub color_precision: i32,
    pub filter_speckle: usize,
    pub path_precision: u32,
    pub corner_threshold: i32,
    pub length_threshold: f64,
    pub splice_threshold: i32,
    pub hierarchical: bool,
    #[serde(default)]
    pub background: BackgroundSelection,
    #[serde(default)]
    pub structure: StructureSelection,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureSelection {
    pub symmetry: SymmetryMode,
    pub shared_geometry: bool,
    pub alignment: bool,
}

impl Default for StructureSelection {
    fn default() -> Self {
        Self {
            symmetry: SymmetryMode::Conservative,
            shared_geometry: true,
            alignment: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum SymmetryMode {
    Off,
    #[default]
    Conservative,
    Strong,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundSelection {
    pub mode: BackgroundMode,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundMode {
    #[default]
    Auto,
    Transparent,
    White,
    Black,
    Custom,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessingMode {
    Fast,
    Balanced,
    MaxPrecision,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    Auto,
    Logo,
    Illustration,
    LineArt,
    Detailed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorizationResult {
    pub svg: String,
    pub width: u32,
    pub height: u32,
    pub shape_count: usize,
    pub node_count: usize,
    pub color_count: usize,
    pub fill_count: usize,
    pub stroke_count: usize,
    pub has_opacity: bool,
    pub path_command_count: usize,
    pub primitive_types: std::collections::BTreeMap<String, usize>,
    pub svg_bytes: usize,
    pub vectorization_time_ms: u128,
    pub tracing_time_ms: u128,
    pub scene_parsing_time_ms: u128,
    pub serialization_time_ms: u128,
    pub processing_time_ms: u128,
    pub has_transparency: bool,
    pub detected_preset: Preset,
    pub warnings: Vec<String>,
    pub semantic: Option<SemanticPassSummary>,
    pub simplification: Option<SimplificationSummary>,
    pub appearance: Option<AppearanceSummary>,
    pub compositing: Option<CompositingSummary>,
    pub pretrace: Option<PretraceSummary>,
    pub structure: Option<StructureSummary>,
    pub low_resolution: Option<LowResSummary>,
    pub adaptive_refinement: Option<AdaptiveSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency_safety: Option<TransparencySafetyDiagnostics>,
    pub validation: ValidationResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransparencySafetyDiagnostics {
    pub source_transparency: bool,
    pub stable_transparent_ratio: f64,
    pub sentinel_derived_regions: usize,
    pub rejected_background_regions: usize,
    pub transparent_leak_ratio: f64,
    pub visible_paint_agreement: f64,
    pub decision: String,
    pub reason: Option<String>,
}

pub fn vectorize(request: VectorizationRequest) -> Result<VectorizationResult, String> {
    tracing::trace(request, true, true, true, true, true)
}

/// Benchmark-only baseline that keeps the typed scene and validation pipeline but
/// deliberately skips semantic reconstruction.
pub fn vectorize_without_semantics(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tracing::trace(request, false, false, false, false, false)
}

/// Benchmark stage retaining semantic primitives while skipping freeform cleanup.
pub fn vectorize_semantic_only(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tracing::trace(request, true, false, false, false, false)
}

/// Benchmark stage retaining semantic geometry and Bézier cleanup while skipping
/// paint/alpha/stroke reconstruction.
pub fn vectorize_simplified_only(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tracing::trace(request, true, true, false, false, false)
}

/// Benchmark stage retaining Milestones 1–7 while skipping compositing-aware
/// reconstruction.
pub fn vectorize_appearance_only(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tracing::trace(request, true, true, true, false, false)
}

/// Benchmark stage retaining Milestones 1–8 while skipping alpha-aware
/// pre-trace layer preservation.
pub fn vectorize_compositing_only(
    request: VectorizationRequest,
) -> Result<VectorizationResult, String> {
    tracing::trace(request, true, true, true, true, false)
}
