//! Bridge between live `netdxf::DxfDocument` and `netdxf-shadow` snapshots (`netDxf.Shadow.NetDxf`).

#![forbid(unsafe_code)]

pub mod attribute_synchronization;
pub mod attribute_text_accessors;
pub mod attribute_text_values;
pub mod custom_header_accessors;
pub mod insert_attribute_construction;
pub mod ole_raster_preview;
pub mod shadow_capture;
pub mod shadow_capture_property_cache;
pub mod shadow_capture_values;
pub mod shadow_object_factories;
pub mod shadow_session;
pub mod shadow_source_validation_mode;
pub mod source_accessors;
pub mod source_attribute_identity_plan;
pub mod source_collection_plan;
pub mod source_hatch_sources_plan;
pub mod source_implicit_insert_plan;
pub mod source_method_plan;
pub mod source_sync_plans;
pub mod source_value_conversion;

pub use attribute_synchronization::{
    AttributeSynchronization, AttributeSynchronizationOptions, AttributeSynchronizationPlan,
    AttributeSynchronizationReference, AttributeSynchronizationRemoval,
};
pub use attribute_text_accessors::AttributeTextAccessors;
pub use attribute_text_values::AttributeTextValues;
pub use custom_header_accessors::CustomHeaderAccessors;
pub use insert_attribute_construction::{
    InsertAttributeAssignment, InsertAttributeConstruction,
};
pub use ole_raster_preview::OleRasterPreview;
pub use shadow_capture::ShadowCaptureOptions;
pub use shadow_capture_property_cache::{CachedPropertyDescriptor, ShadowCapturePropertyCache};
pub use shadow_capture_values::ShadowCaptureValues;
pub use shadow_object_factories::{IShadowObjectResolver, ShadowObjectFactories};
pub use shadow_session::ShadowSession;
pub use shadow_source_validation_mode::ShadowSourceValidationMode;
pub use source_accessors::SourceAccessors;
pub use source_attribute_identity_plan::{
    SourceAttributeIdentityBinding, SourceAttributeIdentityPlan,
};
pub use source_collection_plan::{SourceCollectionAction, SourceCollectionPlan};
pub use source_hatch_sources_plan::SourceHatchSourcesPlan;
pub use source_implicit_insert_plan::SourceImplicitInsertPlan;
pub use source_method_plan::{SourceMethodCall, SourceMethodPlan};
pub use source_value_conversion::SourceValueConversion;
