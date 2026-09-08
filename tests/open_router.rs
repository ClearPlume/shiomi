mod chat_completions {
    use shiomi::model::Claude;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::Provider;
    use shiomi::provider::open_router::OpenRouter;
    use shiomi::request::Reasoning;
    use shiomi::response::Delta;
    use shiomi::role::Role::User;

    #[test]
    #[ignore]
    fn basic() {
        shiomi::load_env().unwrap();
        let stream = OpenRouter
            .call::<ChatCompletions, _>(Claude::Haiku, Reasoning::Low, vec![User.says("你是谁？")])
            .unwrap();
        let answered = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Text(_)));
        assert!(answered);
    }

    #[test]
    #[ignore]
    fn reasoning() {
        shiomi::load_env().unwrap();
        let stream = OpenRouter
            .call::<ChatCompletions, _>(Claude::Haiku, Reasoning::Max, vec![User.says("你是谁？")])
            .unwrap();
        let reasoned = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Reasoning(_)));
        assert!(reasoned);
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        shiomi::load_env().unwrap();
        let stream = OpenRouter
            .call::<ChatCompletions, _>(Claude::Haiku, Reasoning::None, vec![User.says("你是谁？")])
            .unwrap();
        let silent = stream.filter_map(Result::ok).all(|delta| !matches!(delta, Delta::Reasoning(_)));
        assert!(silent);
    }
}
