mod common;

mod chat_completions {
    use shiomi::flight::response::Delta;
    use shiomi::model::MiMo;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::xiaomi::Xiaomi;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(ChatCompletions, Xiaomi, MiMo::Standard, Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(ChatCompletions, Xiaomi, MiMo::Standard, Reasoning::Max, "你是谁？");
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(ChatCompletions, Xiaomi, MiMo::Standard, Reasoning::None, "你是谁？");
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}

mod messages {
    use shiomi::flight::response::Delta;
    use shiomi::model::MiMo;
    use shiomi::protocol::messages::Messages;
    use shiomi::provider::xiaomi::Xiaomi;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(Messages, Xiaomi, MiMo::Standard, Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(Messages, Xiaomi, MiMo::Standard, Reasoning::Max, "你是谁？");
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(Messages, Xiaomi, MiMo::Standard, Reasoning::None, "你是谁？");
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
