# AgentQoS

AgentQoS is the official Eunomia command-line tool for checking AI-agent
quality-of-service gates in local runs and CI.

It is intentionally small: it turns latency, error-rate, token, and tool-call
failure budgets into a pass/fail result and a 0-100 QoS score.

## Install

```bash
cargo install agentqos
```

## Usage

```bash
agentqos check \
  --latency-ms 840 \
  --latency-budget-ms 1000 \
  --error-rate 0.01 \
  --max-error-rate 0.05 \
  --input-tokens 1200 \
  --output-tokens 600 \
  --token-budget 4096 \
  --strict
```

Use `--json` for machine-readable output.

## Positioning

AgentQoS is a release-surface and supply-chain name for Eunomia's agent runtime
QoS, profiling, and enforcement work. It is not affiliated with unrelated
AgentPerf or agent benchmark projects.
