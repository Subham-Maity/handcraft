//! T0.8 quality evaluation binary (English, greedy + sampled, plan §19.2).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use handcraft_core::catalog::Catalog;
use handcraft_core::fastpath::{SpellbookWordLookup, TextLanguage, language_gate};
use handcraft_core::inference::{SamplingConfig, WorkerClient, WorkerEvent};
use handcraft_core::prompt::{
    FIX_VARIANT_INSTRUCTION, PostprocessOutcome, PromptAction, assemble_prefix, assemble_request,
    introduces_new_script, levenshtein_chars, postprocess_output,
};
use handcraft_core::text::UserText;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

const EVAL_SEED_BASE: u32 = 20_261_215;

#[derive(Deserialize)]
struct EvalFile {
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
}

struct CliArgs {
    model_path: PathBuf,
    format_id: String,
    cases_path: PathBuf,
    out_path: PathBuf,
    worker_exe: PathBuf,
    include_heldout: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = std::env::args().skip(1);
    let mut model_path = None;
    let mut format_id = None;
    let mut cases_path = PathBuf::from("fixtures/eval_cases.json");
    let mut out_path = None;
    let mut worker_exe = default_worker_path();
    let mut include_heldout = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model_path = Some(PathBuf::from(args.next().ok_or("missing --model")?)),
            "--format" => format_id = Some(args.next().ok_or("missing --format")?),
            "--cases" => cases_path = PathBuf::from(args.next().ok_or("missing --cases")?),
            "--out" => out_path = Some(PathBuf::from(args.next().ok_or("missing --out")?)),
            "--worker" => worker_exe = PathBuf::from(args.next().ok_or("missing --worker")?),
            "--include-heldout" => include_heldout = true,
            "--help" | "-h" => {
                return Err("Usage: hc-eval --model <gguf> --format <id> --cases <eval_cases.json> --out <md> [--include-heldout] [--worker <exe>]".to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(CliArgs {
        model_path: model_path.ok_or("missing --model")?,
        format_id: format_id.ok_or("missing --format")?,
        cases_path,
        out_path: out_path.ok_or("missing --out")?,
        worker_exe,
        include_heldout,
    })
}

fn default_worker_path() -> PathBuf {
    let release = PathBuf::from("target/release/handcraft-worker.exe");
    if release.exists() {
        release
    } else {
        PathBuf::from("target/debug/handcraft-worker.exe")
    }
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    if let Err(err) = run(&cli) {
        eprintln!("hc-eval failed: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(cli: &CliArgs) -> Result<(), String> {
    let catalog = Catalog::from_json_str(include_str!("../../../../catalog/models.json"))
        .map_err(|e| format!("catalog load: {e}"))?;
    let fmt = catalog
        .prompt_format(&cli.format_id)
        .ok_or_else(|| format!("unknown format '{}'", cli.format_id))?;

    let raw_cases = fs::read_to_string(&cli.cases_path).map_err(|e| format!("read cases: {e}"))?;
    let eval: EvalFile =
        serde_json::from_str(&raw_cases).map_err(|e| format!("parse cases: {e}"))?;
    let words = SpellbookWordLookup::load()?;

    let mut worker = WorkerClient::spawn(&cli.worker_exe).map_err(|e| e.to_string())?;
    worker
        .load(&cli.model_path, 1024, 4, 4, true, Path::new("."))
        .map_err(|e| e.to_string())?;

    for action in [
        PromptAction::Fix,
        PromptAction::Rewrite,
        PromptAction::ImprovePrompt,
    ] {
        let segs = assemble_prefix(fmt, action);
        worker
            .prefix(action.as_str(), action.as_str(), segs)
            .map_err(|e| e.to_string())?;
    }

    let mut report = String::new();
    let _ = writeln!(
        report,
        "# T0.8 Quality Evaluation: `{}` (`{}`)\n",
        cli.model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model"),
        cli.format_id
    );

    let mut req_id: u64 = 1;
    let mut greedy_total = 0usize;
    let mut greedy_pass = 0usize;
    let mut held_greedy_total = 0usize;
    let mut held_greedy_pass = 0usize;
    let mut sampled_total = 0usize;
    let mut sampled_pass = 0usize;
    let mut script_failures = 0usize;
    let mut n_pipeline_changes = 0usize;
    let mut n_model_alone_changes = 0usize;
    let mut expect_unchanged_changes = 0usize;
    let mut j_total = 0usize;
    let mut j_pass = 0usize;

    let mut rows = String::new();
    let _ = writeln!(
        rows,
        "| Case | Split | Kind | Input | Output | Checks (1..8) | Pass | Rating (1-5) |\n|---|---|---|---|---|---|---|---|"
    );

    for case in &eval.cases {
        let action = parse_action(&case.action)?;
        let lang = language_gate(&UserText::new(&case.input), &words);

        if case.group == "N" {
            // Pipeline must return unchanged with 0 generate calls.
            let pipeline_out = if lang == TextLanguage::NotEnglish && action == PromptAction::Fix {
                case.input.clone()
            } else {
                // Unexpected English classification: run model so failure is visible.
                let segs = assemble_request(fmt, action, &case.input, case.instruction.as_deref());
                let max_tok = compute_max_tokens(action, &case.input);
                let evs = worker
                    .generate(
                        next_id(&mut req_id),
                        action.as_str(),
                        segs,
                        0,
                        1,
                        max_tok,
                        fmt.stop.clone(),
                        SamplingConfig {
                            greedy_first: true,
                            seed_base: EVAL_SEED_BASE,
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
                extract_text(&evs, 0)
            };
            if pipeline_out.trim() != case.input.trim() {
                n_pipeline_changes += 1;
            }

            // Informational: run raw Fix prompt once on N cases.
            let raw_segs = assemble_request(fmt, PromptAction::Fix, &case.input, None);
            let raw_evs = worker
                .generate(
                    next_id(&mut req_id),
                    "fix",
                    raw_segs,
                    0,
                    1,
                    compute_max_tokens(PromptAction::Fix, &case.input),
                    fmt.stop.clone(),
                    SamplingConfig {
                        greedy_first: true,
                        seed_base: EVAL_SEED_BASE,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
            let raw_out = extract_text(&raw_evs, 0);
            if raw_out.trim() != case.input.trim() {
                n_model_alone_changes += 1;
            }

            if cli.include_heldout || case.split != "heldout" {
                let _ = writeln!(
                    rows,
                    "| {} | {} | gate-only | {} | {} | N/A | {} | |",
                    case.id,
                    case.split,
                    md_escape(&case.input),
                    md_escape(&pipeline_out),
                    if pipeline_out.trim() == case.input.trim() {
                        "✓"
                    } else {
                        "✗"
                    }
                );
            }
            continue;
        }

        // Non-N case:
        let max_tok = compute_max_tokens(action, &case.input);
        let (greedy_raw, sampled_raws) = if action == PromptAction::Fix {
            let segs_a = assemble_request(fmt, PromptAction::Fix, &case.input, None);
            let ev_a = worker
                .generate(
                    next_id(&mut req_id),
                    "fix",
                    segs_a,
                    0,
                    1,
                    max_tok,
                    fmt.stop.clone(),
                    SamplingConfig {
                        greedy_first: true,
                        seed_base: EVAL_SEED_BASE,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;

            let segs_b = assemble_request(
                fmt,
                PromptAction::Rewrite,
                &case.input,
                Some(FIX_VARIANT_INSTRUCTION),
            );
            let ev_b = worker
                .generate(
                    next_id(&mut req_id),
                    "rewrite",
                    segs_b,
                    1,
                    2,
                    max_tok,
                    fmt.stop.clone(),
                    SamplingConfig {
                        greedy_first: false,
                        seed_base: EVAL_SEED_BASE,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;

            (
                extract_text(&ev_a, 0),
                vec![(1u8, extract_text(&ev_b, 1)), (2u8, extract_text(&ev_b, 2))],
            )
        } else {
            let segs = assemble_request(fmt, action, &case.input, case.instruction.as_deref());
            let evs = worker
                .generate(
                    next_id(&mut req_id),
                    action.as_str(),
                    segs,
                    0,
                    3,
                    max_tok,
                    fmt.stop.clone(),
                    SamplingConfig {
                        greedy_first: true,
                        seed_base: EVAL_SEED_BASE,
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;

            (
                extract_text(&evs, 0),
                vec![(1u8, extract_text(&evs, 1)), (2u8, extract_text(&evs, 2))],
            )
        };

        // Evaluate greedy output:
        let g_eval = evaluate_output(case, action, false, &greedy_raw, &fmt.stop);
        greedy_total += 1;
        if g_eval.passed {
            greedy_pass += 1;
        }
        if case.split == "heldout" {
            held_greedy_total += 1;
            if g_eval.passed {
                held_greedy_pass += 1;
            }
        }
        if !g_eval.script_ok {
            script_failures += 1;
        }
        if case.expect_unchanged && g_eval.cleaned.trim() != case.input.trim() {
            expect_unchanged_changes += 1;
        }
        if case.group == "J" {
            j_total += 1;
            if g_eval.passed {
                j_pass += 1;
            }
        }

        if cli.include_heldout || case.split != "heldout" {
            let _ = writeln!(
                rows,
                "| {} | {} | greedy | {} | {} | {} | {} | |",
                case.id,
                case.split,
                md_escape(&case.input),
                md_escape(&g_eval.cleaned),
                g_eval.checks_str,
                if g_eval.passed { "✓" } else { "✗" }
            );
        }

        // Evaluate sampled outputs:
        for (idx, s_raw) in sampled_raws {
            let is_fix_var = action == PromptAction::Fix;
            let s_eval = evaluate_output(case, action, is_fix_var, &s_raw, &fmt.stop);
            sampled_total += 1;
            if s_eval.passed {
                sampled_pass += 1;
            }
            if !s_eval.script_ok {
                script_failures += 1;
            }

            if cli.include_heldout || case.split != "heldout" {
                let _ = writeln!(
                    rows,
                    "| {} | {} | sampled-{} | {} | {} | {} | {} | |",
                    case.id,
                    case.split,
                    idx,
                    md_escape(&case.input),
                    md_escape(&s_eval.cleaned),
                    s_eval.checks_str,
                    if s_eval.passed { "✓" } else { "✗" }
                );
            }
        }
    }

    let _ = worker.shutdown();

    let greedy_pct = pct(greedy_pass, greedy_total);
    let held_pct = pct(held_greedy_pass, held_greedy_total);
    let sampled_pct = pct(sampled_pass, sampled_total);

    let _ = writeln!(report, "## Automated Summary\n");
    let _ = writeln!(
        report,
        "- Greedy pass: **{greedy_pass}/{greedy_total} ({greedy_pct:.1}%)** (rule: ≥ 90%)"
    );
    let _ = writeln!(
        report,
        "- Held-out greedy pass: **{held_greedy_pass}/{held_greedy_total} ({held_pct:.1}%)** (rule: ≥ 85%)"
    );
    let _ = writeln!(
        report,
        "- Sampled pass: **{sampled_pass}/{sampled_total} ({sampled_pct:.1}%)** (rule: ≥ 85%)"
    );
    let _ = writeln!(report, "- Script failures: **{script_failures}** (rule: 0)");
    let _ = writeln!(
        report,
        "- `N` pipeline changes: **{n_pipeline_changes}** (rule: 0; raw model alone changed {n_model_alone_changes})"
    );
    let _ = writeln!(
        report,
        "- `expect_unchanged` greedy changes: **{expect_unchanged_changes}** (rule: 0)"
    );
    let _ = writeln!(
        report,
        "- `J` greedy pass: **{j_pass}/{j_total}** (rule: all)\n"
    );
    report.push_str(&rows);

    if let Some(parent) = cli.out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }
    fs::write(&cli.out_path, &report)
        .map_err(|e| format!("write {}: {e}", cli.out_path.display()))?;

    println!(
        "Eval complete -> {} | greedy={greedy_pct:.1}% heldout={held_pct:.1}% sampled={sampled_pct:.1}% script_fail={script_failures} N_chg={n_pipeline_changes} U_chg={expect_unchanged_changes} J={j_pass}/{j_total}",
        cli.out_path.display()
    );
    Ok(())
}

struct EvalResult {
    cleaned: String,
    checks_str: String,
    passed: bool,
    script_ok: bool,
}

fn evaluate_output(
    case: &EvalCase,
    action: PromptAction,
    is_fix_variant: bool,
    raw: &str,
    stops: &[String],
) -> EvalResult {
    let eff_inst = if is_fix_variant {
        Some(FIX_VARIANT_INSTRUCTION)
    } else {
        case.instruction.as_deref()
    };

    let (check8_ok, cleaned) =
        match postprocess_output(action, is_fix_variant, &case.input, eff_inst, raw, stops) {
            PostprocessOutcome::Accepted(c) => (true, c),
            PostprocessOutcome::Rejected(reason) => {
                (false, format!("[REJECTED:{reason}] {}", raw.trim()))
            }
        };

    let in_nfc: String = case.input.nfc().collect();
    let out_nfc: String = cleaned.nfc().collect();
    let in_lower = in_nfc.to_lowercase();
    let out_lower = out_nfc.to_lowercase();

    // 1. must_keep
    let keep_list = if is_fix_variant {
        case.variant_must_keep.as_deref().unwrap_or(&[])
    } else {
        &case.must_keep
    };
    let c1 = keep_list
        .iter()
        .all(|t| out_lower.contains(&t.nfc().collect::<String>().to_lowercase()));

    // 2. must_not_add
    let c2 = case.must_not_add.iter().all(|t| {
        let tl = t.nfc().collect::<String>().to_lowercase();
        in_lower.contains(&tl) || !out_lower.contains(&tl)
    });

    // 3. must_remove (not applied to R/P sampled)
    let c3 =
        if (case.group == "R" || case.group == "P") && is_sampled_non_fix(action, is_fix_variant) {
            true
        } else {
            case.must_remove.iter().all(|t| {
                let tl = t.nfc().collect::<String>().to_lowercase();
                !contains_whole_phrase(&out_lower, &tl)
            })
        };

    // 4. expect_unchanged (greedy only)
    let c4 = if !is_fix_variant && case.expect_unchanged {
        out_nfc.trim() == in_nfc.trim()
    } else {
        true
    };

    // 5. script
    let c5 = if case.script == "same_as_input" {
        out_nfc.trim() == in_nfc.trim()
    } else {
        latin_share(&out_nfc) >= 0.98
            && (instruction_allows_script(eff_inst) || !introduces_new_script(&in_nfc, &out_nfc))
    };

    // 6. edit_ratio_max
    let max_edit = if is_fix_variant {
        case.variant_edit_ratio_max
    } else {
        case.edit_ratio_max
    };
    let c6 = match max_edit {
        None => true,
        Some(limit) => {
            let max_len = in_nfc.chars().count().max(out_nfc.chars().count()).max(1);
            (levenshtein_chars(&in_nfc, &out_nfc) as f64 / max_len as f64) <= limit
        }
    };

    // 7. length_ratio
    let len_ratio = out_nfc.chars().count() as f64 / in_nfc.chars().count().max(1) as f64;
    let c7 = if is_fix_variant {
        (0.5..=1.8).contains(&len_ratio)
    } else {
        (case.length_ratio[0]..=case.length_ratio[1]).contains(&len_ratio)
    };

    let c8 = check8_ok;
    let passed = c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8;
    let checks_str = [c1, c2, c3, c4, c5, c6, c7, c8]
        .iter()
        .map(|&b| if b { '✓' } else { '✗' })
        .collect();

    EvalResult {
        cleaned,
        checks_str,
        passed,
        script_ok: c5,
    }
}

fn is_sampled_non_fix(action: PromptAction, is_fix_variant: bool) -> bool {
    !is_fix_variant && action != PromptAction::Fix
}

fn contains_whole_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !haystack[..abs]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let after_idx = abs + needle.len();
        let after_ok = after_idx >= haystack.len()
            || !haystack[after_idx..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
        if before_ok && after_ok {
            return true;
        }
        start = abs + needle.len();
    }
    false
}

fn latin_share(text: &str) -> f64 {
    use unicode_script::{Script, UnicodeScript};
    let mut total = 0usize;
    let mut latin = 0usize;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            total += 1;
            if ch.script() == Script::Latin {
                latin += 1;
            }
        }
    }
    if total == 0 {
        1.0
    } else {
        latin as f64 / total as f64
    }
}

fn instruction_allows_script(inst: Option<&str>) -> bool {
    let Some(i) = inst else {
        return false;
    };
    let l = i.to_ascii_lowercase();
    l.contains("translate")
        || l.contains("script")
        || handcraft_core::prompt::postprocess::LANGUAGE_NAMES
            .iter()
            .any(|name| l.contains(name))
}

fn compute_max_tokens(action: PromptAction, input: &str) -> u32 {
    let est_tokens = input.chars().count().div_ceil(3) as u32;
    match action {
        PromptAction::Fix | PromptAction::Rewrite => {
            ((est_tokens * 3).div_ceil(2) + 16).clamp(32, 256)
        }
        PromptAction::ImprovePrompt => (est_tokens * 3 + 48).clamp(64, 256),
    }
}

fn parse_action(s: &str) -> Result<PromptAction, String> {
    match s {
        "fix" => Ok(PromptAction::Fix),
        "rewrite" => Ok(PromptAction::Rewrite),
        "improve_prompt" => Ok(PromptAction::ImprovePrompt),
        other => Err(format!("unknown action '{other}'")),
    }
}

fn extract_text(events: &[WorkerEvent], target_idx: u8) -> String {
    events
        .iter()
        .find_map(|ev| match ev {
            WorkerEvent::Done { index, text, .. } if *index == target_idx => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn next_id(counter: &mut u64) -> u64 {
    let id = *counter;
    *counter += 1;
    id
}

fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', "<br>")
}

fn pct(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        (num as f64 / den as f64) * 100.0
    }
}
