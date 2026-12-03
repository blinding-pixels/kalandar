use crate::{
    read_verified_artifact, CaptureParserArtifactBundle, CaptureParserArtifactManifest,
    CaptureParserError, CaptureParserTensorRequest, InferenceOutput, InferenceSessionDescriptor,
    RuntimeTensor, RuntimeTensorData, ATTENTION_MASK_TENSOR_NAME,
    BERT_TOKEN_CLASSIFIER_RUNTIME_KIND, INPUT_IDS_TENSOR_NAME, LOGITS_OUTPUT_TENSOR_NAME,
};
use ndarray::Array2;
use ort::{inputs, session::Session, value::TensorRef};
use std::collections::BTreeMap;

pub struct CaptureParserOrtSession {
    descriptor: InferenceSessionDescriptor,
    session: Session,
}

impl CaptureParserOrtSession {
    pub fn descriptor(&self) -> &InferenceSessionDescriptor {
        &self.descriptor
    }

    pub fn input_names(&self) -> Vec<String> {
        self.session
            .inputs()
            .iter()
            .map(|input| input.name().to_string())
            .collect()
    }

    pub fn output_names(&self) -> Vec<String> {
        self.session
            .outputs()
            .iter()
            .map(|output| output.name().to_string())
            .collect()
    }

    pub fn run(
        &mut self,
        request: &CaptureParserTensorRequest,
    ) -> Result<InferenceOutput, CaptureParserError> {
        self.run_detailed(request).map_err(|(error, _)| error)
    }

    pub(crate) fn run_detailed(
        &mut self,
        request: &CaptureParserTensorRequest,
    ) -> Result<InferenceOutput, (CaptureParserError, String)> {
        if self.descriptor != request.descriptor {
            return Err((
                CaptureParserError::ManifestInvalid,
                "tensor request descriptor does not match loaded session".to_string(),
            ));
        }

        let input_ids = tensor_to_array2(
            request
                .inputs
                .get(INPUT_IDS_TENSOR_NAME)
                .ok_or_else(|| {
                    (
                        CaptureParserError::ManifestInvalid,
                        format!("missing input tensor {INPUT_IDS_TENSOR_NAME}"),
                    )
                })?,
        )?;
        let attention_mask = tensor_to_array2(
            request
                .inputs
                .get(ATTENTION_MASK_TENSOR_NAME)
                .ok_or_else(|| {
                    (
                        CaptureParserError::ManifestInvalid,
                        format!("missing input tensor {ATTENTION_MASK_TENSOR_NAME}"),
                    )
                })?,
        )?;

        let outputs = self
            .session
            .run(inputs![
                INPUT_IDS_TENSOR_NAME => TensorRef::from_array_view(&input_ids)
                    .map_err(|err| (CaptureParserError::InferenceFailed, format!("failed to create input_ids tensor view: {err}")))?,
                ATTENTION_MASK_TENSOR_NAME => TensorRef::from_array_view(&attention_mask)
                    .map_err(|err| (CaptureParserError::InferenceFailed, format!("failed to create attention_mask tensor view: {err}")))?,
            ])
            .map_err(|err| (CaptureParserError::InferenceFailed, format!("ONNX session inference failed: {err}")))?;

        let (shape, data) = outputs
            .get(LOGITS_OUTPUT_TENSOR_NAME)
            .ok_or_else(|| {
                (
                    CaptureParserError::InferenceFailed,
                    format!("missing output tensor {LOGITS_OUTPUT_TENSOR_NAME}"),
                )
            })?
            .try_extract_tensor::<f32>()
            .map_err(|err| {
                (
                    CaptureParserError::InferenceFailed,
                    format!("failed to extract float32 logits tensor: {err}"),
                )
            })?;

        let shape = shape.iter().map(|dim| *dim as usize).collect();
        let data = data.to_vec();

        Ok(InferenceOutput {
            outputs: BTreeMap::from([(
                LOGITS_OUTPUT_TENSOR_NAME.to_string(),
                RuntimeTensor {
                    dtype: "float32",
                    shape,
                    data: RuntimeTensorData::Float32(data),
                },
            )]),
        })
    }
}

pub fn load_ort_session(
    manifest: &CaptureParserArtifactManifest,
    bundle: &CaptureParserArtifactBundle,
) -> Result<CaptureParserOrtSession, CaptureParserError> {
    load_ort_session_detailed(manifest, bundle).map_err(|(error, _)| error)
}

pub(crate) fn load_ort_session_detailed(
    manifest: &CaptureParserArtifactManifest,
    bundle: &CaptureParserArtifactBundle,
) -> Result<CaptureParserOrtSession, (CaptureParserError, String)> {
    if bundle.runtime_kind != BERT_TOKEN_CLASSIFIER_RUNTIME_KIND {
        return Err((
            CaptureParserError::ManifestInvalid,
            format!(
                "bundle {} has unsupported runtime kind {}",
                bundle.parser, bundle.runtime_kind
            ),
        ));
    }

    let model = bundle
        .files
        .iter()
        .find(|file| file.logical_name == "model")
        .ok_or_else(|| {
            (
                CaptureParserError::ManifestInvalid,
                format!("bundle {} is missing model artifact entry", bundle.parser),
            )
        })?;
    let model_bytes = read_verified_artifact(manifest, model).map_err(|error| {
        (
            error,
            format!(
                "failed to read verified model artifact {} for bundle {}",
                model.path, bundle.parser
            ),
        )
    })?;
    let descriptor = InferenceSessionDescriptor {
        parser_family: bundle.parser.clone(),
        artifact_id: bundle.artifact_id.clone(),
        suite_version: manifest.suite_version.clone(),
        tensor_contract_version: bundle
            .tensor_contract_version
            .clone()
            .ok_or_else(|| {
                (
                    CaptureParserError::ManifestInvalid,
                    format!(
                        "bundle {} is missing tensorContractVersion",
                        bundle.parser
                    ),
                )
            })?,
    };
    let session = Session::builder()
        .map_err(|err| {
            (
                CaptureParserError::SessionLoadFailed,
                format!(
                    "failed to build ONNX session for bundle {}: {err}",
                    bundle.parser
                ),
            )
        })?
        .commit_from_memory(&model_bytes)
        .map_err(|err| {
            (
                CaptureParserError::SessionLoadFailed,
                format!(
                    "failed to load ONNX model bytes for bundle {}: {err}",
                    bundle.parser
                ),
            )
        })?;

    Ok(CaptureParserOrtSession {
        descriptor,
        session,
    })
}

fn tensor_to_array2(
    tensor: &RuntimeTensor,
) -> Result<Array2<i64>, (CaptureParserError, String)> {
    if tensor.dtype != "int64" || tensor.shape.len() != 2 {
        return Err((
            CaptureParserError::ManifestInvalid,
            format!(
                "unexpected tensor dtype {} or shape {:?}",
                tensor.dtype, tensor.shape
            ),
        ));
    }
    let RuntimeTensorData::Int64(values) = &tensor.data else {
        return Err((
            CaptureParserError::ManifestInvalid,
            "tensor data does not match int64 dtype".to_string(),
        ));
    };
    Array2::from_shape_vec((tensor.shape[0], tensor.shape[1]), values.clone()).map_err(|err| {
        (
            CaptureParserError::ManifestInvalid,
            format!("invalid tensor shape {:?}: {err}", tensor.shape),
        )
    })
}
