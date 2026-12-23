mod common;

mod chat_completions {
    use shiomi::engine::Engine;
    use shiomi::flight::response::Delta;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::deepseek::DS;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(
            |m| Engine::DeepSeekChat(ChatCompletions, m),
            DS,
            "deepseek-flash",
            Reasoning::Low,
            "你是谁？",
        );
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(
            |m| Engine::DeepSeekChat(ChatCompletions, m),
            DS,
            "deepseek-flash",
            Reasoning::Max,
            "你是谁？",
        );
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(
            |m| Engine::DeepSeekChat(ChatCompletions, m),
            DS,
            "deepseek-flash",
            Reasoning::None,
            "你是谁？",
        );
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}

mod messages {
    use shiomi::engine::Engine;
    use shiomi::flight::response::Delta;
    use shiomi::protocol::messages::Messages;
    use shiomi::provider::deepseek::DS;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(
            |m| Engine::DeepSeekMessages(Messages, m),
            DS,
            "deepseek-flash",
            Reasoning::Low,
            "你是谁？",
        );
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(
            |m| Engine::DeepSeekMessages(Messages, m),
            DS,
            "deepseek-flash",
            Reasoning::Max,
            "你是谁？",
        );
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(
            |m| Engine::DeepSeekMessages(Messages, m),
            DS,
            "deepseek-flash",
            Reasoning::None,
            "你是谁？",
        );
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
