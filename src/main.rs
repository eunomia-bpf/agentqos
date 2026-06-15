use std::env;
use std::fmt::Write as _;
use std::process;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
struct CheckInput {
    latency_ms: f64,
    latency_budget_ms: f64,
    error_rate: f64,
    max_error_rate: f64,
    input_tokens: u64,
    output_tokens: u64,
    token_budget: u64,
    tool_failures: u64,
    max_tool_failures: u64,
    json: bool,
    strict: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct CheckResult {
    passed: bool,
    score: f64,
    latency_passed: bool,
    error_rate_passed: bool,
    token_budget_passed: bool,
    tool_failures_passed: bool,
    total_tokens: u64,
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let code = match run(&args) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("agentqos: error: {message}");
            eprintln!("Run `agentqos --help` for usage.");
            2
        }
    };
    process::exit(code);
}

fn run(args: &[String]) -> Result<i32, String> {
    match args.get(1).map(String::as_str) {
        None | Some("-h") | Some("--help") | Some("help") => {
            print_help();
            Ok(0)
        }
        Some("-V") | Some("--version") | Some("version") => {
            println!("agentqos {VERSION}");
            Ok(0)
        }
        Some("check") => run_check(&args[2..]),
        Some(command) => Err(format!("unknown command `{command}`")),
    }
}

fn run_check(args: &[String]) -> Result<i32, String> {
    let input = parse_check_args(args)?;
    let result = evaluate(&input)?;

    if input.json {
        println!("{}", result.to_json());
    } else {
        print_text_result(&input, &result);
    }

    Ok(if input.strict && !result.passed { 1 } else { 0 })
}

fn parse_check_args(args: &[String]) -> Result<CheckInput, String> {
    let mut input = CheckInput {
        latency_ms: 0.0,
        latency_budget_ms: 1_000.0,
        error_rate: 0.0,
        max_error_rate: 0.05,
        input_tokens: 0,
        output_tokens: 0,
        token_budget: 8_192,
        tool_failures: 0,
        max_tool_failures: 0,
        json: false,
        strict: false,
    };

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--latency-ms" => {
                input.latency_ms = parse_f64_value(args, &mut i, "--latency-ms")?;
            }
            "--latency-budget-ms" => {
                input.latency_budget_ms = parse_f64_value(args, &mut i, "--latency-budget-ms")?;
            }
            "--error-rate" => {
                input.error_rate = parse_f64_value(args, &mut i, "--error-rate")?;
            }
            "--max-error-rate" => {
                input.max_error_rate = parse_f64_value(args, &mut i, "--max-error-rate")?;
            }
            "--input-tokens" => {
                input.input_tokens = parse_u64_value(args, &mut i, "--input-tokens")?;
            }
            "--output-tokens" => {
                input.output_tokens = parse_u64_value(args, &mut i, "--output-tokens")?;
            }
            "--token-budget" => {
                input.token_budget = parse_u64_value(args, &mut i, "--token-budget")?;
            }
            "--tool-failures" => {
                input.tool_failures = parse_u64_value(args, &mut i, "--tool-failures")?;
            }
            "--max-tool-failures" => {
                input.max_tool_failures = parse_u64_value(args, &mut i, "--max-tool-failures")?;
            }
            "--json" => {
                input.json = true;
            }
            "--strict" => {
                input.strict = true;
            }
            "-h" | "--help" => {
                print_check_help();
                process::exit(0);
            }
            other => return Err(format!("unknown check option `{other}`")),
        }
        i += 1;
    }

    Ok(input)
}

fn parse_f64_value(args: &[String], index: &mut usize, option: &str) -> Result<f64, String> {
    *index += 1;
    let value = args
        .get(*index)
        .ok_or_else(|| format!("missing value for {option}"))?;
    value
        .parse::<f64>()
        .map_err(|_| format!("invalid number for {option}: {value}"))
}

fn parse_u64_value(args: &[String], index: &mut usize, option: &str) -> Result<u64, String> {
    *index += 1;
    let value = args
        .get(*index)
        .ok_or_else(|| format!("missing value for {option}"))?;
    value
        .parse::<u64>()
        .map_err(|_| format!("invalid integer for {option}: {value}"))
}

fn evaluate(input: &CheckInput) -> Result<CheckResult, String> {
    if input.latency_ms < 0.0 {
        return Err("--latency-ms must be non-negative".to_string());
    }
    if input.latency_budget_ms <= 0.0 {
        return Err("--latency-budget-ms must be greater than zero".to_string());
    }
    if !(0.0..=1.0).contains(&input.error_rate) {
        return Err("--error-rate must be between 0 and 1".to_string());
    }
    if !(0.0..=1.0).contains(&input.max_error_rate) {
        return Err("--max-error-rate must be between 0 and 1".to_string());
    }
    if input.token_budget == 0 {
        return Err("--token-budget must be greater than zero".to_string());
    }

    let total_tokens = input.input_tokens.saturating_add(input.output_tokens);
    let latency_passed = input.latency_ms <= input.latency_budget_ms;
    let error_rate_passed = input.error_rate <= input.max_error_rate;
    let token_budget_passed = total_tokens <= input.token_budget;
    let tool_failures_passed = input.tool_failures <= input.max_tool_failures;

    let mut score = 100.0;
    score -= over_budget_penalty(input.latency_ms, input.latency_budget_ms, 40.0);
    score -= over_budget_penalty(input.error_rate, input.max_error_rate.max(0.000_001), 30.0);
    score -= over_budget_penalty(total_tokens as f64, input.token_budget as f64, 20.0);
    if !tool_failures_passed {
        let excess = input.tool_failures - input.max_tool_failures;
        score -= (excess as f64 * 10.0).min(30.0);
    }
    score = score.clamp(0.0, 100.0);

    Ok(CheckResult {
        passed: latency_passed && error_rate_passed && token_budget_passed && tool_failures_passed,
        score,
        latency_passed,
        error_rate_passed,
        token_budget_passed,
        tool_failures_passed,
        total_tokens,
    })
}

fn over_budget_penalty(actual: f64, budget: f64, max_penalty: f64) -> f64 {
    if actual <= budget {
        return 0.0;
    }
    let ratio = actual / budget;
    ((ratio - 1.0) * max_penalty).min(max_penalty)
}

fn print_text_result(input: &CheckInput, result: &CheckResult) {
    println!(
        "AgentQoS check: {}",
        if result.passed { "PASS" } else { "FAIL" }
    );
    println!("score: {:.1}/100", result.score);
    println!(
        "latency: {:.1}ms / {:.1}ms [{}]",
        input.latency_ms,
        input.latency_budget_ms,
        status(result.latency_passed)
    );
    println!(
        "error_rate: {:.4} / {:.4} [{}]",
        input.error_rate,
        input.max_error_rate,
        status(result.error_rate_passed)
    );
    println!(
        "tokens: {} / {} [{}]",
        result.total_tokens,
        input.token_budget,
        status(result.token_budget_passed)
    );
    println!(
        "tool_failures: {} / {} [{}]",
        input.tool_failures,
        input.max_tool_failures,
        status(result.tool_failures_passed)
    );
}

fn status(passed: bool) -> &'static str {
    if passed {
        "ok"
    } else {
        "violation"
    }
}

impl CheckResult {
    fn to_json(&self) -> String {
        let mut output = String::new();
        let _ = write!(
            output,
            "{{\"passed\":{},\"score\":{:.1},\"latency_passed\":{},\"error_rate_passed\":{},\"token_budget_passed\":{},\"tool_failures_passed\":{},\"total_tokens\":{}}}",
            self.passed,
            self.score,
            self.latency_passed,
            self.error_rate_passed,
            self.token_budget_passed,
            self.tool_failures_passed,
            self.total_tokens
        );
        output
    }
}

fn print_help() {
    println!(
        "AgentQoS {VERSION}
Official Eunomia CLI for AI-agent QoS checks.

USAGE:
  agentqos <COMMAND>

COMMANDS:
  check      Check latency, error-rate, token, and tool-call QoS gates
  help       Print help
  version    Print version

EXAMPLE:
  agentqos check --latency-ms 840 --latency-budget-ms 1000 \\
    --error-rate 0.01 --max-error-rate 0.05 \\
    --input-tokens 1200 --output-tokens 600 --token-budget 4096 \\
    --strict
"
    );
}

fn print_check_help() {
    println!(
        "USAGE:
  agentqos check [OPTIONS]

OPTIONS:
  --latency-ms <N>           Observed end-to-end latency in milliseconds [default: 0]
  --latency-budget-ms <N>    Maximum allowed latency in milliseconds [default: 1000]
  --error-rate <N>           Observed failure rate from 0 to 1 [default: 0]
  --max-error-rate <N>       Maximum allowed failure rate from 0 to 1 [default: 0.05]
  --input-tokens <N>         Input tokens used [default: 0]
  --output-tokens <N>        Output tokens used [default: 0]
  --token-budget <N>         Maximum total tokens allowed [default: 8192]
  --tool-failures <N>        Failed tool calls [default: 0]
  --max-tool-failures <N>    Maximum failed tool calls [default: 0]
  --json                     Print compact JSON
  --strict                   Exit 1 when any QoS gate fails
"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> CheckInput {
        CheckInput {
            latency_ms: 500.0,
            latency_budget_ms: 1_000.0,
            error_rate: 0.01,
            max_error_rate: 0.05,
            input_tokens: 100,
            output_tokens: 50,
            token_budget: 1_000,
            tool_failures: 0,
            max_tool_failures: 0,
            json: false,
            strict: false,
        }
    }

    #[test]
    fn passes_when_all_gates_are_within_budget() {
        let result = evaluate(&base_input()).unwrap();
        assert!(result.passed);
        assert_eq!(result.score, 100.0);
        assert_eq!(result.total_tokens, 150);
    }

    #[test]
    fn fails_when_latency_exceeds_budget() {
        let mut input = base_input();
        input.latency_ms = 1_500.0;
        let result = evaluate(&input).unwrap();
        assert!(!result.passed);
        assert!(!result.latency_passed);
        assert!(result.score < 100.0);
    }

    #[test]
    fn strict_check_returns_failure_exit_code() {
        let args = vec![
            "agentqos".to_string(),
            "check".to_string(),
            "--latency-ms".to_string(),
            "2000".to_string(),
            "--latency-budget-ms".to_string(),
            "1000".to_string(),
            "--strict".to_string(),
            "--json".to_string(),
        ];
        assert_eq!(run(&args).unwrap(), 1);
    }
}
