use kalandar_dates::capture::{CaptureKind, LabelledSpan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextSpan {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) text: String,
}

pub(crate) trait CaptureSpanSource {
    fn schedule_spans(&self, kind: CaptureKind, line: &str) -> Option<Vec<LabelledSpan>>;

    fn location_spans(&self) -> Vec<TextSpan> {
        Vec::new()
    }
}

pub(crate) struct RuleCaptureSpans;

impl CaptureSpanSource for RuleCaptureSpans {
    fn schedule_spans(&self, _kind: CaptureKind, _line: &str) -> Option<Vec<LabelledSpan>> {
        None
    }
}

#[cfg(feature = "onnx")]
pub(crate) use model::{CaptureParserRuntime, ModelCaptureSpans};

#[cfg(feature = "onnx")]
mod model {
    use super::{CaptureSpanSource, TextSpan};
    use crate::{
        build_token_classification_request, decode_first_piece_spans,
        intent::IntentRoute,
        intent_manifest::{classify_intent_with, load_tiny_intent_model},
        intent_model::TinyIntentModel,
        ort_runtime::load_ort_session_detailed,
        CaptureParserArtifactBundle, CaptureParserArtifactManifest, CaptureParserError,
        CaptureParserOrtSession, CaptureWordPieceTokenizer, DecodedSpan, RuntimeTensorData,
        LOGITS_OUTPUT_TENSOR_NAME,
    };
    use kalandar_dates::capture::{CaptureKind, LabelledSpan, Role};
    use std::{
        cell::RefCell,
        collections::BTreeMap,
        fmt,
        sync::{Arc, Mutex},
    };

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct TokenizerCacheKey {
        vocab_sha256: String,
        max_sequence_length: usize,
        do_lower_case: bool,
        unk_token: String,
        cls_token: String,
        sep_token: String,
        pad_token: String,
    }

    pub(crate) struct CaptureParserRuntime {
        pub(crate) manifest: CaptureParserArtifactManifest,
        intent_model: Mutex<Option<Arc<TinyIntentModel>>>,
        tokenizers: Mutex<BTreeMap<TokenizerCacheKey, Arc<CaptureWordPieceTokenizer>>>,
        task_session: Mutex<Option<CaptureParserOrtSession>>,
        reminder_session: Mutex<Option<CaptureParserOrtSession>>,
        calendar_session: Mutex<Option<CaptureParserOrtSession>>,
        last_error_detail: Mutex<Option<String>>,
    }

    impl fmt::Debug for CaptureParserRuntime {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("CaptureParserRuntime")
                .field("root", &self.manifest.root)
                .field("suite_version", &self.manifest.suite_version)
                .finish()
        }
    }

    impl CaptureParserRuntime {
        pub(crate) fn new(manifest: CaptureParserArtifactManifest) -> Self {
            Self {
                manifest,
                intent_model: Mutex::new(None),
                tokenizers: Mutex::new(BTreeMap::new()),
                task_session: Mutex::new(None),
                reminder_session: Mutex::new(None),
                calendar_session: Mutex::new(None),
                last_error_detail: Mutex::new(None),
            }
        }

        pub(crate) fn last_error_detail(&self) -> Option<String> {
            self.last_error_detail
                .lock()
                .ok()
                .and_then(|detail| detail.clone())
        }

        fn record_error_detail(&self, detail: String) {
            if let Ok(mut slot) = self.last_error_detail.lock() {
                *slot = Some(detail);
            }
        }

        fn clear_error_detail(&self) {
            if let Ok(mut slot) = self.last_error_detail.lock() {
                *slot = None;
            }
        }

        pub(crate) fn classify_intent(&self, input: &str) -> Result<IntentRoute, CaptureParserError> {
            let model = self.intent_model()?;
            Ok(classify_intent_with(model.as_ref(), input))
        }

        fn intent_model(&self) -> Result<Arc<TinyIntentModel>, CaptureParserError> {
            let mut slot = self.intent_model.lock().map_err(|_| {
                self.record_error_detail("intent model lock was poisoned".to_string());
                CaptureParserError::InferenceFailed
            })?;
            if let Some(model) = slot.as_ref() {
                return Ok(Arc::clone(model));
            }
            let model = load_tiny_intent_model(&self.manifest).inspect_err(|error| {
                self.record_error_detail(format!("failed to load intent model: {error}"));
            })?;
            *slot = Some(Arc::clone(&model));
            Ok(model)
        }

        fn tokenizer_for(
            &self,
            bundle: &CaptureParserArtifactBundle,
        ) -> Result<Arc<CaptureWordPieceTokenizer>, CaptureParserError> {
            let tokenizer_manifest = bundle
                .tokenizer
                .as_ref()
                .ok_or(CaptureParserError::ManifestInvalid)?;
            let vocab_file = bundle
                .files
                .iter()
                .find(|file| file.logical_name == "vocab")
                .ok_or(CaptureParserError::ManifestInvalid)?;
            let key = TokenizerCacheKey {
                vocab_sha256: vocab_file.sha256.clone(),
                max_sequence_length: tokenizer_manifest.max_sequence_length,
                do_lower_case: tokenizer_manifest.do_lower_case,
                unk_token: tokenizer_manifest.unk_token.clone(),
                cls_token: tokenizer_manifest.cls_token.clone(),
                sep_token: tokenizer_manifest.sep_token.clone(),
                pad_token: tokenizer_manifest.pad_token.clone(),
            };
            let mut cache = self.tokenizers.lock().map_err(|_| {
                self.record_error_detail("tokenizer cache lock was poisoned".to_string());
                CaptureParserError::InferenceFailed
            })?;
            if let Some(tokenizer) = cache.get(&key) {
                return Ok(Arc::clone(tokenizer));
            }
            let tokenizer = Arc::new(
                CaptureWordPieceTokenizer::load(&self.manifest, bundle).inspect_err(|error| {
                    self.record_error_detail(format!(
                        "failed to load tokenizer for bundle {}: {error}",
                        bundle.parser
                    ));
                })?,
            );
            cache.insert(key, Arc::clone(&tokenizer));
            Ok(tokenizer)
        }

        fn session_slot(&self, kind: CaptureKind) -> &Mutex<Option<CaptureParserOrtSession>> {
            match kind {
                CaptureKind::Task => &self.task_session,
                CaptureKind::Reminder => &self.reminder_session,
                CaptureKind::CalendarEvent => &self.calendar_session,
            }
        }

        pub(crate) fn warm_up(&self) -> Result<(), CaptureParserError> {
            self.clear_error_detail();
            let _ = self.intent_model()?;
            for kind in [
                CaptureKind::Task,
                CaptureKind::Reminder,
                CaptureKind::CalendarEvent,
            ] {
                let bundle = self
                    .manifest
                    .bundle(parser_family(kind))
                    .ok_or(CaptureParserError::ManifestInvalid)?;
                let _ = self.tokenizer_for(bundle)?;
                let mut slot = self.session_slot(kind).lock().map_err(|_| {
                    self.record_error_detail(format!(
                        "{} session lock was poisoned",
                        parser_family(kind)
                    ));
                    CaptureParserError::SessionLoadFailed
                })?;
                if slot.is_none() {
                    let session =
                        load_ort_session_detailed(&self.manifest, bundle).map_err(|(err, detail)| {
                            self.record_error_detail(detail);
                            err
                        })?;
                    *slot = Some(session);
                }
            }
            Ok(())
        }

        pub(crate) fn decode_model_spans(
            &self,
            kind: CaptureKind,
            line: &str,
        ) -> Result<Vec<DecodedSpan>, CaptureParserError> {
            let bundle = self
                .manifest
                .bundle(parser_family(kind))
                .ok_or(CaptureParserError::ManifestInvalid)?;
            let decoding = bundle.sequence_decoding()?;
            let tokenizer = self.tokenizer_for(bundle)?;
            let encoded = tokenizer.encode(line);
            let request = build_token_classification_request(&self.manifest, bundle, &encoded)?;

            let output = {
                let mut slot = self.session_slot(kind).lock().map_err(|_| {
                    self.record_error_detail(format!(
                        "{} session lock was poisoned",
                        parser_family(kind)
                    ));
                    CaptureParserError::InferenceFailed
                })?;
                if slot.is_none() {
                    let session =
                        load_ort_session_detailed(&self.manifest, bundle).map_err(|(err, detail)| {
                            self.record_error_detail(detail);
                            err
                        })?;
                    *slot = Some(session);
                }
                let session = slot.as_mut().ok_or(CaptureParserError::InferenceFailed)?;
                session.run_detailed(&request).map_err(|(err, detail)| {
                    self.record_error_detail(detail);
                    err
                })?
            };

            let RuntimeTensorData::Float32(logits) = &output
                .outputs
                .get(LOGITS_OUTPUT_TENSOR_NAME)
                .ok_or(CaptureParserError::InferenceFailed)?
                .data
            else {
                self.record_error_detail("logits output tensor was not float32".to_string());
                return Err(CaptureParserError::InferenceFailed);
            };
            decode_first_piece_spans(line, &encoded.offsets, logits, &bundle.labels, decoding)
                .map_err(|err| {
                    self.record_error_detail(format!("sequence decoding failed: {err}"));
                    CaptureParserError::InferenceFailed
                })
        }
    }

    pub(crate) struct ModelCaptureSpans<'a> {
        runtime: &'a CaptureParserRuntime,
        failure: RefCell<Option<CaptureParserError>>,
        locations: RefCell<Vec<TextSpan>>,
    }

    impl<'a> ModelCaptureSpans<'a> {
        pub(crate) fn new(runtime: &'a CaptureParserRuntime) -> Self {
            Self {
                runtime,
                failure: RefCell::new(None),
                locations: RefCell::new(Vec::new()),
            }
        }

        pub(crate) fn take_failure(&self) -> Option<CaptureParserError> {
            self.failure.borrow_mut().take()
        }
    }

    impl CaptureSpanSource for ModelCaptureSpans<'_> {
        fn schedule_spans(&self, kind: CaptureKind, line: &str) -> Option<Vec<LabelledSpan>> {
            match self.runtime.decode_model_spans(kind, line) {
                Ok(decoded) => {
                    *self.locations.borrow_mut() = decoded
                        .iter()
                        .filter(|span| span.label == "location")
                        .map(|span| TextSpan {
                            start: span.start,
                            end: span.end,
                            text: span.text.clone(),
                        })
                        .collect();
                    Some(
                        decoded
                            .iter()
                            .filter_map(|span| {
                                Role::from_label(&span.label)
                                    .map(|role| LabelledSpan::new(role, span.start, span.end))
                            })
                            .collect(),
                    )
                }
                Err(error) => {
                    self.failure.borrow_mut().get_or_insert(error);
                    None
                }
            }
        }

        fn location_spans(&self) -> Vec<TextSpan> {
            self.locations.borrow().clone()
        }
    }

    fn parser_family(kind: CaptureKind) -> &'static str {
        match kind {
            CaptureKind::Task => "task",
            CaptureKind::Reminder => "reminder",
            CaptureKind::CalendarEvent => "calendar",
        }
    }
}
