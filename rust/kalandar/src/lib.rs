mod artifacts;
mod calendar_lightweight;
mod capture_spans;
mod errors;
mod inference;
mod intent;
#[cfg(feature = "onnx")]
mod intent_manifest;
mod intent_model;
mod intent_rules;
mod js;
#[cfg(feature = "onnx")]
mod ort_runtime;
mod postprocess;
mod preview_runtime;
mod recurrence_exceptions;
mod reminder_lightweight;
mod schedule;
mod sequence_decoder;
mod task_lightweight;
mod tokenizer;
mod types;

pub use artifacts::*;
pub use errors::*;
pub use inference::*;
pub use intent::{
    classify_intent_embedded, route_capture_intent, CaptureIntent, IntentKind, IntentRoute,
};
#[cfg(feature = "onnx")]
pub use ort_runtime::*;
pub use preview_runtime::preview_capture_rules;
pub use sequence_decoder::*;
pub use tokenizer::*;
pub use types::*;

#[cfg(feature = "onnx")]
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(feature = "onnx")]
#[derive(Debug, Clone)]
pub struct CaptureParser {
    runtime: Arc<capture_spans::CaptureParserRuntime>,
}

#[cfg(feature = "onnx")]
impl CaptureParser {
    pub fn new(resource_root: impl Into<PathBuf>) -> Result<Self, CaptureParserError> {
        let manifest =
            load_capture_parser_artifact_manifest_from_root(resource_root.into().as_path())?;
        Ok(Self {
            runtime: Arc::new(capture_spans::CaptureParserRuntime::new(manifest)),
        })
    }

    pub fn with_manifest_sha256(
        resource_root: impl Into<PathBuf>,
        manifest_sha256: &str,
    ) -> Result<Self, CaptureParserError> {
        let manifest = load_capture_parser_artifact_manifest_from_root_with_sha256(
            resource_root.into().as_path(),
            manifest_sha256,
        )?;
        Ok(Self {
            runtime: Arc::new(capture_spans::CaptureParserRuntime::new(manifest)),
        })
    }

    pub fn resource_root(&self) -> &Path {
        self.runtime.manifest.root.as_path()
    }

    pub fn warm_up(&self) -> Result<(), CaptureParserError> {
        self.runtime.warm_up()
    }

    pub fn last_error_detail(&self) -> Option<String> {
        self.runtime.last_error_detail()
    }

    pub fn preview_capture(&self, request: CapturePreviewRequest) -> CapturePreviewResult {
        preview_runtime::preview_capture(&self.runtime, request)
    }
}
