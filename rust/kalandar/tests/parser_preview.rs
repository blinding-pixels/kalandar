use chrono::NaiveTime;
use kalandar::{CaptureParser, CapturePreviewRequest, CapturePreviewResult};
use kalandar_dates::capture::Settings;
use serde::Deserialize;
use std::{collections::BTreeSet, env, fs, path::PathBuf};

#[derive(Debug, Deserialize)]
struct IntentFixture {
    id: String,
    input: String,
    oracle: IntentOracle,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct IntentOracle {
    kind: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskFixture {
    id: String,
    input: String,
    timezone: String,
    known_assignees: Option<Vec<String>>,
    oracle: TaskOracle,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct TaskOracle {
    kind: String,
    title: Option<String>,
    assignees: Vec<String>,
    project_hint: Option<String>,
    tags: Vec<String>,
    priority: Option<String>,
    status: Option<String>,
    due_date_text: Option<String>,
    due_time_text: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReminderFixture {
    id: String,
    input: String,
    timezone: String,
    oracle: ReminderOracle,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ReminderOracle {
    kind: String,
    title: Option<String>,
    remind_at_text: Option<String>,
    recurrence_start_text: Option<String>,
    recurrence_end_text: Option<String>,
    recurrence_window_text: Option<String>,
    context_hint: Option<String>,
    recurrence_exceptions: Vec<ReminderExceptionOracle>,
    recurrence: Option<ReminderRecurrenceOracle>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct ReminderRecurrenceOracle {
    frequency: Option<String>,
    interval: u32,
    days: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct ReminderExceptionOracle {
    raw: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CalendarFixture {
    id: String,
    input: String,
    timezone: String,
    locale: String,
    oracle: CalendarOracle,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct CalendarOracle {
    kind: String,
    title: Option<String>,
    date_text: Option<String>,
    time_text: Option<String>,
    end_time_text: Option<String>,
    duration_minutes: Option<u32>,
    location: Option<String>,
    recurrence_text: Option<String>,
    recurrence_start_text: Option<String>,
    recurrence_end_text: Option<String>,
    recurrence_exceptions: Vec<ReminderExceptionOracle>,
    attendees: Vec<String>,
}

fn load_fixtures<T>(relative_path: &str) -> Vec<T>
where
    T: for<'de> Deserialize<'de>,
{
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/kalandar")
        .join(relative_path);
    let contents = fs::read_to_string(path).expect("fixture json should exist");
    serde_json::from_str(&contents).expect("fixture json should parse")
}

fn capture_parser_resource_root() -> Option<PathBuf> {
    env::var_os("KALANDAR_CAPTURE_RESOURCE_ROOT").map(PathBuf::from)
}

fn parser() -> Option<CaptureParser> {
    let Some(resource_root) = capture_parser_resource_root() else {
        eprintln!("skipping resource-backed capture parser test: KALANDAR_CAPTURE_RESOURCE_ROOT is not set");
        return None;
    };
    Some(CaptureParser::new(resource_root).expect("resource manifest should load"))
}

fn preview_request(
    input: &str,
    timezone: &str,
    locale: Option<&str>,
    known_assignees: Option<Vec<String>>,
) -> CapturePreviewRequest {
    CapturePreviewRequest {
        text: input.to_string(),
        now_iso: Some("2026-05-16T12:00:00.000Z".to_string()),
        timezone: timezone.to_string(),
        locale: locale.map(str::to_string),
        known_assignees,
        settings: None,
        skip_status: false,
    }
}

fn normalize_text(value: Option<&str>) -> Option<String> {
    value.and_then(|entry| {
        let normalized = entry.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            None
        } else {
            Some(normalized.to_lowercase())
        }
    })
}

fn normalize_list(values: &[String]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn normalize_task_preview(preview: &CapturePreviewResult) -> TaskOracle {
    let task = preview
        .task
        .as_ref()
        .expect("task preview should be present");
    TaskOracle {
        kind: preview.kind.to_string(),
        title: normalize_text(Some(task.title.as_str())),
        assignees: normalize_list(&task.assignees),
        project_hint: normalize_text(task.project_hint.as_deref()),
        tags: normalize_list(&task.tags),
        priority: normalize_text(task.priority.as_deref()),
        status: normalize_text(task.status.as_deref()),
        due_date_text: normalize_text(task.due_date_text.as_deref()),
        due_time_text: normalize_text(task.due_time_text.as_deref()),
    }
}

fn normalize_reminder_preview(preview: &CapturePreviewResult) -> ReminderOracle {
    let reminder = preview
        .reminder
        .as_ref()
        .expect("reminder preview should be present");
    ReminderOracle {
        kind: preview.kind.to_string(),
        title: normalize_text(Some(reminder.title.as_str())),
        remind_at_text: normalize_text(reminder.remind_at_text.as_deref()),
        recurrence_start_text: normalize_text(reminder.recurrence_start_text.as_deref()),
        recurrence_end_text: normalize_text(reminder.recurrence_end_text.as_deref()),
        recurrence_window_text: normalize_text(reminder.recurrence_window_text.as_deref()),
        context_hint: normalize_text(reminder.context_hint.as_deref()),
        recurrence_exceptions: reminder
            .recurrence_exceptions
            .iter()
            .map(|exception| ReminderExceptionOracle {
                raw: normalize_text(Some(exception.raw.as_str())),
            })
            .collect(),
        recurrence: reminder
            .recurrence
            .as_ref()
            .map(|recurrence| ReminderRecurrenceOracle {
                frequency: normalize_text(Some(recurrence.frequency.as_str())),
                interval: recurrence.interval,
                days: recurrence.days.as_ref().map(|days| normalize_list(days)),
            }),
    }
}

fn normalize_calendar_preview(preview: &CapturePreviewResult) -> CalendarOracle {
    let event = preview
        .event
        .as_ref()
        .expect("calendar preview should be present");
    CalendarOracle {
        kind: preview.kind.to_string(),
        title: normalize_text(event.title.as_deref()),
        date_text: normalize_text(event.date_text.as_deref()),
        time_text: normalize_text(event.time_text.as_deref()),
        end_time_text: normalize_text(event.end_time_text.as_deref()),
        duration_minutes: event.duration_minutes,
        location: normalize_text(event.location.as_deref()),
        recurrence_text: normalize_text(event.recurrence_text.as_deref()),
        recurrence_start_text: normalize_text(event.recurrence_start_text.as_deref()),
        recurrence_end_text: normalize_text(event.recurrence_end_text.as_deref()),
        recurrence_exceptions: event
            .recurrence_exceptions
            .iter()
            .map(|exception| ReminderExceptionOracle {
                raw: normalize_text(Some(exception.raw.as_str())),
            })
            .collect(),
        attendees: normalize_list(&event.attendees),
    }
}

#[test]
fn rules_preview_matches_intent_oracle_goldens() {
    let fixtures: Vec<IntentFixture> = load_fixtures("intent/goldens.json");

    for fixture in fixtures {
        let preview = kalandar::preview_capture_rules(preview_request(
            &fixture.input,
            "America/New_York",
            Some("en-US"),
            None,
        ));
        assert_eq!(
            preview.kind, fixture.oracle.kind,
            "intent fixture {}",
            fixture.id
        );
    }
}

#[test]
fn rules_preview_matches_task_oracle_goldens() {
    let fixtures: Vec<TaskFixture> = load_fixtures("task/goldens.json");

    for fixture in fixtures {
        let preview = kalandar::preview_capture_rules(preview_request(
            &fixture.input,
            &fixture.timezone,
            Some("en-US"),
            fixture.known_assignees.clone(),
        ));
        assert_eq!(
            preview.kind, "task",
            "task fixture {} routed to {}",
            fixture.id, preview.kind
        );
        assert_eq!(
            normalize_task_preview(&preview),
            fixture.oracle,
            "task fixture {}",
            fixture.id
        );
    }
}

#[test]
fn rules_preview_matches_reminder_oracle_goldens() {
    let fixtures: Vec<ReminderFixture> = load_fixtures("reminder/goldens.json");

    for fixture in fixtures {
        let preview = kalandar::preview_capture_rules(preview_request(
            &fixture.input,
            &fixture.timezone,
            Some("en-US"),
            None,
        ));
        assert_eq!(
            preview.kind, "reminder",
            "reminder fixture {} routed to {}",
            fixture.id, preview.kind
        );
        assert_eq!(
            normalize_reminder_preview(&preview),
            fixture.oracle,
            "reminder fixture {}",
            fixture.id
        );
    }
}

#[test]
fn rules_preview_matches_calendar_oracle_goldens() {
    let fixtures: Vec<CalendarFixture> = load_fixtures("calendar/goldens.json");

    for fixture in fixtures {
        let preview = kalandar::preview_capture_rules(preview_request(
            &fixture.input,
            &fixture.timezone,
            Some(&fixture.locale),
            None,
        ));
        assert_eq!(
            preview.kind, "calendar-event",
            "calendar fixture {} routed to {}",
            fixture.id, preview.kind
        );
        assert_eq!(
            normalize_calendar_preview(&preview),
            fixture.oracle,
            "calendar fixture {}",
            fixture.id
        );
    }
}

#[test]
fn preview_capture_routes_task_drafts_through_runtime() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "finish report tomorrow at 3pm with Sara #finance high priority".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: Some(vec!["Sara".to_string()]),
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "task");
    assert!(preview.confidence > 0.5);
    let task = preview.task.expect("task preview should be present");
    assert_eq!(task.title, "finish report");
    assert_eq!(task.assignees, vec!["Sara"]);
    assert_eq!(task.tags, vec!["#finance"]);
    assert_eq!(task.priority.as_deref(), Some("high"));
    assert_eq!(task.due_date_text.as_deref(), Some("tomorrow"));
    assert_eq!(task.due_time_text.as_deref(), Some("3pm"));
}

#[test]
fn preview_capture_preserves_contextual_with_phrases_in_task_titles() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "task: meeting with Sarah next monday at noon".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: Some(vec!["Sarah".to_string()]),
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "task");
    let task = preview.task.expect("task preview should be present");
    assert_eq!(task.title, "meeting with Sarah");
    assert!(task.assignees.is_empty());
    assert_eq!(task.due_date_text.as_deref(), Some("next monday"));
    assert_eq!(task.due_time_text.as_deref(), Some("noon"));
}

#[test]
fn preview_capture_preserves_imperative_task_title_prefixes() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "task: finally finish the Q2 board deck draft for Project Atlas with Nina and Omar by the first business day next month, high priority, 90 minutes, in progress, tags #finance #board".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: Some(vec!["Nina".to_string(), "Omar".to_string()]),
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "task");
    let task = preview.task.expect("task preview should be present");
    assert_eq!(task.title, "finally finish the Q2 board deck draft");
    assert_eq!(task.project_hint.as_deref(), Some("Project Atlas"));
    assert_eq!(task.assignees, vec!["Nina", "Omar"]);
}

#[test]
fn preview_capture_routes_reminder_drafts_through_runtime() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "remind me to water plants every other saturday at 9am".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "reminder");
    let reminder = preview
        .reminder
        .expect("reminder preview should be present");
    assert_eq!(reminder.title, "Water Plants");
    assert_eq!(reminder.remind_at_text.as_deref(), Some("9am"));
    assert_eq!(
        reminder.recurrence.as_ref().map(|value| value.interval),
        Some(2)
    );
}

#[test]
fn preview_capture_routes_calendar_drafts_through_runtime() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "meeting with Sara tomorrow 3pm to 4pm at office".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "calendar-event");
    let event = preview
        .event
        .expect("calendar event preview should be present");
    assert!(event.attendees.is_empty());
    assert_eq!(event.date_text.as_deref(), Some("tomorrow"));
    assert_eq!(event.time_text.as_deref(), Some("3pm"));
    assert_eq!(event.end_time_text.as_deref(), Some("4pm"));
    assert_eq!(event.location.as_deref(), Some("office"));
}

#[test]
fn preview_capture_keeps_low_signal_text_as_thought() {
    let Some(parser) = parser() else {
        return;
    };

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "idea about better shell notifications".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });

    assert_eq!(preview.kind, "thought");
    assert_eq!(
        preview
            .thought
            .expect("thought preview should be present")
            .text,
        "idea about better shell notifications"
    );
}

#[test]
fn preview_capture_includes_the_resolved_schedule() {
    let Some(parser) = parser() else {
        return;
    };
    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "task: finish report tomorrow at 3pm".to_string(),
        now_iso: Some("2026-05-16T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });
    let start = preview
        .schedule
        .and_then(|schedule| schedule.start)
        .expect("resolved start");
    assert_eq!(start.local.as_deref(), Some("2026-05-17T15:00:00"));
    assert_eq!(start.instant.as_deref(), Some("2026-05-17T15:00:00-04:00"));

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "reminder: water plants every other saturday at 9am".to_string(),
        now_iso: Some("2026-05-16T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });
    let recurrence = preview
        .schedule
        .and_then(|schedule| schedule.recurrence)
        .expect("resolved recurrence");
    assert_eq!(recurrence.rrule, "FREQ=WEEKLY;INTERVAL=2;BYDAY=SA");
    assert_eq!(recurrence.time.as_deref(), Some("09:00"));

    let preview = parser.preview_capture(CapturePreviewRequest {
        text: "task: buy groceries".to_string(),
        now_iso: Some("2026-05-16T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });
    assert!(preview.schedule.is_none());
}

#[test]
fn preview_capture_reads_schedule_spans_from_the_models() {
    let Some(parser) = parser() else {
        return;
    };
    let request = |text: &str| CapturePreviewRequest {
        text: text.to_string(),
        now_iso: Some("2026-10-19T15:00:00Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: None,
        known_assignees: None,
        settings: None,
        skip_status: false,
    };

    let modelled = parser.preview_capture(request(
        "task: call the bank about the may 5 statement next tuesday",
    ));
    let rules_only = kalandar::preview_capture_rules(request(
        "task: call the bank about the may 5 statement next tuesday",
    ));
    let due = |result: &CapturePreviewResult| {
        result
            .schedule
            .as_ref()
            .and_then(|schedule| schedule.start.as_ref())
            .map(|start| start.date.clone())
    };
    assert_eq!(due(&rules_only).as_deref(), Some("2027-05-05"));
    assert_eq!(due(&modelled).as_deref(), Some("2026-10-27"));
    assert_eq!(
        modelled.task.as_ref().map(|task| task.title.as_str()),
        Some("call the bank about the may 5 statement")
    );

    let chapter = parser.preview_capture(request("task: review chapter 12 tomorrow morning"));
    assert_eq!(
        chapter.task.as_ref().map(|task| task.title.as_str()),
        Some("review chapter 12")
    );
}

#[test]
fn preview_capture_reads_times_of_day_from_the_callers_settings() {
    let Some(parser) = parser() else {
        return;
    };
    let request = |settings| CapturePreviewRequest {
        text: "remind me to water plants tomorrow evening".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "America/New_York".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings,
        skip_status: false,
    };
    let evening_time = |preview: CapturePreviewResult| {
        preview
            .schedule
            .and_then(|schedule| schedule.start)
            .and_then(|start| start.time)
    };

    let default = evening_time(parser.preview_capture(request(None)));
    let custom = evening_time(parser.preview_capture(request(Some(Settings {
        evening: NaiveTime::from_hms_opt(18, 30, 0).expect("valid time"),
        ..Settings::default()
    }))));

    assert_eq!(default.as_deref(), Some("19:00"));
    assert_eq!(custom.as_deref(), Some("18:30"));
}

#[test]
fn preview_capture_preserves_locale_for_reminders_even_with_custom_settings() {
    let holiday_request = CapturePreviewRequest {
        text: "remind me to buy turkey on Thanksgiving".to_string(),
        now_iso: Some("2026-01-15T12:00:00.000Z".to_string()),
        timezone: "UTC".to_string(),
        locale: Some("en-CA".to_string()),
        known_assignees: None,
        settings: Some(Settings::default()),
        skip_status: false,
    };
    let day_first_request = CapturePreviewRequest {
        text: "remind me to pay rent on 03/04".to_string(),
        now_iso: Some("2026-01-15T12:00:00.000Z".to_string()),
        timezone: "Europe/London".to_string(),
        locale: Some("en-GB".to_string()),
        known_assignees: None,
        settings: Some(Settings {
            day_first: true,
            ..Settings::default()
        }),
        skip_status: false,
    };
    let start_date = |result: CapturePreviewResult| {
        result
            .schedule
            .and_then(|s| s.start)
            .map(|m| m.date)
    };

    assert_eq!(
        start_date(kalandar::preview_capture_rules(holiday_request.clone())).as_deref(),
        Some("2026-10-12")
    );
    assert_eq!(
        start_date(kalandar::preview_capture_rules(day_first_request.clone())).as_deref(),
        Some("2026-04-03")
    );

    if let Some(parser) = parser() {
        assert_eq!(
            start_date(parser.preview_capture(holiday_request)).as_deref(),
            Some("2026-10-12")
        );
        assert_eq!(
            start_date(parser.preview_capture(day_first_request)).as_deref(),
            Some("2026-04-03")
        );
    }
}

#[test]
fn preview_capture_rejects_unknown_timezones_and_invalid_timestamps() {
    let bad_tz = kalandar::preview_capture_rules(CapturePreviewRequest {
        text: "task: buy milk tomorrow".to_string(),
        now_iso: Some("2026-05-04T12:00:00.000Z".to_string()),
        timezone: "Mars/Olympus_Mons".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });
    assert_eq!(bad_tz.kind, "unsupported");
    assert_eq!(
        bad_tz.unavailable_reason.as_deref(),
        Some("capture-timezone-invalid")
    );

    let bad_now = kalandar::preview_capture_rules(CapturePreviewRequest {
        text: "task: buy milk tomorrow".to_string(),
        now_iso: Some("not-a-timestamp".to_string()),
        timezone: "UTC".to_string(),
        locale: Some("en-US".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    });
    assert_eq!(bad_now.kind, "unsupported");
    assert_eq!(
        bad_now.unavailable_reason.as_deref(),
        Some("capture-timestamp-invalid")
    );
}

#[test]
fn preview_capture_preserves_full_titles_and_trims_dangling_schedule_prepositions() {
    let request = |text: &str| CapturePreviewRequest {
        text: text.to_string(),
        now_iso: Some("2026-12-03T07:00:00.000Z".to_string()),
        timezone: "Asia/Kolkata".to_string(),
        locale: Some("en-IN".to_string()),
        known_assignees: None,
        settings: None,
        skip_status: false,
    };

    let check = |run: &dyn Fn(CapturePreviewRequest) -> CapturePreviewResult| {
        let dance = run(request("learning first dance in the key of G"));
        assert_eq!(dance.kind, "task");
        assert_eq!(
            dance.task.as_ref().map(|t| t.title.as_str()),
            Some("learning first dance in the key of G")
        );

        let dance_dated = run(request("learning first dance in the key of G tomorrow"));
        assert_eq!(
            dance_dated.task.as_ref().map(|t| t.title.as_str()),
            Some("learning first dance in the key of G")
        );

        let convo = run(request("in conversation with priya sharma tomorrow at 5pm"));
        assert_eq!(convo.kind, "calendar-event");
        assert_eq!(
            convo.event.as_ref().and_then(|e| e.title.as_deref()),
            Some("In Conversation with Priya Sharma")
        );

        let convo_task = run(request("task: in conversation with Priya Sharma tomorrow"));
        assert_eq!(convo_task.kind, "task");
        assert_eq!(
            convo_task.task.as_ref().map(|t| t.title.as_str()),
            Some("in conversation with Priya Sharma")
        );
        assert!(convo_task
            .task
            .as_ref()
            .is_some_and(|t| t.assignees.is_empty()));

        let plumber = run(request("Remind me to Call the plumber for tomorrow at noon"));
        assert_eq!(plumber.kind, "reminder");
        assert_eq!(
            plumber.reminder.as_ref().map(|r| r.title.as_str()),
            Some("Call the Plumber")
        );

        let wedding = run(request("Raj and Priyas wedding on the 5th in 2 months"));
        assert_eq!(wedding.kind, "calendar-event");
        assert_eq!(
            wedding.event.as_ref().and_then(|e| e.title.as_deref()),
            Some("Raj and Priyas Wedding")
        );
        assert!(wedding
            .event
            .as_ref()
            .is_some_and(|e| e.attendees.is_empty()));
        assert_eq!(
            wedding
                .schedule
                .as_ref()
                .and_then(|s| s.start.as_ref())
                .map(|m| m.date.as_str()),
            Some("2027-02-05")
        );

        let jester = run(request("task: buy gift for jester"));
        assert_eq!(jester.kind, "task");
        assert!(jester
            .task
            .as_ref()
            .is_some_and(|t| t.assignees.is_empty()));
    };

    check(&kalandar::preview_capture_rules);

    if let Some(parser) = parser() {
        parser.warm_up().expect("warm_up should load all bundles");
        check(&|req| parser.preview_capture(req));

        let loc = parser.preview_capture(request(
            "remind me to buy milk at Trader Joe's tomorrow",
        ));
        assert_eq!(loc.kind, "reminder");
        assert_eq!(
            loc.reminder.as_ref().and_then(|r| r.location.as_deref()),
            Some("Trader Joe's")
        );
        assert_eq!(
            loc.reminder.as_ref().map(|r| r.title.as_str()),
            Some("Buy Milk")
        );
    }
}

#[test]
fn capture_parser_error_implements_display_and_std_error() {
    let error = kalandar::CaptureParserError::SessionLoadFailed;
    let as_std_error: &dyn std::error::Error = &error;
    let formatted = format!("{as_std_error}");
    assert!(formatted.contains(error.code()));
    assert!(formatted.contains(error.message()));
}

#[test]
fn skip_status_keeps_status_words_in_task_titles() {
    for (text, title) in [
        ("task: blocked: email the TA", "blocked email the TA"),
        (
            "task: call mom while waiting for the bus",
            "call mom while waiting for the bus",
        ),
    ] {
        let preview = kalandar::preview_capture_rules(CapturePreviewRequest {
            skip_status: true,
            ..preview_request(text, "UTC", None, None)
        });
        let task = preview.task.expect("the line is a task");
        assert_eq!((task.title.as_str(), task.status), (title, None));
    }
}
