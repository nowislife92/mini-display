//! Compare a single local history with a native provider's token accounting.
fn main() {
    let mut args = std::env::args_os().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("profile"));
    let codex = args.next().is_some_and(|v| v == "codex");
    let cache = std::path::PathBuf::from(args.next().expect("cache"));
    let now = chrono::Local::now();
    if let Some(r) = mini_display_core::cost::scan(&dir, codex, &cache, now, None).unwrap() {
        for (date, day) in &r.days {
            println!("{} {} {}", date, day.tokens, day.usd.unwrap_or_default());
        }
        println!("30 days {:?}, today {:?}, lead {:?}", r.month, r.days[&now.date_naive()], r.top_model);
    }
}
