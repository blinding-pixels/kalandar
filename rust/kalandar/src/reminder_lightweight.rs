use super::{
    js::{self, normalize_whitespace, replace_first},
    postprocess::finalize_reminder_title,
    recurrence_exceptions::{classify_recurrence_exception, to_recurrence_exceptions},
    schedule::{context_for, ScheduleOutput},
    CapturePreviewReminderDraft, CapturePreviewRequest, CapturePreviewWarning, PreviewSchedule,
};
use crate::capture_spans::{CaptureSpanSource, TextSpan};
use fancy_regex::Regex;
use kalandar_dates::capture::{capture_schedule, CaptureKind};
use std::sync::OnceLock;

pub struct ReminderParseOutput {
    pub draft: CapturePreviewReminderDraft,
    pub warnings: Vec<CapturePreviewWarning>,
    pub schedule: Option<PreviewSchedule>,
}

pub fn parse_reminder_preview(
    text: &str,
    request: &CapturePreviewRequest,
    spans: &dyn CaptureSpanSource,
) -> ReminderParseOutput {
    let original = normalize_whitespace(text);
    let context = context_for(request);
    let (found, location, title) = match spans.schedule_spans(CaptureKind::Reminder, &original) {
        Some(labelled) => {
            let capture =
                capture_schedule(&original, CaptureKind::Reminder, Some(&labelled), &context);
            let schedule_spans = capture.spans.clone();
            let location_spans = spans.location_spans();
            let location = extract_model_location(&location_spans, &schedule_spans);
            let removed_spans = collect_removed_spans(&schedule_spans, &location_spans);
            let remaining = remove_byte_spans(&original, &removed_spans);
            let schedule_removed = !schedule_spans.is_empty();
            let found = ScheduleOutput::new(capture, &original);
            let title = finalize_reminder_title(&prefix_pass(&remaining), schedule_removed);
            (found, location, title)
        }
        None => {
            let working = prefix_pass(&original);
            let capture = capture_schedule(&working, CaptureKind::Reminder, None, &context);
            let schedule_removed = !capture.spans.is_empty();
            let found = ScheduleOutput::new(capture, &working);
            let title = finalize_reminder_title(&found.remaining, schedule_removed);
            (found, None, title)
        }
    };

    let recurrence_exception = found
        .texts
        .recurrence_exceptions
        .iter()
        .map(|raw| classify_recurrence_exception(raw, &context))
        .collect::<Vec<_>>();
    let recurrence_exceptions =
        to_recurrence_exceptions(&recurrence_exception, found.schedule.as_ref());
    let remind_at_text = found.texts.moment.clone().or_else(|| found.clock_time());
    let recurrence = found.reminder_recurrence();
    let context_hint = found.context_hint();
    let warnings = finalize_reminder_warnings(
        remind_at_text.as_deref(),
        recurrence.is_some(),
        found.warnings,
    );

    ReminderParseOutput {
        draft: CapturePreviewReminderDraft {
            title,
            remind_at_text,
            recurrence,
            recurrence_start_text: found.texts.recurrence_start,
            recurrence_end_text: found.texts.recurrence_end,
            recurrence_exceptions,
            recurrence_window_text: found.texts.recurrence_window,
            location,
            context_hint,
        },
        warnings,
        schedule: found.schedule,
    }
}

fn normalize_location_text(text: &str) -> Option<String> {
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static QUOTES: OnceLock<Regex> = OnceLock::new();
    static TRAILING: OnceLock<Regex> = OnceLock::new();
    let trimmed = js::trim(text);
    let without_prefix = replace_first(
        PREFIX.get_or_init(|| js::regex(r"(?i)^(?:at|in|on|@)\s+")),
        trimmed,
        "",
    );
    let unquoted = js::replace_all(
        QUOTES.get_or_init(|| js::regex(r#"^["']+|["']+$"#)),
        &without_prefix,
        "",
    );
    let stripped = js::replace_all(
        TRAILING.get_or_init(|| js::regex(r"[ ,;:.]+$")),
        &unquoted,
        "",
    );
    let normalized = normalize_whitespace(&stripped);
    (!normalized.is_empty()).then_some(normalized)
}

fn is_valid_model_location(span: &TextSpan) -> bool {
    static TRIGGER: OnceLock<Regex> = OnceLock::new();
    js::test(
        TRIGGER.get_or_init(|| {
            js::regex(r"(?i)^(?:(?:at|in|on|near|by)\s+|@|when\s+(?:i|we)\s+(?:get|arrive|reach|leave))")
        }),
        js::trim(&span.text),
    )
}

fn extract_model_location(
    location_spans: &[TextSpan],
    schedule_spans: &[kalandar_dates::capture::ScheduleSpan],
) -> Option<String> {
    location_spans
        .iter()
        .filter(|span| {
            is_valid_model_location(span)
                && !schedule_spans
                    .iter()
                    .any(|sched| span.start < sched.end && sched.start < span.end)
        })
        .find_map(|span| normalize_location_text(&span.text))
}

fn collect_removed_spans(
    schedule_spans: &[kalandar_dates::capture::ScheduleSpan],
    location_spans: &[TextSpan],
) -> Vec<(usize, usize)> {
    let mut removed: Vec<(usize, usize)> = schedule_spans
        .iter()
        .map(|span| (span.start, span.end))
        .collect();
    if let Some(location) = location_spans.iter().find(|span| {
        is_valid_model_location(span)
            && !schedule_spans
                .iter()
                .any(|sched| span.start < sched.end && sched.start < span.end)
    }) {
        removed.push((location.start, location.end));
    }
    removed
}

fn remove_byte_spans(text: &str, spans: &[(usize, usize)]) -> String {
    let mut ordered = spans.to_vec();
    ordered.sort_by_key(|(start, end)| (*start, *end));
    let mut output = String::new();
    let mut cursor = 0;
    for (start, end) in ordered {
        if start >= cursor {
            output.push_str(js::slice(text, cursor, start));
            output.push(' ');
        }
        cursor = cursor.max(end);
    }
    output.push_str(js::slice(text, cursor, text.len()));
    normalize_whitespace(&output)
}

pub(crate) fn trailing_filler_patterns() -> &'static [Regex] {
    static REGEXES: OnceLock<Vec<Regex>> = OnceLock::new();
    REGEXES.get_or_init(|| {
        [
            r"(?i)[\s,.-]+\blol\b[!?.]*$",
            r"(?i)[\s,.-]+\bpls\b[!?.]*$",
            r"(?i)[\s,.-]+\bplease\b[!?.]*$",
            r"(?i)[!?.]+$",
        ]
        .into_iter()
        .map(js::regex)
        .collect()
    })
}

fn prefix_pass(working: &str) -> String {
    strip_prefixes(working)
}

fn strip_prefixes(input: &str) -> String {
    let mut working = input.to_string();
    for pattern in prefix_filler_patterns() {
        working = replace_first(pattern, &working, "");
    }
    for pattern in prefix_patterns() {
        working = replace_first(pattern, &working, " ");
    }
    for pattern in trailing_filler_patterns() {
        working = replace_first(pattern, &working, "");
    }
    normalize_whitespace(&working)
}

fn build_reminder_warnings(
    remind_at: Option<&str>,
    has_recurrence: bool,
) -> Vec<CapturePreviewWarning> {
    if remind_at.is_some_and(|text| !text.is_empty()) || has_recurrence {
        return Vec::new();
    }
    vec![CapturePreviewWarning {
        code: "no_remind_time".to_string(),
        severity: "warning".to_string(),
        message: "No time specified for reminder.".to_string(),
    }]
}

fn finalize_reminder_warnings(
    remind_at: Option<&str>,
    has_recurrence: bool,
    schedule_warnings: Vec<CapturePreviewWarning>,
) -> Vec<CapturePreviewWarning> {
    let mut warnings = build_reminder_warnings(remind_at, has_recurrence);
    warnings.extend(schedule_warnings);
    warnings
}

fn prefix_filler_patterns() -> &'static [Regex] {
    static REGEXES: OnceLock<Vec<Regex>> = OnceLock::new();
    REGEXES.get_or_init(|| {
        [
            r"^[\p{Emoji}\p{Emoji_Modifier}\p{Emoji_Component}\x{FE0F}\x{200D}\s!?.,:;-]+",
            r"(?i)^\s*(?:hey|yo|pls|please)\b[\s,:-]*",
        ]
        .into_iter()
        .map(js::regex)
        .collect()
    })
}

fn prefix_patterns() -> &'static [Regex] {
    static REGEXES: OnceLock<Vec<Regex>> = OnceLock::new();
    REGEXES.get_or_init(|| {
        [
            r"(?i)\bpls\s+remind\s+me\s+to\b",
            r"(?i)\bpls\s+remind\s+me\b",
            r"(?i)\bplease\s+to\s+remind\s+me\s+about\b",
            r"(?i)\bplease\s+to\s+remind\s+me\b",
            r"(?i)\bhey\s+remind\s+me\b",
            r"(?i)\byo\s+remind\s+me\b",
            r"(?i)\bgotta\s+remember\s+to\b",
            r"(?i)\bneed\s+to\s+remember\b",
            r"(?i)\bneed\s+to\s+remembr\s+to\b",
            r"(?i)\bi should probably remember to\b",
            r"(?i)\bremind\s*me\s+to\b",
            r"(?i)\bremind\s*me\s+about\b",
            r"(?i)\bremind\s*me\s+that\b",
            r"(?i)\bremind\s*me\s+2\b",
            r"(?i)\bremind\s*me\s+two\b",
            r"(?i)\bremind\s*me\b",
            r"(?i)\bremindme\s+to\b",
            r"(?i)\bremindme\b",
            r"(?i)\brmind\s+me\b",
            r"(?i)\bremnd me\b",
            r"(?i)\bremmber\s+to\b",
            r"(?i)\brememeber\b",
            r"(?i)\bremember\s+to\b",
            r"(?i)\bremember\b",
            r"(?i)\bdon'?t\s+let\s+me\s+forget\s+about\b",
            r"(?i)\bdon'?t\s+forget\s+to\b",
            r"(?i)\bdon'?t\s+forget\b",
            r"(?i)\bdont\s+forget\s+to\b",
            r"(?i)\bdont\s+forget\b",
            r"(?i)\bdont\s+foreget\b",
            r"(?i)\bdont\s+fore?get\b",
            r"(?i)\bdont\s+let\s+me\s+forgt\b",
            r"(?i)\bdont\s+let\s+me\s+forget\b",
            r"(?i)\bdont\s+4get\b",
            r"(?i)\bnote\s+to\s+self\b",
            r"(?i)\bping\s+me\s+about\b",
            r"(?i)\bping\s+me\s+to\b",
            r"(?i)\bping\s+me\b",
            r"(?i)\bheads\s+up\b",
        ]
        .into_iter()
        .map(js::regex)
        .collect()
    })
}
