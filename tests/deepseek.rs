mod chat_completions {
    use shiomi::model::DeepSeek;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::Provider;
    use shiomi::provider::deepseek::DS;
    use shiomi::request::Reasoning;
    use shiomi::role::Role::User;

    #[test]
    #[ignore]
    fn basic() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<ChatCompletions, _>(DeepSeek::Flash, Reasoning::Low, vec![User.says("你是谁？")])
            .unwrap();
        let answered = stream.filter_map(Result::ok).any(|chunk| chunk.text.is_some());
        assert!(answered);
    }

    #[test]
    #[ignore]
    fn reasoning() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<ChatCompletions, _>(DeepSeek::Flash, Reasoning::Max, vec![User.says("你是谁？")])
            .unwrap();
        let reasoned = stream.filter_map(Result::ok).any(|chunk| chunk.reasoning.is_some());
        assert!(reasoned);
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<ChatCompletions, _>(DeepSeek::Flash, Reasoning::None, vec![User.says("你是谁？")])
            .unwrap();
        let silent = stream.filter_map(Result::ok).all(|chunk| chunk.reasoning.is_none());
        assert!(silent);
    }
}

mod messages {
    use shiomi::model::DeepSeek;
    use shiomi::protocol::messages::Messages;
    use shiomi::provider::Provider;
    use shiomi::provider::deepseek::DS;
    use shiomi::request::Reasoning;
    use shiomi::role::Role::User;

    #[test]
    #[ignore]
    fn basic() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<Messages, _>(DeepSeek::Flash, Reasoning::Low, vec![User.says("你是谁？")])
            .unwrap();
        let answered = stream.filter_map(Result::ok).any(|chunk| chunk.text.is_some());
        assert!(answered);
    }

    #[test]
    #[ignore]
    fn reasoning() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<Messages, _>(DeepSeek::Flash, Reasoning::Max, vec![User.says("你是谁？")])
            .unwrap();
        let reasoned = stream.filter_map(Result::ok).any(|chunk| chunk.reasoning.is_some());
        assert!(reasoned);
    }

    #[test]
    #[ignore]
    fn no_reasoning() {
        shiomi::load_env().unwrap();
        let stream = DS
            .call::<Messages, _>(DeepSeek::Flash, Reasoning::None, vec![User.says("你是谁？")])
            .unwrap();
        let silent = stream.filter_map(Result::ok).all(|chunk| chunk.reasoning.is_none());
        assert!(silent);
    }
}
