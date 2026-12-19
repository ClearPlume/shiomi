mod common;

mod chat_completions {
    use shiomi::flight::response::Delta;
    use shiomi::model::Claude;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::open_router::OpenRouter;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(ChatCompletions, OpenRouter, Claude::Haiku, Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(ChatCompletions, OpenRouter, Claude::Haiku, Reasoning::Max, "你是谁？");
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(ChatCompletions, OpenRouter, Claude::Haiku, Reasoning::None, "你是谁？");
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
