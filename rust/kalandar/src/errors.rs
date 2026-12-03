use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureParserError {
    NotWired,
    ManifestMissing,
    ManifestInvalid,
    ArtifactMissing,
    ArtifactIntegrityMismatch,
    SessionLoadFailed,
    InferenceFailed,
}

impl CaptureParserError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotWired => "host-capture-preview-not-wired",
            Self::ManifestMissing => "capture-parser-manifest-missing",
            Self::ManifestInvalid => "capture-parser-manifest-invalid",
            Self::ArtifactMissing => "capture-parser-artifact-missing",
            Self::ArtifactIntegrityMismatch => "capture-parser-artifact-integrity-mismatch",
            Self::SessionLoadFailed => "capture-parser-session-load-failed",
            Self::InferenceFailed => "capture-parser-inference-failed",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::NotWired => "Capture preview is not wired.",
            Self::ManifestMissing => "Capture parser manifest is missing.",
            Self::ManifestInvalid => "Capture parser manifest is invalid.",
            Self::ArtifactMissing => "Capture parser artifact is missing.",
            Self::ArtifactIntegrityMismatch => {
                "Capture parser artifact integrity verification failed."
            }
            Self::SessionLoadFailed => "Capture parser session could not be loaded.",
            Self::InferenceFailed => "Capture parser inference failed.",
        }
    }
}

impl fmt::Display for CaptureParserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message(), self.code())
    }
}

impl std::error::Error for CaptureParserError {}
