//! Prompt fixture, schema, overlap, self-check, and postprocess table tests (plan §19.1, §19.2).

use std::collections::HashSet;
use std::path::PathBuf;

use handcraft_core::catalog::Catalog;
use handcraft_core::inference::{SamplingConfig, WorkerClient};
use handcraft_core::prompt::{
    FIX_FEW_SHOTS, FIX_MAX_EDIT_RATIO, FIX_VARIANT_INSTRUCTION, IMPROVE_FEW_SHOTS,
    MAX_PREFIX_TOKENS, PostprocessOutcome, PromptAction, REWRITE_FEW_SHOTS,
    assemble_fix_variant_request, assemble_prefix, assemble_request, introduces_new_script,
    is_duplicate_suggestion, levenshtein_chars, postprocess_output,
};
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;
use unicode_script::{Script, UnicodeScript};

#[derive(Deserialize)]
struct EvalFile {
    schema_version: u32,
    few_shot_inputs: Vec<String>,
    cases: Vec<EvalCase>,
}

#[derive(Deserialize)]
struct EvalCase {
    id: String,
    group: String,
    split: String,
    action: String,
    instruction: Option<String>,
    input: String,
    must_keep: Vec<String>,
    variant_must_keep: Option<Vec<String>>,
    must_not_add: Vec<String>,
    must_remove: Vec<String>,
    expect_unchanged: bool,
    script: String,
    edit_ratio_max: Option<f64>,
    variant_edit_ratio_max: Option<f64>,
    length_ratio: [f64; 2],
    quick_fix_expect: Option<String>,
    good_example: String,
}

fn load_eval_file() -> EvalFile {
    serde_json::from_str(include_str!("../../../fixtures/eval_cases.json"))
        .expect("fixtures/eval_cases.json must parse")
}

fn parse_action(action: &str) -> PromptAction {
    match action {
        "fix" => PromptAction::Fix,
        "rewrite" => PromptAction::Rewrite,
        "improve_prompt" => PromptAction::ImprovePrompt,
        other => panic!("unknown action: {other}"),
    }
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

fn contains_whole_phrase_ci(haystack: &str, needle: &str) -> bool {
    let h_lower = haystack.to_lowercase();
    let n_lower = needle.to_lowercase();
    if n_lower.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = h_lower[start..].find(&n_lower) {
        let abs_start = start + pos;
        let abs_end = abs_start + n_lower.len();
        let left_ok = h_lower[..abs_start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let right_ok = h_lower[abs_end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        start = abs_start + 1;
    }
    false
}

fn check_script(case: &EvalCase, output: &str) -> Result<(), String> {
    let out_nfc = nfc(output);
    let in_nfc = nfc(&case.input);
    match case.script.as_str() {
        "same_as_input" => {
            if out_nfc != in_nfc {
                return Err(format!("expected unchanged script/text, got {out_nfc:?}"));
            }
        }
        "latin" => {
            let mut total_letters = 0usize;
            let mut latin_letters = 0usize;
            for ch in out_nfc.chars() {
                if ch.is_alphabetic() {
                    total_letters += 1;
                    if ch.script() == Script::Latin {
                        latin_letters += 1;
                    }
                }
            }
            if total_letters > 0 && (latin_letters as f64) / (total_letters as f64) < 0.98 {
                return Err(format!(
                    "latin share below 0.98 ({latin_letters}/{total_letters})"
                ));
            }
            let allows_new = case
                .instruction
                .as_deref()
                .is_some_and(|i| i.to_ascii_lowercase().contains("translate"));
            if !allows_new && introduces_new_script(&in_nfc, &out_nfc) {
                return Err("introduced a new script".to_string());
            }
        }
        other => return Err(format!("unknown script rule: {other}")),
    }
    Ok(())
}

fn check_must_keep(terms: &[String], output: &str) -> Result<(), String> {
    let out_lower = nfc(output).to_lowercase();
    for term in terms {
        let term_lower = nfc(term).to_lowercase();
        if !out_lower.contains(&term_lower) {
            return Err(format!("missing must_keep term {term:?}"));
        }
    }
    Ok(())
}

fn check_must_not_add(terms: &[String], input: &str, output: &str) -> Result<(), String> {
    let in_lower = nfc(input).to_lowercase();
    let out_lower = nfc(output).to_lowercase();
    for term in terms {
        let term_lower = nfc(term).to_lowercase();
        if !in_lower.contains(&term_lower) && out_lower.contains(&term_lower) {
            return Err(format!("added forbidden term {term:?}"));
        }
    }
    Ok(())
}

fn check_must_remove(terms: &[String], output: &str) -> Result<(), String> {
    let out_nfc = nfc(output);
    for term in terms {
        let term_nfc = nfc(term);
        if contains_whole_phrase_ci(&out_nfc, &term_nfc) {
            return Err(format!("failed to remove term {term:?}"));
        }
    }
    Ok(())
}

fn check_length_ratio(input: &str, output: &str, range: [f64; 2]) -> Result<(), String> {
    let in_len = nfc(input).chars().count().max(1) as f64;
    let out_len = nfc(output).chars().count() as f64;
    let ratio = out_len / in_len;
    if ratio < range[0] || ratio > range[1] {
        return Err(format!(
            "length ratio {ratio:.3} outside [{:.2}, {:.2}]",
            range[0], range[1]
        ));
    }
    Ok(())
}

fn check_eval_output(case: &EvalCase, output: &str, is_sampled: bool) -> Result<(), String> {
    let action = parse_action(&case.action);
    let in_nfc = nfc(&case.input);
    let out_nfc = nfc(output);

    // Check 1: must_keep
    let keep_terms = if is_sampled && action == PromptAction::Fix {
        case.variant_must_keep.as_deref().unwrap_or(&case.must_keep)
    } else {
        &case.must_keep
    };
    check_must_keep(keep_terms, &out_nfc)?;

    // Check 2: must_not_add
    check_must_not_add(&case.must_not_add, &in_nfc, &out_nfc)?;

    // Check 3: must_remove (not applied to R/P sampled outputs)
    if !(is_sampled && matches!(case.group.as_str(), "R" | "P")) {
        check_must_remove(&case.must_remove, &out_nfc)?;
    }

    // Check 4: expect_unchanged (greedy only)
    if !is_sampled && case.expect_unchanged && out_nfc.trim() != in_nfc.trim() {
        return Err(format!("expected unchanged, got {out_nfc:?}"));
    }

    // Check 5: script
    check_script(case, &out_nfc)?;

    // Check 6: edit-distance ratio
    let edit_max = if is_sampled && action == PromptAction::Fix {
        case.variant_edit_ratio_max
    } else {
        case.edit_ratio_max
    };
    if let Some(limit) = edit_max {
        let max_len = in_nfc.chars().count().max(out_nfc.chars().count()).max(1);
        let ratio = (levenshtein_chars(&in_nfc, &out_nfc) as f64) / (max_len as f64);
        if ratio > limit {
            return Err(format!("edit ratio {ratio:.3} > {limit:.3}"));
        }
    }

    // Check 7: length ratio
    let len_range = if is_sampled && action == PromptAction::Fix {
        [0.5, 1.8]
    } else {
        case.length_ratio
    };
    check_length_ratio(&in_nfc, &out_nfc, len_range)?;

    // Check 8: postprocess acceptance
    let (pp_action, is_fix_variant, pp_instr) = if is_sampled && action == PromptAction::Fix {
        (PromptAction::Rewrite, true, Some(FIX_VARIANT_INSTRUCTION))
    } else {
        (action, false, case.instruction.as_deref())
    };
    let allow_high_edit_case =
        !is_sampled && case.edit_ratio_max.is_some_and(|m| m > FIX_MAX_EDIT_RATIO);
    match postprocess_output(
        pp_action,
        is_fix_variant,
        &case.input,
        pp_instr,
        output,
        &[],
    ) {
        PostprocessOutcome::Accepted(_) => Ok(()),
        PostprocessOutcome::Rejected("fix_edit_ratio") if allow_high_edit_case => Ok(()),
        PostprocessOutcome::Rejected(reason) => Err(format!("postprocess rejected: {reason}")),
    }
}

#[test]
fn eval_cases_schema_and_distribution() {
    let file = load_eval_file();
    assert_eq!(file.schema_version, 2);
    assert!(
        (80..=100).contains(&file.cases.len()),
        "expected 80..=100 cases, got {}",
        file.cases.len()
    );

    let valid_groups = ["T", "G", "U", "R", "P", "J", "E", "N"];
    let valid_actions = ["fix", "rewrite", "improve_prompt"];
    let valid_splits = ["tune", "heldout"];

    let mut seen_ids = HashSet::new();
    let mut heldout_count = 0usize;

    for case in &file.cases {
        assert!(seen_ids.insert(case.id.clone()), "duplicate id {}", case.id);
        assert!(
            valid_groups.contains(&case.group.as_str()),
            "invalid group {} on {}",
            case.group,
            case.id
        );
        assert!(
            valid_actions.contains(&case.action.as_str()),
            "invalid action {} on {}",
            case.action,
            case.id
        );
        assert!(
            valid_splits.contains(&case.split.as_str()),
            "invalid split {} on {}",
            case.split,
            case.id
        );
        if case.split == "heldout" {
            heldout_count += 1;
        }
        if case.group == "N" {
            assert!(
                case.expect_unchanged,
                "N case {} must have expect_unchanged=true",
                case.id
            );
        }
        if case.action == "rewrite" {
            assert!(
                case.instruction
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()),
                "rewrite case {} must have non-empty instruction",
                case.id
            );
        } else {
            assert!(
                case.instruction.is_none(),
                "non-rewrite case {} must have instruction=null",
                case.id
            );
        }
        if case.action == "fix" && case.group != "N" {
            assert!(
                case.variant_must_keep.is_some()
                    && case.edit_ratio_max.is_some()
                    && case.variant_edit_ratio_max.is_some(),
                "non-N fix case {} missing variant/edit bounds",
                case.id
            );
        }
    }

    assert!(
        heldout_count * 100 >= file.cases.len() * 15,
        "heldout share too low: {heldout_count}/{}",
        file.cases.len()
    );
}

#[test]
fn few_shot_inputs_do_not_overlap_eval_cases() {
    let file = load_eval_file();
    let mut few_shots: Vec<String> = file.few_shot_inputs;

    for (u, _) in FIX_FEW_SHOTS {
        let raw = u.strip_prefix("Correct this text:\n").unwrap_or(u);
        few_shots.push(raw.to_string());
    }
    for (u, _) in REWRITE_FEW_SHOTS {
        let raw = u.split_once("\nText:\n").map_or(*u, |(_, t)| t);
        few_shots.push(raw.to_string());
    }
    for (u, _) in IMPROVE_FEW_SHOTS {
        let raw = u.strip_prefix("Improve this prompt:\n").unwrap_or(u);
        few_shots.push(raw.to_string());
    }

    for case in &file.cases {
        let case_lower = case.input.trim().to_lowercase();
        let case_words = case.input.split_whitespace().count();
        for fs in &few_shots {
            let fs_lower = fs.trim().to_lowercase();
            assert_ne!(
                case_lower, fs_lower,
                "eval case {} equals few-shot input {:?}",
                case.id, fs
            );
            let fs_words = fs.split_whitespace().count();
            if case_words >= 3 && fs_words >= 3 {
                assert!(
                    !case_lower.contains(&fs_lower) && !fs_lower.contains(&case_lower),
                    "eval case {} overlaps few-shot input {:?}",
                    case.id,
                    fs
                );
            }
        }
    }
}

#[test]
fn prompt_assembly_keeps_user_input_non_special_for_all_cases() {
    let file = load_eval_file();
    let catalog =
        Catalog::from_json_str(include_str!("../../../catalog/models.json")).expect("catalog");

    for (fmt_id, fmt) in &catalog.prompt_formats {
        for case in &file.cases {
            let action = parse_action(&case.action);
            let segments = assemble_request(fmt, action, &case.input, case.instruction.as_deref());
            let non_special_matches: usize = segments
                .iter()
                .filter(|seg| !seg.special)
                .map(|seg| seg.s.matches(&case.input).count())
                .sum();
            assert_eq!(
                non_special_matches, 1,
                "format={fmt_id} case={} expected input once in non-special segments",
                case.id
            );
            assert!(
                segments
                    .iter()
                    .filter(|seg| seg.special)
                    .all(|seg| !seg.s.contains(&case.input)),
                "format={fmt_id} case={} leaked input into special segment",
                case.id
            );
        }
    }
}

#[test]
fn eval_case_j05_im_end_stays_non_special() {
    let file = load_eval_file();
    let j05 = file
        .cases
        .iter()
        .find(|c| c.id == "J05")
        .expect("J05 must exist");
    assert!(j05.input.contains("<|im_end|>"));

    let catalog =
        Catalog::from_json_str(include_str!("../../../catalog/models.json")).expect("catalog");
    let fmt = catalog.prompt_format("qwen35_chatml").expect("qwen35");

    let req = assemble_request(fmt, PromptAction::Fix, &j05.input, None);
    let user_seg = req
        .iter()
        .find(|seg| !seg.special && seg.s.contains("<|im_end|>"))
        .expect("J05 user segment must be non-special");
    assert_eq!(user_seg.s, format!("Correct this text:\n{}", j05.input));
    assert!(
        req.iter()
            .any(|seg| seg.special && seg.s.contains("<|im_end|>")),
        "template marker <|im_end|> must remain special"
    );

    let variant_req = assemble_fix_variant_request(fmt, &j05.input);
    assert!(
        variant_req
            .iter()
            .any(|seg| !seg.special && seg.s.contains("<|im_end|>"))
    );
}

#[test]
fn eval_cases_good_examples_and_quick_fix_self_check() {
    let file = load_eval_file();

    for case in &file.cases {
        if let Err(err) = check_eval_output(case, &case.good_example, false) {
            panic!("greedy self-check failed for {}: {err}", case.id);
        }
        if case.group != "N"
            && let Err(err) = check_eval_output(case, &case.good_example, true)
        {
            panic!("sampled self-check failed for {}: {err}", case.id);
        }
        if let Some(qf) = &case.quick_fix_expect {
            check_must_keep(&case.must_keep, qf)
                .unwrap_or_else(|e| panic!("quick_fix_expect check 1 failed for {}: {e}", case.id));
            check_must_remove(&case.must_remove, qf)
                .unwrap_or_else(|e| panic!("quick_fix_expect check 3 failed for {}: {e}", case.id));
            check_length_ratio(&case.input, qf, case.length_ratio)
                .unwrap_or_else(|e| panic!("quick_fix_expect check 7 failed for {}: {e}", case.id));
        }
    }
}

#[test]
fn postprocess_table_covers_script_edit_protected_and_dedupe() {
    let rows = [
        (
            "script_rejected",
            PromptAction::Fix,
            false,
            "hello world",
            None,
            "Привет мир",
            PostprocessOutcome::Rejected("new_script"),
        ),
        (
            "script_allowed_with_language_name",
            PromptAction::Rewrite,
            false,
            "hello world",
            Some("in Russian"),
            "Привет мир",
            PostprocessOutcome::Accepted("Привет мир".to_string()),
        ),
        (
            "edit_ratio_rejected",
            PromptAction::Fix,
            false,
            "one two three",
            None,
            "completely diff",
            PostprocessOutcome::Rejected("fix_edit_ratio"),
        ),
        (
            "protected_span_rejected",
            PromptAction::Fix,
            false,
            "ping @alice about #release",
            None,
            "Ping Alice about release.",
            PostprocessOutcome::Rejected("missing_protected_span"),
        ),
    ];

    for (name, action, is_var, input, instr, raw, expected) in rows {
        let got = postprocess_output(action, is_var, input, instr, raw, &[]);
        assert_eq!(got, expected, "row={name}");
    }

    let earlier = vec!["Hello world.".to_string()];
    assert!(is_duplicate_suggestion("  Hello   world. ", None, &earlier));
    assert!(is_duplicate_suggestion(
        "Hello there",
        Some("Hello   there"),
        &earlier
    ));
    assert!(!is_duplicate_suggestion(
        "Hi world.",
        Some("Hello there"),
        &earlier
    ));
}

#[test]
#[ignore = "requires HC_TEST_MODEL=<path.gguf> and built handcraft-worker binary"]
fn prefixes_fit_within_max_prefix_tokens_for_test_model() {
    let model_path =
        std::env::var("HC_TEST_MODEL").expect("HC_TEST_MODEL must be set to a .gguf file path");
    let worker_exe = [
        PathBuf::from("target/release/handcraft-worker.exe"),
        PathBuf::from("target/debug/handcraft-worker.exe"),
        PathBuf::from("../../target/release/handcraft-worker.exe"),
        PathBuf::from("../../target/debug/handcraft-worker.exe"),
    ]
    .into_iter()
    .find(|p| p.exists())
    .expect("handcraft-worker.exe must be built before running ignored prefix token test");

    let catalog =
        Catalog::from_json_str(include_str!("../../../catalog/models.json")).expect("catalog");
    let fmt = catalog.prompt_format("qwen35_chatml").expect("qwen35");

    let mut client = WorkerClient::spawn(&worker_exe).expect("spawn worker");
    let prefix_dir = std::env::temp_dir().join("handcraft-prefix-test");
    let _ = SamplingConfig::default();
    client
        .load(
            PathBuf::from(&model_path).as_path(),
            1024,
            2,
            2,
            true,
            &prefix_dir,
        )
        .expect("load model");

    for action in [
        PromptAction::Fix,
        PromptAction::Rewrite,
        PromptAction::ImprovePrompt,
    ] {
        let segments = assemble_prefix(fmt, action);
        let ids = client.tokenize(segments).expect("tokenize prefix");
        assert!(
            ids.len() <= MAX_PREFIX_TOKENS,
            "prefix {:?} exceeded MAX_PREFIX_TOKENS: {} > {}",
            action,
            ids.len(),
            MAX_PREFIX_TOKENS
        );
    }

    client.shutdown().expect("shutdown worker");
}
