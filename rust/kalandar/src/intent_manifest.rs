use super::intent::{classify_intent_with_model, IntentRoute};
use super::intent_model::{validate_model, TinyIntentModel};
use super::{CaptureParserArtifactManifest, CaptureParserError, TINY_LINEAR_RUNTIME_KIND};
use std::sync::Arc;

pub(crate) fn classify_intent_with(model: &TinyIntentModel, input: &str) -> IntentRoute {
    classify_intent_with_model(model, input)
}

pub(crate) fn load_tiny_intent_model(
    manifest: &CaptureParserArtifactManifest,
) -> Result<Arc<TinyIntentModel>, CaptureParserError> {
    let bundle = manifest
        .bundle("intent")
        .ok_or(CaptureParserError::ManifestInvalid)?;
    if bundle.runtime_kind != TINY_LINEAR_RUNTIME_KIND {
        return Err(CaptureParserError::ManifestInvalid);
    }

    let model_file = bundle
        .files
        .iter()
        .find(|file| file.logical_name == "model_json")
        .ok_or(CaptureParserError::ManifestInvalid)?;

    let bytes = crate::read_verified_artifact(manifest, model_file)?;
    let parsed: TinyIntentModel =
        serde_json::from_slice(&bytes).map_err(|_| CaptureParserError::ManifestInvalid)?;
    validate_model(&parsed)?;
    if parsed.labels != bundle.labels {
        return Err(CaptureParserError::ManifestInvalid);
    }
    Ok(Arc::new(parsed))
}
