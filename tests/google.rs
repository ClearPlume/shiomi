mod generate_content {
    use shiomi::model::Gemini;
    use shiomi::protocol::generate_content::GenerateContent;
    use shiomi::provider::Provider;
    use shiomi::provider::google::Google;
    use shiomi::request::Reasoning;
    use shiomi::response::Delta;
    use shiomi::role::Role::User;

    #[test]
    #[ignore]
    fn basic() {
        shiomi::load_env().unwrap();
        let stream = Google
            .call::<GenerateContent, _>(Gemini::Pro, Reasoning::Low, vec![User.says("你是谁？")])
            .unwrap();
        let answered = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Text(_)));
        assert!(answered);
    }

    #[test]
    #[ignore]
    fn reasoning() {
        shiomi::load_env().unwrap();
        let stream = Google
            .call::<GenerateContent, _>(
                Gemini::Flash,
                Reasoning::Max,
                vec![User.says("一个房间里有三盏灯，房间外有三个开关。你只能进房间一次。如何确定哪个开关对应哪盏灯？")],
            )
            .unwrap();
        let reasoned = stream.filter_map(Result::ok).any(|delta| matches!(delta, Delta::Reasoning(_)));
        assert!(reasoned);
    }
}
