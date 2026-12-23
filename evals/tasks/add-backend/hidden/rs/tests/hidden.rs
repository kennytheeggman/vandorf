use slug::app::run_slug;

#[test]
fn slugs() {
    let taken = || [("used".into(), 2)].into_iter().collect();
    for (title, want) in [
        ("Top 10 Cats!", "top-10-cats"),
        ("", "untitled"),
        (" -- ", "untitled"),
        ("a1b 007", "a-1-b-7"),
        ("Été à Nîmes", "été-à-nîmes"),
        ("Used", "used-3"),
    ] {
        assert_eq!(&*run_slug(title.into(), taken()).unwrap(), want, "{title:?}");
    }
    assert!(run_slug("99999999999999999999".into(), taken()).is_err());
}
