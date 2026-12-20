use std::collections::BTreeMap;

use rust_agent_control_plane::{
    Agent, AgentPolicy, ApprovalPolicy, PlanStep, ScriptedPlanner, Tool,
};
use serde_json::{Value, json};

struct IncidentLookup;

impl Tool for IncidentLookup {
    fn name(&self) -> &'static str {
        "lookup_incident"
    }

    fn execute(&mut self, input: &Value) -> Result<Value, String> {
        let id = input
            .get("incident_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "incident_id must be a string".to_string())?;
        Ok(json!({
            "incident_id": id,
            "service": "payments",
            "severity": "high",
            "status": "investigating"
        }))
    }
}

struct PostInternalUpdate {
    posted: Vec<String>,
}

impl Tool for PostInternalUpdate {
    fn name(&self) -> &'static str {
        "post_internal_update"
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(&mut self, input: &Value) -> Result<Value, String> {
        let text = input
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| "text must be a string".to_string())?;
        self.posted.push(text.to_string());
        Ok(json!({"posted": true, "text": text}))
    }
}

struct DemoApproval(bool);

impl ApprovalPolicy for DemoApproval {
    fn approve(&mut self, _tool: &str, _input: &Value) -> bool {
        self.0
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let approve_writes = std::env::args().any(|arg| arg == "--approve-writes");
    let mut planner = ScriptedPlanner::new([
        PlanStep::Call {
            tool: "lookup_incident".into(),
            input: json!({"incident_id": "INC-42"}),
        },
        PlanStep::Call {
            tool: "post_internal_update".into(),
            input: json!({"text": "Investigating elevated payment latency."}),
        },
        PlanStep::Finish {
            message: "Incident reviewed.".into(),
        },
    ]);
    let mut tools: BTreeMap<String, Box<dyn Tool>> = BTreeMap::new();
    tools.insert("lookup_incident".into(), Box::new(IncidentLookup));
    tools.insert(
        "post_internal_update".into(),
        Box::new(PostInternalUpdate { posted: Vec::new() }),
    );
    let mut approval = DemoApproval(approve_writes);
    let agent = Agent::new(AgentPolicy::new(
        ["lookup_incident", "post_internal_update"],
        ["post_internal_update"],
        5,
    ));

    let result = agent.run(
        "Review INC-42 and prepare an internal update.",
        &mut planner,
        &mut tools,
        &mut approval,
    );
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
