mod common;

mod chat_completions {
    use shiomi::engine::Engine;
    use shiomi::flight::response::Delta;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::open_router::OpenRouter;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(
            |m| Engine::OpenRouterChat(ChatCompletions, m),
            OpenRouter,
            "anthropic/claude-haiku-4.5",
            Reasoning::Low,
            "你是谁？",
        );
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(
            |m| Engine::OpenRouterChat(ChatCompletions, m),
            OpenRouter,
            "anthropic/claude-haiku-4.5",
            Reasoning::Max,
            "你是谁？",
        );
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        let events = crate::common::ask(
            |m| Engine::OpenRouterChat(ChatCompletions, m),
            OpenRouter,
            "anthropic/claude-haiku-4.5",
            Reasoning::None,
            "你是谁？",
        );
        assert!(!events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
