mod chat_completions {
    use shiomi::model::Grok;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::Provider;
    use shiomi::provider::x_ai::xAI;
    use shiomi::request::Reasoning;
    use shiomi::response::Delta;
    use shiomi::role::Role::User;

    #[test]
    #[ignore]
    fn basic() {
        shiomi::load_env().unwrap();
        let stream = xAI
            .call::<ChatCompletions, _>(Grok::Standard, Reasoning::Low, vec![User.says("你是谁？")])
            .unwrap();
        let answered = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Text(_)));
        assert!(answered);
    }

    #[test]
    #[ignore]
    fn reasoning() {
        shiomi::load_env().unwrap();
        let stream = xAI
            .call::<ChatCompletions, _>(Grok::Standard, Reasoning::Max, vec![User.says("你是谁？")])
            .unwrap();
        let reasoned = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Reasoning(_)));
        assert!(reasoned);
    }
}
