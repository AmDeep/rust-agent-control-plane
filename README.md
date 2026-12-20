# Rust Agent Control Plane

A small, runnable reference runtime for tool-using agents. It focuses on the
parts that production teams need to control: bounded steps, explicit tool
allowlists, approval gates for writes, typed observations, and an auditable
execution trace.

The example planner is scripted so the demo and tests are deterministic. The
`Planner` trait is the integration point for a model-backed planner; no model
provider or credentials are required to run this repository.

## Use cases

- Agent runtimes that need a hard action budget.
- Human approval before tools mutate external state.
- Deterministic evaluation and replay of tool workflows.
- Unit testing policy behavior without network access.

## Run

```sh
cargo run --locked
cargo run --locked -- --approve-writes
cargo test --locked
```

Without `--approve-writes`, the demo pauses before its write tool. The flag
approves that one local demo action; it does not grant access to a real service.

## Design

```text
goal -> Planner -> policy check -> approval gate -> Tool
                    |                    |
                    +------ Trace <------+
```

- `Planner` emits one tool call or a final response per turn.
- `AgentPolicy` limits available tools, marks write tools for approval, and
  caps the number of turns.
- `Tool` implementations receive JSON values and return JSON values.
- `RunResult` records observations and trace events for test assertions or
  JSON serialization.

The runtime intentionally does not execute shell commands, fetch URLs, or
contact external services. Add narrowly scoped tools for a deployment and
keep their authorization checks outside model-generated arguments.

## Validation

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --locked
```

## Portfolio companions

- [Rust Stream Reliability](https://github.com/AmDeep/rust-stream-reliability)
- [Rattle Agent Policy Lab](https://github.com/AmDeep/rattle-agent-policy-lab)
- [Rattle Windowed Stream](https://github.com/AmDeep/rattle-windowed-stream)

