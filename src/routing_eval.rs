use crate::{error::LkeError, paths::DataPaths, storage};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Instant};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingFixture {
    schema_version: u8,
    scope_id: String,
    cases: Vec<RoutingCase>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoutingCase {
    id: String,
    task: String,
    #[serde(default)]
    stack: Option<String>,
    #[serde(default)]
    task_type: Option<String>,
    expected_skills: Vec<String>,
}

pub fn evaluate(
    paths: &DataPaths,
    fixture: &RoutingFixture,
) -> Result<Value, LkeError> {
    if fixture.schema_version != 1
        || fixture.scope_id.trim().is_empty()
        || fixture.scope_id.len() > 128
        || fixture.cases.is_empty()
        || fixture.cases.len() > 500
    {
        return Err(LkeError::Input(
            "routing fixture must use schema 1 and contain 1–500 cases with a valid scope".into(),
        ));
    }
    if fixture.scope_id != "personal"
        && !storage::project_list(paths)?
            .iter()
            .any(|project| project.scope == fixture.scope_id)
    {
        return Err(LkeError::NotFound(
            "routing evaluation scope must be Personal or a registered project".into(),
        ));
    }

    let mut known_skills = BTreeSet::new();
    let mut skill_offset = 0usize;
    loop {
        let page = storage::list_active_skills(paths, None, None, skill_offset, 50)?;
        let count = page.len();
        for skill in page {
            let key = skill
                .get("stable_key")
                .and_then(Value::as_str)
                .ok_or_else(|| LkeError::Integrity(
                    "active skill inventory is missing stable_key".into(),
                ))?;
            known_skills.insert(key.to_string());
            if known_skills.len() > 500 {
                return Err(LkeError::Quota(
                    "routing evaluation inventory is limited to 500 active skills".into(),
                ));
            }
        }
        if count < 50 {
            break;
        }
        skill_offset = skill_offset.saturating_add(count);
    }

    let mut case_ids = BTreeSet::new();
    let mut report_cases = Vec::with_capacity(fixture.cases.len());
    let mut precision_sum = 0.0;
    let mut precision_count = 0usize;
    let mut recall_sum = 0.0;
    let mut recall_count = 0usize;
    let mut exact_matches = 0usize;
    let mut expected_count = 0usize;
    let mut available_expected_count = 0usize;
    let mut response_sizes = Vec::with_capacity(fixture.cases.len());
    let mut route_latencies_us = Vec::with_capacity(fixture.cases.len());
    let mut usage = std::collections::BTreeMap::<String, usize>::new();

    for case in &fixture.cases {
        if case.id.trim().is_empty()
            || case.id.len() > 128
            || case.id.chars().any(char::is_control)
            || !case_ids.insert(case.id.clone())
            || case.task.trim().is_empty()
            || case.task.len() > 4000
            || case.stack.as_ref().is_some_and(|value| value.len() > 256)
            || case.task_type.as_ref().is_some_and(|value| {
                !["implement", "review", "debug", "design", "test", "plan"]
                    .contains(&value.as_str())
            })
            || case.expected_skills.len() > 20
        {
            return Err(LkeError::Input(
                "routing fixture contains an invalid or duplicate case".into(),
            ));
        }

        let mut expected = BTreeSet::new();
        for key in &case.expected_skills {
            if key.trim().is_empty() || key.len() > 128 || !expected.insert(key.clone()) {
                return Err(LkeError::Input(
                    "expected skill keys must be unique non-empty strings up to 128 bytes".into(),
                ));
            }
        }

        let route_started = Instant::now();
        let route = storage::route_skills(
            paths,
            &fixture.scope_id,
            &case.task,
            case.stack.as_deref(),
            case.task_type.as_deref(),
            4,
            4096,
        )?;
        let route_time_us = u64::try_from(route_started.elapsed().as_micros()).unwrap_or(u64::MAX);
        route_latencies_us.push(route_time_us);
        let selected = route
            .get("selected")
            .and_then(Value::as_array)
            .ok_or_else(|| LkeError::Integrity(
                "skill router response is missing selected skills".into(),
            ))?;
        let mut actual = BTreeSet::new();
        for entry in selected {
            let key = entry
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| LkeError::Integrity(
                    "skill router returned an entry without a key".into(),
                ))?;
            actual.insert(key.to_string());
            *usage.entry(key.to_string()).or_default() += 1;
        }

        let true_positive = actual.intersection(&expected).count();
        let false_positive = actual.difference(&expected).count();
        let false_negative = expected.difference(&actual).count();
        let precision = if actual.is_empty() {
            if expected.is_empty() { None } else { Some(0.0) }
        } else {
            Some(true_positive as f64 / actual.len() as f64)
        };
        let recall = if expected.is_empty() {
            None
        } else {
            Some(true_positive as f64 / expected.len() as f64)
        };
        let exact_match = actual == expected;
        if exact_match {
            exact_matches += 1;
        }
        if let Some(value) = precision {
            precision_sum += value;
            precision_count += 1;
        }
        if let Some(value) = recall {
            recall_sum += value;
            recall_count += 1;
        }

        let unavailable: Vec<String> = expected
            .iter()
            .filter(|key| !known_skills.contains(*key))
            .cloned()
            .collect();
        expected_count += expected.len();
        available_expected_count += expected.len().saturating_sub(unavailable.len());
        let response_bytes = serde_json::to_vec(&route)?.len();
        response_sizes.push(response_bytes);

        report_cases.push(json!({
            "id": case.id,
            "expected": expected,
            "selected": actual,
            "true_positive": true_positive,
            "false_positive": false_positive,
            "false_negative": false_negative,
            "precision_at_4": precision,
            "recall": recall,
            "exact_match": exact_match,
            "unavailable_expected_skills": unavailable,
            "response_bytes": response_bytes,
            "routing_time_us": route_time_us,
            "estimated_tokens": route.get("estimated_tokens"),
            "truncated": route.get("truncated"),
            "conflict_count": route.get("conflicts")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        }));
    }

    response_sizes.sort_unstable();
    let p95_index = response_sizes
        .len()
        .saturating_mul(95)
        .div_ceil(100)
        .saturating_sub(1);
    let average_response_bytes =
        response_sizes.iter().sum::<usize>() as f64 / response_sizes.len() as f64;
    route_latencies_us.sort_unstable();
    let latency_percentile_index = |percent: usize| {
        route_latencies_us
            .len()
            .saturating_mul(percent)
            .div_ceil(100)
            .saturating_sub(1)
    };
    let average_routing_time_us =
        route_latencies_us.iter().map(|value| u128::from(*value)).sum::<u128>() as f64
            / route_latencies_us.len() as f64;
    let mut usage_rows: Vec<_> = usage.into_iter().collect();
    usage_rows.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));

    Ok(json!({
        "schema_version": 1,
        "scope_id": fixture.scope_id,
        "routing_mode": "deterministic_keyword",
        "limits": {"max_skills": 4, "max_response_bytes": 4096},
        "case_count": fixture.cases.len(),
        "metrics": {
            "macro_precision_at_4": if precision_count == 0 { None } else { Some(precision_sum / precision_count as f64) },
            "precision_case_count": precision_count,
            "macro_recall": if recall_count == 0 { None } else { Some(recall_sum / recall_count as f64) },
            "recall_case_count": recall_count,
            "exact_match_rate": exact_matches as f64 / fixture.cases.len() as f64,
            "expected_skill_count": expected_count,
            "active_expected_skill_count": available_expected_count,
            "expected_label_availability": if expected_count == 0 { None } else { Some(available_expected_count as f64 / expected_count as f64) },
            "average_response_bytes": average_response_bytes,
            "p95_response_bytes": response_sizes[p95_index],
            "maximum_response_bytes": response_sizes.iter().max().copied().unwrap_or(0),
            "average_routing_time_us": average_routing_time_us,
            "p50_routing_time_us": route_latencies_us[latency_percentile_index(50)],
            "p95_routing_time_us": route_latencies_us[latency_percentile_index(95)],
            "maximum_routing_time_us": route_latencies_us.iter().max().copied().unwrap_or(0)
        },
        "skill_usage": usage_rows.into_iter().map(|(key,count)| json!({"key":key,"selected_cases":count})).collect::<Vec<_>>(),
        "cases": report_cases,
        "fixture_persisted": false,
        "evaluation_persisted": false,
        "notes": [
            "Macro recall excludes cases with no expected skill labels.",
            "Macro precision excludes cases with neither expected labels nor selected skills; a case with expected labels and no selection has precision zero.",
            "Unavailable expected skills count as retrieval misses and are also reported separately.",
            "Routing time measures the in-process routing call only; it excludes process startup, fixture loading, and client transport.",
            "This measures routing relevance and response size, not downstream task success or client compatibility."
        ]
    }))
}
