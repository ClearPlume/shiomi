use super::{Policy, Shiomi};
use crate::tool::{Grant, Outcome, ToolCall, Verdict};
use std::collections::BTreeMap;

pub enum Choice {
    Once,
    Deny(Option<String>),
}

pub struct Review {
    pub call: ToolCall,
    pub failure: Option<Outcome>,
    pub choice: Option<Choice>,
}

pub struct Batch {
    pub(crate) app: Shiomi,
    pub overrides: BTreeMap<String, Policy>,
    pub items: Vec<Review>,
}

impl Batch {
    pub fn new(app: Shiomi, items: Vec<Review>) -> Self {
        Self {
            app,
            items,
            overrides: BTreeMap::new(),
        }
    }

    pub fn policy(&self, name: &str) -> Policy {
        self.overrides.get(name).copied().unwrap_or_else(|| self.app.settings(name).policy)
    }

    pub fn pending(&self, item: &Review) -> bool {
        item.failure.is_none() && self.preview(item).is_none()
    }

    pub fn preview(&self, item: &Review) -> Option<Verdict> {
        if item.failure.is_some() {
            return None;
        }
        let name = &item.call.name;
        match &item.choice {
            Some(Choice::Deny(note)) => Some(Verdict::Deny(note.clone())),
            Some(Choice::Once) => Some(Verdict::Allow(Grant::Asked)),
            None => (self.policy(name) == Policy::Allow).then_some(Verdict::Allow(Grant::Policy)),
        }
    }

    /// Only prepared calls need verdicts, in their original order.
    pub fn verdicts(&self) -> Option<Vec<Verdict>> {
        self.items.iter().filter(|i| i.failure.is_none()).map(|i| self.preview(i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_choices_survive_policy_changes() {
        let path = std::env::temp_dir().join(format!("shiomi-draft-{}", std::process::id()));
        let app = Shiomi::open("Test".into(), path.clone(), vec![]).unwrap();
        let items = (0..3)
            .map(|n| Review {
                call: ToolCall {
                    identity: n.to_string(),
                    id: None,
                    name: "ping".into(),
                    description: None,
                    arguments: "{}".into(),
                },
                failure: None,
                choice: None,
            })
            .collect();
        let mut batch = Batch::new(app.clone(), items);
        batch.items[0].choice = Some(Choice::Deny(Some("no".into())));
        batch.items[1].choice = Some(Choice::Once);
        assert!(batch.verdicts().is_none());
        batch.overrides.insert("ping".into(), Policy::Allow);
        assert!(matches!(&batch.verdicts().unwrap()[..],
            [Verdict::Deny(Some(s)), Verdict::Allow(Grant::Asked), Verdict::Allow(Grant::Policy)] if s=="no"));
        batch.overrides.clear();
        assert!(batch.verdicts().is_none());
        assert!(!path.exists());
    }
}
