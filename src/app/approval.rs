use super::{Policy, Shiomi};
use crate::error::Error;
use crate::tool::{Grant, Outcome, ToolCall, Verdict};

pub enum Choice {
    Once,
    Always,
    Deny(Option<String>),
}

pub struct Review {
    pub call: ToolCall,
    pub failure: Option<Outcome>,
    pub choice: Option<Choice>,
}

pub struct Batch {
    pub(crate) app: Shiomi,
    pub items: Vec<Review>,
}

impl Batch {
    pub fn preview(&self, item: &Review) -> Option<Verdict> {
        if item.failure.is_some() {
            return None;
        }
        let name = &item.call.name;
        match &item.choice {
            Some(Choice::Deny(note)) => Some(Verdict::Deny(note.clone())),
            Some(Choice::Once | Choice::Always) => Some(Verdict::Allow(Grant::Asked)),
            None => {
                let allowed = self.app.policy(name) == Policy::Allow
                    || self
                        .items
                        .iter()
                        .any(|other| other.failure.is_none() && other.call.name == *name && matches!(other.choice, Some(Choice::Always)));
                allowed.then_some(Verdict::Allow(Grant::Policy))
            }
        }
    }

    /// Only prepared calls need verdicts, in their original order.
    pub fn submit(&self) -> Result<Option<Vec<Verdict>>, Error> {
        let ready = self.items.iter().filter(|i| i.failure.is_none());
        let Some(verdicts) = ready.clone().map(|i| self.preview(i)).collect::<Option<Vec<_>>>() else {
            return Ok(None);
        };
        self.app.save(
            ready
                .filter(|i| matches!(i.choice, Some(Choice::Always)))
                .map(|i| (i.call.name.as_str(), Policy::Allow)),
        )?;
        Ok(Some(verdicts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_is_reversible_and_failed_save_keeps_draft() {
        let path = std::env::temp_dir().join(format!("shiomi-draft-{}", std::process::id()));
        let app = Shiomi::open(path.clone(), vec![]).unwrap();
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
        let mut batch = Batch { app: app.clone(), items };
        batch.items[0].choice = Some(Choice::Deny(Some("no".into())));
        batch.items[1].choice = Some(Choice::Always);
        assert!(matches!(batch.preview(&batch.items[2]), Some(Verdict::Allow(Grant::Policy))));
        assert_eq!(app.policy("ping"), Policy::Ask);
        batch.items[1].choice = Some(Choice::Once);
        assert!(batch.submit().unwrap().is_none());
        batch.items[1].choice = Some(Choice::Always);
        std::fs::create_dir(&path).unwrap();
        assert!(batch.submit().is_err());
        assert_eq!(app.policy("ping"), Policy::Ask);
        batch.items[1].choice = Some(Choice::Once);
        batch.items[2].choice = Some(Choice::Once);
        assert!(batch.submit().unwrap().is_some());
        std::fs::remove_dir(&path).unwrap();
        batch.items[1].choice = Some(Choice::Always);
        batch.items[2].choice = None;
        assert!(matches!(&batch.submit().unwrap().unwrap()[..],
            [Verdict::Deny(Some(s)), Verdict::Allow(Grant::Asked), Verdict::Allow(Grant::Policy)] if s=="no"));
        assert_eq!(Shiomi::open(path.clone(), vec![]).unwrap().policy("ping"), Policy::Allow);
        std::fs::remove_file(path).unwrap();
    }
}
