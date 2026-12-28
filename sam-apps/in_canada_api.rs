use crate::supa::{ensure_session, rest, url_encode, SessionCache};
use exact_app::{Error, State};
use exact_types::{
    CalDay, CalMonth, CalMonthRow, CalWeek, InCanadaData, MilestoneRow, SaveReply, StopRow,
};
use sam_logic::date::{
    end_of_month, first_of_month, format_date, format_local_datetime, format_long_date, format_utc_iso,
    parse_date, today,
};
use sam_logic::in_canada::{
    build_stops, compute_progress, count_days_in_canada, find_milestone_dates, last_recorded_day,
    normalize_missing_lines, parse_travel_days, project_eligibility, start_date, MILESTONES, TARGET_DAYS,
};
use chrono::Months;
use serde_json::{json, Value};

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn build_calendar(
    as_of: chrono::NaiveDate,
    real_today: chrono::NaiveDate,
    travel: &sam_logic::in_canada::TravelDays,
    pr_date: Option<chrono::NaiveDate>,
) -> Vec<CalMonthRow> {
    let last_rec = last_recorded_day(travel);
    let mut end_month_date = as_of.max(real_today);
    if let Some(lr) = last_rec {
        if lr > end_month_date {
            end_month_date = lr;
        }
    }
    let start_m = first_of_month(start_date());
    let end_m = first_of_month(end_month_date);
    let mut months = Vec::new();
    let mut cur = start_m;
    while cur <= end_m {
        let total_days = end_of_month(cur).day() as usize;
        let lead = cur.weekday().num_days_from_sunday() as usize;
        let mut cells: Vec<CalDay> = Vec::with_capacity(42);
        for i in 0..lead {
            cells.push(CalDay { id: format!("{}-pad{i}", format_date(cur)), label: String::new(), kind: "blank".into(), is_pr: false });
        }
        for day in 1..=total_days as u32 {
            let Some(d) = cur.with_day(day) else { continue };
            let kind = if d < start_date() {
                "before".to_string()
            } else if d > as_of {
                if travel.away.contains(&d) {
                    "planned-away".to_string()
                } else if travel.travel.contains(&d) {
                    "planned-travel".to_string()
                } else {
                    "future".to_string()
                }
            } else if travel.away.contains(&d) {
                "away".to_string()
            } else if travel.travel.contains(&d) {
                "travel".to_string()
            } else {
                "in".to_string()
            };
            let is_pr = pr_date.is_some_and(|pr| pr == d);
            cells.push(CalDay { id: format!("{}", format_date(d)), label: day.to_string(), kind, is_pr });
        }
        while cells.len() % 7 != 0 {
            let n = cells.len();
            cells.push(CalDay { id: format!("{}-tail{n}", format_date(cur)), label: String::new(), kind: "blank".into(), is_pr: false });
        }
        let weeks: Vec<CalWeek> = cells
            .chunks(7)
            .enumerate()
            .map(|(wi, chunk)| CalWeek {
                id: format!("{}-w{wi}", format_date(cur)),
                days: chunk.to_vec(),
            })
            .collect();
        months.push(CalMonth {
            id: format!("{}", format_date(cur)),
            label: cur.format("%b %Y").to_string(),
            weeks,
        });
        cur = cur.checked_add_months(Months::new(1)).unwrap_or(cur + chrono::Duration::days(28));
    }
    months
        .chunks(4)
        .enumerate()
        .map(|(ri, chunk)| CalMonthRow {
            id: format!("mrow{ri}"),
            months: chunk.to_vec(),
        })
        .collect()
}

use chrono::Datelike;

fn compute_view_at(
    as_of: chrono::NaiveDate,
    real_today: chrono::NaiveDate,
    missing_text: &str,
    pr_date_str: &str,
    exists: bool,
    updated_text: String,
) -> InCanadaData {
    let travel = parse_travel_days(missing_text);
    let pr_date = parse_date(pr_date_str.trim());
    let progress = compute_progress(as_of, pr_date, &travel.away);
    let counts = count_days_in_canada(as_of, &travel.away);
    let milestone_dates = find_milestone_dates(as_of, pr_date, &travel.away);
    let milestones = MILESTONES
        .iter()
        .map(|m| {
            let d = milestone_dates.get(m.key).copied().flatten();
            MilestoneRow {
                row_key: m.key.to_string(),
                label: m.label.to_string(),
                threshold_text: format!("{} days", m.threshold),
                date_text: d.map(format_date).unwrap_or_else(|| "—".into()),
                reached: d.is_some_and(|day| day <= as_of),
            }
        })
        .collect();
    let stops = build_stops(as_of, pr_date, &travel.away)
        .into_iter()
        .map(|s| StopRow {
            row_key: s.key,
            label: s.label,
            date_text: s.date.map(format_date).unwrap_or_else(|| "—".into()),
        })
        .collect();
    let mut lines: Vec<String> = missing_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    lines.sort_by(|a, b| b.cmp(a));
    lines.truncate(30);
    let elig = project_eligibility(as_of, pr_date, &travel.away);
    let is_elig_now = elig.is_some_and(|d| d <= as_of);
    let month_rows = build_calendar(as_of, real_today, &travel, pr_date);
    InCanadaData {
        exists,
        missing_text: missing_text.to_string(),
        pr_date: pr_date.map(format_date).unwrap_or_else(|| pr_date_str.trim().to_string()),
        updated_text,
        percent: progress.percent,
        total_credit: progress.total as f64,
        target_days: TARGET_DAYS as f64,
        remaining_days: progress.remaining as f64,
        pre_pr_days: progress.pre_pr_days as f64,
        pre_pr_credit: progress.pre_pr_credit as f64,
        pr_days: progress.pr_days as f64,
        days_in_canada: counts.days_in_canada as f64,
        missing_count: counts.missing_days_count as f64,
        planned_away: counts.planned_away_count as f64,
        window_start_text: format_date(sam_logic::in_canada::window_start(as_of)),
        today_text: format_long_date(as_of),
        eligibility_text: elig
            .map(format_long_date)
            .unwrap_or_else(|| "Beyond projection horizon".into()),
        last_recorded_text: last_recorded_day(&travel)
            .map(format_long_date)
            .unwrap_or_else(|| "None recorded".into()),
        milestones,
        stops,
        recent_lines: lines,
        as_of_text: format_date(as_of),
        is_time_travel: as_of != real_today,
        is_eligible_now: is_elig_now,
        status_date_text: if is_elig_now { "Eligible now".into() } else { elig.map(format_date).unwrap_or_else(|| "—".into()) },
        start_long_text: format_long_date(start_date()),
        hero_subtitle: format!(
            "{} of {} days credited · {} to go",
            thousands(progress.total),
            thousands(TARGET_DAYS),
            thousands(progress.remaining)
        ),
        month_rows,
        has_calendar: true,
    }
}

pub fn preview_in_canada(missing_text: String, pr_date: String) -> InCanadaData {
    let now = today();
    compute_view_at(now, now, &missing_text, &pr_date, true, String::new())
}

pub fn in_canada_at(as_of: &str, missing_text: String, pr_date: String) -> InCanadaData {
    let real_today = today();
    let as_of_date = if as_of.trim().is_empty() || as_of.trim() == "today" {
        real_today
    } else {
        parse_date(as_of).unwrap_or(real_today)
    };
    compute_view_at(as_of_date, real_today, &missing_text, &pr_date, true, String::new())
}

pub async fn load_in_canada(cache: &State<SessionCache>) -> Result<InCanadaData, Error> {
    let sess = ensure_session(cache, false).await?;
    let path = format!(
        "/rest/v1/in_canada?select=user_id,missing_days,pr_date,updated_at&user_id=eq.{}&limit=1",
        url_encode(&sess.user_id)
    );
    let val = rest(cache, "GET", &path, None, None).await?;
    let row = val.as_array().and_then(|a| a.first());
    let missing_text = row
        .and_then(|r| r.get("missing_days"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pr_date = row
        .and_then(|r| r.get("pr_date"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let updated = row
        .and_then(|r| r.get("updated_at"))
        .and_then(Value::as_str)
        .map(format_local_datetime)
        .unwrap_or_default();
    let now = today();
    Ok(compute_view_at(now, now, &missing_text, &pr_date, row.is_some(), updated))
}

pub async fn save_in_canada(
    cache: &State<SessionCache>,
    missing_text: String,
    pr_date: String,
) -> Result<SaveReply, Error> {
    let sess = ensure_session(cache, false).await?;
    let pr_trim = pr_date.trim();
    if !pr_trim.is_empty() && parse_date(pr_trim).is_none() {
        return Ok(SaveReply { ok: false, message: "PR date must be YYYY-MM-DD or blank.".into() });
    }
    for line in missing_text.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if l.len() < 10 || parse_date(&l[..10]).is_none() {
            return Ok(SaveReply { ok: false, message: format!("Invalid date line: {l}") });
        }
    }
    let normalized = normalize_missing_lines(&missing_text);
    let pr_json = if pr_trim.is_empty() { Value::Null } else { json!(pr_trim) };
    let body = json!([{
        "user_id": sess.user_id,
        "missing_days": normalized,
        "pr_date": pr_json,
        "updated_at": format_utc_iso(chrono::Utc::now()),
    }]);
    rest(
        cache,
        "POST",
        "/rest/v1/in_canada?on_conflict=user_id",
        Some(&body),
        Some("resolution=merge-duplicates,return=minimal"),
    )
    .await?;
    Ok(SaveReply { ok: true, message: "Travel log saved".into() })
}
