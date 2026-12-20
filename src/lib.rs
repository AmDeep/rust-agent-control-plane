use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum PlanStep {
    Call { tool: String, input: Value },
    Finish { message: String },
}

pub trait Planner {
    fn next_step(&mut self, goal: &str, observations: &[Observation]) -> PlanStep;
}

pub trait Tool {
    fn name(&self) -> &'static str;

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(&mut self, input: &Value) -> Result<Value, String>;
}

pub trait ApprovalPolicy {
    fn approve(&mut self, tool: &str, input: &Value) -> bool;
}

#[derive(Clone, Debug)]
pub struct AgentPolicy {
    pub allowed_tools: BTreeSet<String>,
    pub approval_required: BTreeSet<String>,
    pub max_steps: usize,
}

impl AgentPolicy {
    pub fn new(
        allowed_tools: impl IntoIterator<Item = &'static str>,
        approval_required: impl IntoIterator<Item = &'static str>,
        max_steps: usize,
    ) -> Self {
        Self {
            allowed_tools: allowed_tools.into_iter().map(str::to_string).collect(),
            approval_required: approval_required.into_iter().map(str::to_string).collect(),
            max_steps,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Completed,
    ApprovalRequired,
    Denied,
    ToolFailed,
    StepLimitReached,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Observation {
    pub tool: String,
    pub output: Option<Value>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TraceEvent {
    pub step: usize,
    pub kind: String,
    pub tool: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunResult {
    pub status: RunStatus,
    pub response: Option<String>,
    pub observations: Vec<Observation>,
    pub trace: Vec<TraceEvent>,
}

impl RunResult {
    fn new(status: RunStatus, observations: Vec<Observation>, trace: Vec<TraceEvent>) -> Self {
        Self {
            status,
            response: None,
            observations,
            trace,
        }
    }
}

pub struct Agent {
    policy: AgentPolicy,
}

impl Agent {
    pub fn new(policy: AgentPolicy) -> Self {
        Self { policy }
    }

    pub fn run(
        &self,
        goal: &str,
        planner: &mut dyn Planner,
        tools: &mut BTreeMap<String, Box<dyn Tool>>,
        approvals: &mut dyn ApprovalPolicy,
    ) -> RunResult {
        let mut observations = Vec::new();
        let mut trace = Vec::new();

        for step in 0..self.policy.max_steps {
            match planner.next_step(goal, &observations) {
                PlanStep::Finish { message } => {
                    trace.push(TraceEvent {
                        step,
                        kind: "finished".into(),
                        tool: None,
                        detail: Some(message.clone()),
                    });
                    let mut result = RunResult::new(RunStatus::Completed, observations, trace);
                    result.response = Some(message);
                    return result;
                }
                PlanStep::Call { tool, input } => {
                    if !self.policy.allowed_tools.contains(&tool) {
                        trace.push(TraceEvent {
                            step,
                            kind: "denied".into(),
                            tool: Some(tool.clone()),
                            detail: Some("tool is not in the allowlist".into()),
                        });
                        return RunResult::new(RunStatus::Denied, observations, trace);
                    }

                    let Some(implementation) = tools.get_mut(&tool) else {
                        trace.push(TraceEvent {
                            step,
                            kind: "failed".into(),
                            tool: Some(tool.clone()),
                            detail: Some("tool is allowed but has no implementation".into()),
                        });
                        return RunResult::new(RunStatus::ToolFailed, observations, trace);
                    };

                    if implementation.name() != tool {
                        trace.push(TraceEvent {
                            step,
                            kind: "failed".into(),
                            tool: Some(tool.clone()),
                            detail: Some("tool registry key does not match implementation".into()),
                        });
                        return RunResult::new(RunStatus::ToolFailed, observations, trace);
                    }

                    let approval_required = implementation.requires_approval()
                        || self.policy.approval_required.contains(&tool);
                    if approval_required && !approvals.approve(&tool, &input) {
                        trace.push(TraceEvent {
                            step,
                            kind: "approval_required".into(),
                            tool: Some(tool.clone()),
                            detail: Some("tool was not invoked".into()),
                        });
                        return RunResult::new(RunStatus::ApprovalRequired, observations, trace);
                    }

                    match implementation.execute(&input) {
                        Ok(output) => {
                            trace.push(TraceEvent {
                                step,
                                kind: "tool_succeeded".into(),
                                tool: Some(tool.clone()),
                                detail: None,
                            });
                            observations.push(Observation {
                                tool,
                                output: Some(output),
                                error: None,
                            });
                        }
                        Err(error) => {
                            trace.push(TraceEvent {
                                step,
                                kind: "tool_failed".into(),
                                tool: Some(tool.clone()),
                                detail: Some(error.clone()),
                            });
                            observations.push(Observation {
                                tool,
                                output: None,
                                error: Some(error),
                            });
                            return RunResult::new(RunStatus::ToolFailed, observations, trace);
                        }
                    }
                }
            }
        }

        trace.push(TraceEvent {
            step: self.policy.max_steps,
            kind: "step_limit_reached".into(),
            tool: None,
            detail: Some("planner did not finish within the configured budget".into()),
        });
        RunResult::new(RunStatus::StepLimitReached, observations, trace)
    }
}

pub struct ScriptedPlanner {
    steps: VecDeque<PlanStep>,
}

impl ScriptedPlanner {
    pub fn new(steps: impl IntoIterator<Item = PlanStep>) -> Self {
        Self {
            steps: steps.into_iter().collect(),
        }
    }
}

impl Planner for ScriptedPlanner {
    fn next_step(&mut self, _goal: &str, _observations: &[Observation]) -> PlanStep {
        self.steps.pop_front().unwrap_or_else(|| PlanStep::Finish {
            message: "No planned action remained.".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct CounterTool {
        name: &'static str,
        mutating: bool,
        calls: usize,
    }

    impl Tool for CounterTool {
        fn name(&self) -> &'static str {
            self.name
        }

        fn requires_approval(&self) -> bool {
            self.mutating
        }

        fn execute(&mut self, input: &Value) -> Result<Value, String> {
            self.calls += 1;
            Ok(json!({"accepted": true, "input": input}))
        }
    }

    struct FixedApproval(bool);

    impl ApprovalPolicy for FixedApproval {
        fn approve(&mut self, _tool: &str, _input: &Value) -> bool {
            self.0
        }
    }

    fn tool_map(tool: CounterTool) -> BTreeMap<String, Box<dyn Tool>> {
        BTreeMap::from([(tool.name().to_string(), Box::new(tool) as Box<dyn Tool>)])
    }

    #[test]
    fn mutating_tool_waits_for_approval() {
        let tool = CounterTool {
            name: "write_note",
            mutating: true,
            calls: 0,
        };
        let mut tools = tool_map(tool);
        let mut planner = ScriptedPlanner::new([PlanStep::Call {
            tool: "write_note".into(),
            input: json!({"text": "draft"}),
        }]);
        let mut approval = FixedApproval(false);
        let agent = Agent::new(AgentPolicy::new(["write_note"], [], 3));

        let result = agent.run("record a note", &mut planner, &mut tools, &mut approval);

        assert_eq!(result.status, RunStatus::ApprovalRequired);
        assert_eq!(result.trace[0].kind, "approval_required");
        assert_eq!(result.observations.len(), 0);
    }

    #[test]
    fn allowlist_is_checked_before_tool_execution() {
        let mut tools = tool_map(CounterTool {
            name: "read_ticket",
            mutating: false,
            calls: 0,
        });
        let mut planner = ScriptedPlanner::new([PlanStep::Call {
            tool: "delete_everything".into(),
            input: json!({}),
        }]);
        let mut approval = FixedApproval(true);
        let agent = Agent::new(AgentPolicy::new(["read_ticket"], [], 3));

        let result = agent.run("inspect ticket", &mut planner, &mut tools, &mut approval);

        assert_eq!(result.status, RunStatus::Denied);
        assert_eq!(result.trace[0].kind, "denied");
        assert_eq!(tools["read_ticket"].as_ref().name(), "read_ticket");
    }

    #[test]
    fn approved_tool_call_is_recorded_and_followed_by_a_response() {
        let mut tools = tool_map(CounterTool {
            name: "write_note",
            mutating: true,
            calls: 0,
        });
        let mut planner = ScriptedPlanner::new([
            PlanStep::Call {
                tool: "write_note".into(),
                input: json!({"text": "approved"}),
            },
            PlanStep::Finish {
                message: "The note was recorded.".into(),
            },
        ]);
        let mut approval = FixedApproval(true);
        let agent = Agent::new(AgentPolicy::new(["write_note"], [], 3));

        let result = agent.run("record a note", &mut planner, &mut tools, &mut approval);

        assert_eq!(result.status, RunStatus::Completed);
        assert_eq!(result.response.as_deref(), Some("The note was recorded."));
        assert_eq!(result.observations.len(), 1);
        assert_eq!(result.trace[0].kind, "tool_succeeded");
        assert_eq!(result.trace[1].kind, "finished");
    }

    #[test]
    fn planner_cannot_exceed_the_step_budget() {
        let mut tools = tool_map(CounterTool {
            name: "read_ticket",
            mutating: false,
            calls: 0,
        });
        let mut planner = ScriptedPlanner::new([
            PlanStep::Call {
                tool: "read_ticket".into(),
                input: json!({}),
            },
            PlanStep::Call {
                tool: "read_ticket".into(),
                input: json!({}),
            },
        ]);
        let mut approval = FixedApproval(true);
        let agent = Agent::new(AgentPolicy::new(["read_ticket"], [], 1));

        let result = agent.run("inspect", &mut planner, &mut tools, &mut approval);

        assert_eq!(result.status, RunStatus::StepLimitReached);
        assert_eq!(result.observations.len(), 1);
    }

    #[test]
    fn tool_registry_must_match_the_implementation_name() {
        let mut tools = BTreeMap::from([(
            "read_ticket".to_string(),
            Box::new(CounterTool {
                name: "different_tool",
                mutating: false,
                calls: 0,
            }) as Box<dyn Tool>,
        )]);
        let mut planner = ScriptedPlanner::new([PlanStep::Call {
            tool: "read_ticket".into(),
            input: json!({}),
        }]);
        let mut approval = FixedApproval(true);
        let agent = Agent::new(AgentPolicy::new(["read_ticket"], [], 3));

        let result = agent.run("inspect", &mut planner, &mut tools, &mut approval);

        assert_eq!(result.status, RunStatus::ToolFailed);
        assert_eq!(
            result.trace[0].detail.as_deref(),
            Some("tool registry key does not match implementation")
        );
    }
}
