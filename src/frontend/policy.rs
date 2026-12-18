use shiomi::tool::{Grant, ToolCall, Verdict};
use std::collections::HashMap;

pub enum Policy {
    Ask,
    Allow,
}

pub enum Choice {
    Once,
    Always,
    Deny(Option<String>),
}

#[derive(Default)]
pub struct Policies(HashMap<String, Policy>);

impl Policies {
    pub fn screen(&self, call: &ToolCall) -> Option<Verdict> {
        matches!(self.0.get(&call.name), Some(Policy::Allow)).then_some(Verdict::Allow(Grant::Policy))
    }

    pub fn decide(&mut self, call: &ToolCall, choice: Choice) -> Verdict {
        match choice {
            Choice::Once => Verdict::Allow(Grant::Asked),
            Choice::Always => {
                self.0.insert(call.name.clone(), Policy::Allow);
                Verdict::Allow(Grant::Asked)
            }
            Choice::Deny(reason) => Verdict::Deny(reason),
        }
    }

    pub fn revoke(&mut self, name: &str) {
        self.0.remove(name);
    }
}
